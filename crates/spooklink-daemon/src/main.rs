use std::{
    fs,
    net::{SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use axum_server::tls_rustls::RustlsConfig;
use chrono::Utc;
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spooklink_core::SessionTracker;
use spooklink_protocol::{
    DaemonMessage, EquipmentInfo, HookEvent, PairClaimRequest, PairClaimResponse, PairingPayload,
    SessionView, WindowRegistration, PROTOCOL_VERSION,
};
use tokio::sync::{broadcast, Mutex};
use tracing::{info, warn};
use uuid::Uuid;

const DEFAULT_LOCAL_PORT: u16 = 17890;
const DEFAULT_LAN_PORT: u16 = 17891;
const PAIR_CODE_TTL_SECONDS: i64 = 120;

#[derive(Parser, Debug)]
#[command(name = "spooklinkd", about = "SpookLink local daemon")]
struct Args {
    #[arg(long, default_value_t = DEFAULT_LOCAL_PORT)]
    local_port: u16,
    #[arg(long, default_value_t = DEFAULT_LAN_PORT)]
    lan_port: u16,
    #[arg(long, default_value_t = false)]
    lan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredIdentity {
    equipment_id: String,
    name: String,
    cert_pem: String,
    key_pem: String,
    fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceRecord {
    device_id: String,
    name: String,
    token_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeFile {
    local_port: u16,
    lan_port: u16,
    local_token: String,
    equipment_id: String,
    pid: u32,
}

#[derive(Debug, Clone)]
struct PairingSession {
    code: String,
    expires_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    status: &'static str,
    equipment_id: String,
    protocol: u32,
    lan: bool,
    local_port: u16,
    lan_port: u16,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PairingStartResponse {
    uri: String,
    hosts: Vec<String>,
    port: u16,
    fingerprint: String,
    expires_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OkResponse {
    ok: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorResponse {
    error: String,
    message: String,
}

type ApiError = (StatusCode, Json<ErrorResponse>);

struct AppState {
    equipment: EquipmentInfo,
    fingerprint: String,
    local_token: String,
    local_port: u16,
    lan_port: u16,
    lan_enabled: bool,
    tracker: Mutex<SessionTracker>,
    devices: Mutex<Vec<DeviceRecord>>,
    pairing: Mutex<Option<PairingSession>>,
    windows: Mutex<Vec<WindowRegistration>>,
    tx: broadcast::Sender<DaemonMessage>,
    data_dir: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let args = Args::parse();
    let data_dir = data_dir()?;
    fs::create_dir_all(&data_dir).with_context(|| format!("no se pudo crear {}", data_dir.display()))?;

    let identity = load_or_create_identity(&data_dir)?;
    let devices = load_devices(&data_dir)?;
    let local_token = random_token(24);
    let (tx, _) = broadcast::channel::<DaemonMessage>(128);

    let state = Arc::new(AppState {
        equipment: EquipmentInfo {
            id: identity.equipment_id.clone(),
            name: identity.name.clone(),
        },
        fingerprint: identity.fingerprint.clone(),
        local_token: local_token.clone(),
        local_port: args.local_port,
        lan_port: args.lan_port,
        lan_enabled: args.lan,
        tracker: Mutex::new(SessionTracker::new()),
        devices: Mutex::new(devices),
        pairing: Mutex::new(None),
        windows: Mutex::new(Vec::new()),
        tx,
        data_dir: data_dir.clone(),
    });

    let runtime = RuntimeFile {
        local_port: args.local_port,
        lan_port: args.lan_port,
        local_token: local_token.clone(),
        equipment_id: identity.equipment_id.clone(),
        pid: std::process::id(),
    };
    write_json(&data_dir.join("runtime.json"), &runtime)?;

    let local_app = router(state.clone());
    let local_addr: SocketAddr = ([127, 0, 0, 1], args.local_port).into();

    if args.lan {
        let tls_config = RustlsConfig::from_pem(
            identity.cert_pem.clone().into_bytes(),
            identity.key_pem.clone().into_bytes(),
        )
        .await
        .context("no se pudo cargar TLS")?;
        let lan_app = public_router(state.clone());
        let lan_addr: SocketAddr = ([0, 0, 0, 0], args.lan_port).into();

        tokio::spawn(async move {
            let listener = tokio::net::TcpListener::bind(lan_addr).await;
            match listener {
                Ok(listener) => {
                    info!("TLS/WSS escuchando en https://{lan_addr}");
                    if let Err(error) = axum_server::from_tcp_rustls(
                        listener.into_std().expect("listener tcp"),
                        tls_config,
                    )
                    .serve(lan_app.into_make_service())
                    .await
                    {
                        warn!("servidor LAN detenido: {error}");
                    }
                }
                Err(error) => warn!("no se pudo abrir el puerto LAN {lan_addr}: {error}"),
            }
        });
    }

    let listener = tokio::net::TcpListener::bind(local_addr)
        .await
        .with_context(|| format!("no se pudo abrir {local_addr}"))?;
    info!("API local escuchando en http://{local_addr}");
    info!("equipo {} ({}), lan={}", identity.equipment_id, identity.name, args.lan);

    axum::serve(listener, local_app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("servidor local detenido")?;

    Ok(())
}

fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/pairing/start", post(pairing_start))
        .route("/v1/pair/claim", post(pair_claim))
        .route("/v1/hooks/event", post(hook_event))
        .route("/v1/sessions", get(sessions))
        .route("/v1/windows", get(windows))
        .route("/v1/windows/register", post(window_register))
        .route("/v1/windows/heartbeat", post(window_heartbeat))
        .route("/v1/windows/unregister", post(window_unregister))
        .route("/v1/ws", get(ws_handler))
        .with_state(state)
}

fn public_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/pair/claim", post(pair_claim))
        .route("/v1/ws", get(ws_handler))
        .with_state(state)
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        equipment_id: state.equipment.id.clone(),
        protocol: PROTOCOL_VERSION,
        lan: state.lan_enabled,
        local_port: state.local_port,
        lan_port: state.lan_port,
    })
}

fn require_local(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let provided = headers
        .get("x-spooklink-token")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if constant_time_eq(provided, &state.local_token) {
        Ok(())
    } else {
        Err(error(StatusCode::UNAUTHORIZED, "unauthorized", "token local invalido"))
    }
}

async fn pairing_start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<PairingStartResponse>, ApiError> {
    require_local(&state, &headers)?;
    if !state.lan_enabled {
        return Err(error(
            StatusCode::CONFLICT,
            "lan_disabled",
            "el modo LAN no esta activo",
        ));
    }

    let code = random_token(16);
    let expires_at = Utc::now().timestamp() + PAIR_CODE_TTL_SECONDS;
    *state.pairing.lock().await = Some(PairingSession {
        code: code.clone(),
        expires_at,
    });

    let mut hosts = Vec::new();
    if let Some(ip) = detect_lan_ip() {
        hosts.push(ip);
    }
    hosts.push("127.0.0.1".to_string());

    let payload = PairingPayload {
        version: PROTOCOL_VERSION,
        pc_id: state.equipment.id.clone(),
        hosts: hosts.clone(),
        port: state.lan_port,
        fingerprint: state.fingerprint.clone(),
        code,
        expires_at,
    };

    Ok(Json(PairingStartResponse {
        uri: payload.to_uri(),
        hosts,
        port: state.lan_port,
        fingerprint: state.fingerprint.clone(),
        expires_at,
    }))
}

async fn pair_claim(
    State(state): State<Arc<AppState>>,
    Json(request): Json<PairClaimRequest>,
) -> Result<Json<PairClaimResponse>, ApiError> {
    if request.pc_id != state.equipment.id {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_pc", "equipo desconocido"));
    }

    let now = Utc::now().timestamp();
    {
        let mut pairing = state.pairing.lock().await;
        let Some(current) = pairing.as_ref() else {
            return Err(error(StatusCode::GONE, "pairing_unavailable", "no hay emparejamiento activo"));
        };
        if current.expires_at < now {
            *pairing = None;
            return Err(error(StatusCode::GONE, "pairing_expired", "el codigo expiro"));
        }
        if !constant_time_eq(&current.code, &request.code) {
            return Err(error(StatusCode::FORBIDDEN, "invalid_code", "codigo invalido"));
        }
        *pairing = None;
    }

    let token = random_token(32);
    let device_id = if request.device_id.trim().is_empty() {
        Uuid::new_v4().to_string()
    } else {
        request.device_id.trim().to_string()
    };
    let record = DeviceRecord {
        device_id: device_id.clone(),
        name: if request.device_name.trim().is_empty() {
            "Telefono".to_string()
        } else {
            request.device_name.trim().to_string()
        },
        token_hash: hash_token(&token),
    };

    {
        let mut devices = state.devices.lock().await;
        devices.retain(|item| item.device_id != record.device_id);
        devices.push(record);
        save_devices(&state.data_dir, &devices)?;
    }

    info!("dispositivo emparejado: {}", device_id);

    Ok(Json(PairClaimResponse {
        token,
        device_id,
        equipment: state.equipment.clone(),
    }))
}

async fn hook_event(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<serde_json::Value>,
) -> Result<Json<SessionView>, ApiError> {
    require_local(&state, &headers)?;
    let event = HookEvent::from_value(&payload);
    let view = {
        let mut tracker = state.tracker.lock().await;
        tracker.apply_hook_event(&event)
    };
    let _ = state
        .tx
        .send(DaemonMessage::SessionUpdated { session: view.clone() });
    Ok(Json(view))
}

async fn sessions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<SessionView>>, ApiError> {
    require_local(&state, &headers)?;
    Ok(Json(state.tracker.lock().await.snapshot()))
}

async fn windows(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<WindowRegistration>>, ApiError> {
    require_local(&state, &headers)?;
    Ok(Json(state.windows.lock().await.clone()))
}

async fn window_register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(registration): Json<WindowRegistration>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let mut windows = state.windows.lock().await;
    windows.retain(|item| item.window_id != registration.window_id);
    info!("ventana registrada: {} ({})", registration.window_id, registration.workspace_name);
    windows.push(registration);
    Ok(Json(OkResponse { ok: true }))
}

async fn window_heartbeat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(registration): Json<WindowRegistration>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let mut windows = state.windows.lock().await;
    if let Some(existing) = windows
        .iter_mut()
        .find(|item| item.window_id == registration.window_id)
    {
        *existing = registration;
    } else {
        windows.push(registration);
    }
    Ok(Json(OkResponse { ok: true }))
}

async fn window_unregister(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(registration): Json<WindowRegistration>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let mut windows = state.windows.lock().await;
    windows.retain(|item| item.window_id != registration.window_id);
    Ok(Json(OkResponse { ok: true }))
}

async fn ws_handler(State(state): State<Arc<AppState>>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();

    let first = tokio::time::timeout(Duration::from_secs(10), receiver.next()).await;
    let Some(Ok(Message::Text(text))) = first.ok().flatten() else {
        return;
    };
    let Ok(message) = serde_json::from_str::<spooklink_protocol::ClientMessage>(&text) else {
        let _ = send_message(
            &mut sender,
            &DaemonMessage::Error {
                code: "bad_message".to_string(),
                message: "se esperaba mensaje de autenticacion".to_string(),
            },
        )
        .await;
        return;
    };

    let spooklink_protocol::ClientMessage::Auth { token, device_id } = message else {
        let _ = send_message(
            &mut sender,
            &DaemonMessage::Error {
                code: "unauthorized".to_string(),
                message: "se requiere autenticacion".to_string(),
            },
        )
        .await;
        return;
    };

    let authorized = {
        let devices = state.devices.lock().await;
        let hash = hash_token(&token);
        devices
            .iter()
            .any(|item| item.device_id == device_id && constant_time_eq(&item.token_hash, &hash))
    };
    if !authorized {
        info!("WebSocket rechazado para dispositivo {}", device_id);
        let _ = send_message(
            &mut sender,
            &DaemonMessage::Error {
                code: "unauthorized".to_string(),
                message: "token de dispositivo invalido".to_string(),
            },
        )
        .await;
        return;
    }

    info!("dispositivo conectado: {}", device_id);
    let mut rx = state.tx.subscribe();
    let sessions = state.tracker.lock().await.snapshot();
    if send_message(
        &mut sender,
        &DaemonMessage::Snapshot {
            protocol: PROTOCOL_VERSION,
            equipment: state.equipment.clone(),
            sessions,
        },
    )
    .await
    .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(client_message) = serde_json::from_str::<spooklink_protocol::ClientMessage>(&text) {
                            match client_message {
                                spooklink_protocol::ClientMessage::Ping => {
                                    let _ = send_message(&mut sender, &DaemonMessage::Pong).await;
                                }
                                spooklink_protocol::ClientMessage::SessionFocus { session_id } => {
                                    let _ = state.tx.send(DaemonMessage::FocusRequest {
                                        session_id,
                                        window_id: None,
                                    });
                                }
                                spooklink_protocol::ClientMessage::Auth { .. } => {}
                                spooklink_protocol::ClientMessage::SessionPin { .. } => {}
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            event = rx.recv() => {
                match event {
                    Ok(message) => {
                        if send_message(&mut sender, &message).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let sessions = state.tracker.lock().await.snapshot();
                        let snapshot = DaemonMessage::Snapshot {
                            protocol: PROTOCOL_VERSION,
                            equipment: state.equipment.clone(),
                            sessions,
                        };
                        if send_message(&mut sender, &snapshot).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

async fn send_message(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    message: &DaemonMessage,
) -> Result<(), ()> {
    let Ok(text) = serde_json::to_string(message) else {
        return Err(());
    };
    sender.send(Message::Text(text.into())).await.map_err(|_| ())
}

fn error(status: StatusCode, code: &str, message: &str) -> ApiError {
    (
        status,
        Json(ErrorResponse {
            error: code.to_string(),
            message: message.to_string(),
        }),
    )
}

fn data_dir() -> Result<PathBuf> {
    let base = directories::BaseDirs::new()
        .map(|dirs| dirs.data_local_dir().to_path_buf())
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    Ok(base.join("SpookLink"))
}

fn load_or_create_identity(data_dir: &Path) -> Result<StoredIdentity> {
    let path = data_dir.join("identity.json");
    if path.exists() {
        let raw = fs::read_to_string(&path)?;
        let identity: StoredIdentity = serde_json::from_str(&raw)?;
        return Ok(identity);
    }

    let equipment_id = Uuid::new_v4().to_string();
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Equipo".to_string());
    let mut alt_names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    if let Some(ip) = detect_lan_ip() {
        alt_names.push(ip);
    }
    let certified = rcgen::generate_simple_self_signed(alt_names)
        .map_err(|error| anyhow::anyhow!("no se pudo generar el certificado TLS: {error}"))?;
    let cert_pem = certified.cert.pem();
    let key_pem = certified.key_pair.serialize_pem();
    let fingerprint = hex::encode(Sha256::digest(certified.cert.der()));

    let identity = StoredIdentity {
        equipment_id,
        name,
        cert_pem,
        key_pem,
        fingerprint,
    };
    write_json(&path, &identity)?;
    Ok(identity)
}

fn load_devices(data_dir: &Path) -> Result<Vec<DeviceRecord>> {
    let path = data_dir.join("devices.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

fn save_devices(data_dir: &Path, devices: &[DeviceRecord]) -> Result<(), ApiError> {
    write_json(&data_dir.join("devices.json"), &devices)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "io", "no se pudo guardar"))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let raw = serde_json::to_vec_pretty(value)?;
    fs::write(path, raw)?;
    Ok(())
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buffer);
    hex::encode(buffer)
}

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn detect_lan_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        None
    } else {
        Some(ip.to_string())
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    let _ = cleanup_runtime();
}

fn cleanup_runtime() -> Result<()> {
    let path = data_dir()?.join("runtime.json");
    let _ = fs::remove_file(path);
    Ok(())
}
