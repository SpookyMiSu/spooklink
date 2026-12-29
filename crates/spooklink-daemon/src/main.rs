use std::{
    collections::{HashMap, VecDeque},
    fs,
    net::{SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

mod adb;
mod scrcpy;
mod watcher;

use anyhow::{Context, Result};
use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as AxumPath, Query, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use adb::{AdbDevice, AdbError, InputRequest};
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
use tokio::sync::{broadcast, Mutex, Notify};
use tracing::{info, warn};
use uuid::Uuid;
use watcher::{workspace_storage_root, TranscriptWatcher, WatcherConfig};

const DEFAULT_LOCAL_PORT: u16 = 17890;
const DEFAULT_LAN_PORT: u16 = 17891;
/// Nombre de la regla de firewall de Windows que abre los puertos de SpookLink
/// en la red local (la crea la extension con elevacion UAC).
const FIREWALL_RULE_NAME: &str = "SpookLink LAN";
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
    #[arg(long, default_value = "adb")]
    adb: String,
    #[arg(long, default_value = "scrcpy")]
    scrcpy: String,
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
    /// IP local que se anuncia en el QR (la de la interfaz por defecto).
    lan_host: Option<String>,
    /// En Windows: si existe la regla de firewall que permite la LAN.
    /// `None` en otros sistemas o si no se pudo consultar.
    firewall_ok: Option<bool>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowAction {
    kind: String,
    session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    answers: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approve: Option<bool>,
}

impl WindowAction {
    fn focus(session_id: String) -> Self {
        Self {
            kind: "focus".to_string(),
            session_id,
            request_id: None,
            answers: None,
            approve: None,
        }
    }

    fn answer(session_id: String, request_id: String, answers: serde_json::Value) -> Self {
        Self {
            kind: "answer".to_string(),
            session_id,
            request_id: Some(request_id),
            answers: Some(answers),
            approve: None,
        }
    }

    fn approval(session_id: String, approve: bool) -> Self {
        Self {
            kind: "approval".to_string(),
            session_id,
            request_id: None,
            answers: None,
            approve: Some(approve),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActionReport {
    kind: String,
    session_id: String,
    ok: bool,
    message: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceSummary {
    device_id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevokeRequest {
    device_id: String,
}

#[derive(Debug, Deserialize)]
struct ScreencapQuery {
    serial: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScrcpyStatusResponse {
    available: bool,
    path: Option<String>,
    running: bool,
    serial: Option<String>,
    title: Option<String>,
    pid: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScrcpyStartResponse {
    serial: String,
    title: String,
    pid: u32,
    max_size: u32,
}

struct ScrcpyState {
    child: std::process::Child,
    session: scrcpy::ScrcpySession,
}

type ApiError = (StatusCode, Json<ErrorResponse>);

struct AppState {
    equipment: EquipmentInfo,
    fingerprint: String,
    local_token: String,
    local_port: u16,
    lan_port: u16,
    lan_enabled: bool,
    adb_path: String,
    scrcpy_path: Option<String>,
    scrcpy: Mutex<Option<ScrcpyState>>,
    tracker: Mutex<SessionTracker>,
    devices: Mutex<Vec<DeviceRecord>>,
    pairing: Mutex<Option<PairingSession>>,
    windows: Mutex<Vec<WindowRegistration>>,
    focus_queues: Mutex<HashMap<String, VecDeque<WindowAction>>>,
    focus_notify: Notify,
    revocations: broadcast::Sender<String>,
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
    let (revocations, _) = broadcast::channel::<String>(32);
    let scrcpy_path = scrcpy::resolve_scrcpy_path(&args.scrcpy);
    match scrcpy_path.as_deref() {
        Some(path) => info!("scrcpy disponible en {path}"),
        None => info!("scrcpy no encontrado; el espejo fluido queda desactivado"),
    }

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
        adb_path: args.adb.clone(),
        scrcpy_path,
        scrcpy: Mutex::new(None),
        tracker: Mutex::new(SessionTracker::new()),
        devices: Mutex::new(devices),
        pairing: Mutex::new(None),
        windows: Mutex::new(Vec::new()),
        focus_queues: Mutex::new(HashMap::new()),
        focus_notify: Notify::new(),
        revocations,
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

    tokio::spawn(run_transcript_watcher(state.clone()));
    tokio::spawn(run_adb_reverse_guard(state.clone()));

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

    if let Some(mut current) = state.scrcpy.lock().await.take() {
        scrcpy::terminate(&mut current.child);
    }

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
        .route("/v1/windows/{window_id}/actions", get(action_poll))
        .route("/v1/actions/result", post(action_report))
        .route("/v1/adb/devices", get(adb_devices))
        .route("/v1/scrcpy/status", get(scrcpy_status))
        .route("/v1/scrcpy/start", post(scrcpy_start))
        .route("/v1/scrcpy/stop", post(scrcpy_stop))
        .route("/v1/adb/screencap", get(adb_screencap))
        .route("/v1/adb/input", post(adb_input))
        .route("/v1/devices", get(pair_devices))
        .route("/v1/devices/revoke", post(revoke_device))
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
        lan_host: detect_lan_ip(),
        firewall_ok: if state.lan_enabled {
            firewall_rule_present()
        } else {
            None
        },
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
    let lan_ip = detect_lan_ip();
    let firewall_blocked = firewall_rule_present() == Some(false);
    // Si el firewall bloquea la LAN, se anuncia primero 127.0.0.1 para que la
    // app use adb reverse de inmediato; la IP LAN queda como alternativa.
    if firewall_blocked {
        hosts.push("127.0.0.1".to_string());
        if let Some(ip) = lan_ip {
            hosts.push(ip);
        }
    } else {
        if let Some(ip) = lan_ip {
            hosts.push(ip);
        }
        hosts.push("127.0.0.1".to_string());
    }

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
    let windows = windows_snapshot(&state).await;
    let view = {
        let mut tracker = state.tracker.lock().await;
        let view = tracker.apply_hook_event(&event);
        let window_id = resolve_window_id(&windows, event.cwd.as_deref(), &view.project);
        tracker.set_window(&view.session_id, window_id).unwrap_or(view)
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
    {
        let mut windows = state.windows.lock().await;
        windows.retain(|item| item.window_id != registration.window_id);
        info!("ventana registrada: {} ({})", registration.window_id, registration.workspace_name);
        windows.push(registration);
    }
    reassign_session_windows(&state).await;
    Ok(Json(OkResponse { ok: true }))
}

async fn window_heartbeat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(registration): Json<WindowRegistration>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    {
        let mut windows = state.windows.lock().await;
        if let Some(existing) = windows
            .iter_mut()
            .find(|item| item.window_id == registration.window_id)
        {
            *existing = registration;
        } else {
            windows.push(registration);
        }
    }
    reassign_session_windows(&state).await;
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

async fn action_poll(
    AxumPath(window_id): AxumPath<String>,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if require_local(&state, &headers).is_err() {
        return error(StatusCode::UNAUTHORIZED, "unauthorized", "token local invalido").into_response();
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let pending = {
            let mut queues = state.focus_queues.lock().await;
            queues.get_mut(&window_id).and_then(|queue| queue.pop_front())
        };
        if let Some(action) = pending {
            info!(
                "accion {} entregada a ventana {} para sesion {}",
                action.kind, window_id, action.session_id
            );
            return Json(action).into_response();
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return StatusCode::NO_CONTENT.into_response();
        }
        let _ = tokio::time::timeout(remaining, state.focus_notify.notified()).await;
    }
}

async fn action_report(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(report): Json<ActionReport>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    info!(
        "resultado de accion {} en sesion {}: ok={} {}",
        report.kind,
        report.session_id,
        report.ok,
        report.message.clone().unwrap_or_default()
    );
    let _ = state.tx.send(DaemonMessage::ActionResult {
        kind: report.kind,
        session_id: report.session_id,
        ok: report.ok,
        message: report.message,
    });
    Ok(Json(OkResponse { ok: true }))
}

fn adb_api_error(adb_error: AdbError) -> ApiError {
    let status = match adb_error {
        AdbError::InvalidSerial | AdbError::InvalidCoordinate | AdbError::InvalidDuration
        | AdbError::MissingCoordinate => StatusCode::BAD_REQUEST,
        AdbError::NoDevice => StatusCode::NOT_FOUND,
        AdbError::OutputTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        AdbError::CommandFailed(_) => StatusCode::BAD_GATEWAY,
    };
    let message = adb_error.message();
    (status, Json(ErrorResponse { error: "adb_error".to_string(), message }))
}

async fn pair_devices(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<DeviceSummary>>, ApiError> {
    require_local(&state, &headers)?;
    let devices = state.devices.lock().await;
    Ok(Json(
        devices
            .iter()
            .map(|device| DeviceSummary {
                device_id: device.device_id.clone(),
                name: device.name.clone(),
            })
            .collect(),
    ))
}

async fn revoke_device(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(request): Json<RevokeRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let device_id = request.device_id.trim().to_string();
    if device_id.is_empty() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_device",
            "falta el dispositivo",
        ));
    }
    let removed = {
        let mut devices = state.devices.lock().await;
        let before = devices.len();
        devices.retain(|device| device.device_id != device_id);
        let removed = devices.len() != before;
        if removed {
            save_devices(&state.data_dir, &devices)?;
        }
        removed
    };
    if !removed {
        return Err(error(
            StatusCode::NOT_FOUND,
            "not_found",
            "dispositivo no encontrado",
        ));
    }
    info!("dispositivo revocado: {}", device_id);
    let _ = state.revocations.send(device_id);
    Ok(Json(OkResponse { ok: true }))
}

async fn scrcpy_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<ScrcpyStatusResponse>, ApiError> {
    require_local(&state, &headers)?;
    let mut guard = state.scrcpy.lock().await;
    if let Some(current) = guard.as_mut() {
        match current.child.try_wait() {
            Ok(Some(_)) | Err(_) => {
                *guard = None;
            }
            Ok(None) => {
                return Ok(Json(ScrcpyStatusResponse {
                    available: true,
                    path: state.scrcpy_path.clone(),
                    running: true,
                    serial: Some(current.session.serial.clone()),
                    title: Some(current.session.title.clone()),
                    pid: Some(current.session.pid),
                }));
            }
        }
    }
    Ok(Json(ScrcpyStatusResponse {
        available: state.scrcpy_path.is_some(),
        path: state.scrcpy_path.clone(),
        running: false,
        serial: None,
        title: None,
        pid: None,
    }))
}

async fn scrcpy_start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(request): Json<scrcpy::ScrcpyStartRequest>,
) -> Result<Json<ScrcpyStartResponse>, ApiError> {
    require_local(&state, &headers)?;
    let scrcpy_path = state.scrcpy_path.clone().ok_or_else(|| {
        error(
            StatusCode::NOT_IMPLEMENTED,
            "scrcpy_unavailable",
            "scrcpy no esta instalado; instala scrcpy o configura spooklink.scrcpyPath",
        )
    })?;
    let (serial, max_size, title) = scrcpy::validate_start(&request).map_err(adb_api_error)?;
    let devices = adb::list_devices(&state.adb_path)
        .await
        .map_err(adb_api_error)?;
    adb::ensure_device_exists(&devices, &serial).map_err(adb_api_error)?;

    {
        let mut guard = state.scrcpy.lock().await;
        if let Some(mut current) = guard.take() {
            scrcpy::terminate(&mut current.child);
        }
    }

    let child = scrcpy::launch(&scrcpy_path, &serial, max_size, &title, request.stay_awake)
        .map_err(|message| {
            error(
                StatusCode::BAD_GATEWAY,
                "scrcpy_failed",
                &format!("no se pudo iniciar scrcpy: {message}"),
            )
        })?;
    let pid = child.id();
    info!("scrcpy iniciado: serial={} pid={}", serial, pid);

    {
        let mut guard = state.scrcpy.lock().await;
        *guard = Some(ScrcpyState {
            child,
            session: scrcpy::ScrcpySession {
                pid,
                serial: serial.clone(),
                title: title.clone(),
            },
        });
    }

    Ok(Json(ScrcpyStartResponse {
        serial,
        title,
        pid,
        max_size,
    }))
}

async fn scrcpy_stop(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let mut guard = state.scrcpy.lock().await;
    if let Some(mut current) = guard.take() {
        scrcpy::terminate(&mut current.child);
        info!("scrcpy detenido: serial={}", current.session.serial);
    }
    Ok(Json(OkResponse { ok: true }))
}

async fn adb_devices(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<AdbDevice>>, ApiError> {
    require_local(&state, &headers)?;
    adb::list_devices(&state.adb_path)
        .await
        .map(Json)
        .map_err(adb_api_error)
}

async fn adb_screencap(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ScreencapQuery>,
) -> Result<Response, ApiError> {
    require_local(&state, &headers)?;
    let serial = match query.serial.filter(|item| !item.trim().is_empty()) {
        Some(serial) => serial,
        None => {
            let devices = adb::list_devices(&state.adb_path)
                .await
                .map_err(adb_api_error)?;
            let device = devices
                .iter()
                .find(|item| item.state == "device")
                .ok_or_else(|| adb_api_error(AdbError::NoDevice))?;
            device.serial.clone()
        }
    };
    let bytes = adb::screencap(&state.adb_path, &serial)
        .await
        .map_err(adb_api_error)?;
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn adb_input(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(request): Json<InputRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    require_local(&state, &headers)?;
    let validated = adb::validate_input(&request).map_err(adb_api_error)?;
    let devices = adb::list_devices(&state.adb_path)
        .await
        .map_err(adb_api_error)?;
    adb::ensure_device_exists(&devices, &validated.serial).map_err(adb_api_error)?;
    adb::send_input(&state.adb_path, &validated)
        .await
        .map_err(adb_api_error)?;
    Ok(Json(OkResponse { ok: true }))
}

async fn windows_snapshot(state: &AppState) -> Vec<WindowRegistration> {
    state.windows.lock().await.clone()
}

fn normalize_path(value: &str) -> String {
    value
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn workspace_leaf(path: &str) -> String {
    normalize_path(path)
        .split('/')
        .filter(|part| !part.is_empty())
        .last()
        .unwrap_or_default()
        .to_string()
}

fn resolve_window_id(
    windows: &[WindowRegistration],
    cwd: Option<&str>,
    project: &str,
) -> Option<String> {
    let project_norm = project.trim().to_lowercase();
    let window_matches_project = |window: &WindowRegistration| -> bool {
        if project_norm.is_empty() {
            return false;
        }
        window.workspace_name.to_lowercase() == project_norm
            || window
                .workspaces
                .iter()
                .any(|workspace| workspace_leaf(workspace) == project_norm)
    };

    let cwd_norm = cwd.map(normalize_path).filter(|value| !value.is_empty());
    if let Some(cwd) = cwd_norm.as_deref() {
        let mut best: Option<(bool, usize, usize, String)> = None;
        for window in windows {
            for workspace in &window.workspaces {
                let workspace_norm = normalize_path(workspace);
                if workspace_norm.is_empty() {
                    continue;
                }
                let matches = cwd == workspace_norm
                    || cwd.starts_with(&format!("{workspace_norm}/"));
                if !matches {
                    continue;
                }
                let score = (
                    window_matches_project(window),
                    workspace_norm.len(),
                    usize::MAX.saturating_sub(window.workspaces.len()),
                );
                let better = best
                    .as_ref()
                    .map(|(project_match, len, count, _)| score > (*project_match, *len, *count))
                    .unwrap_or(true);
                if better {
                    best = Some((
                        score.0,
                        score.1,
                        score.2,
                        window.window_id.clone(),
                    ));
                }
            }
        }
        if let Some((_, _, _, window_id)) = best {
            return Some(window_id);
        }
    }

    if let Some(window) = windows.iter().find(|window| window_matches_project(window)) {
        return Some(window.window_id.clone());
    }
    // Sesiones sin proyecto reconocible (p. ej. chats del CLI): se usa la
    // ultima ventana enfocada que la extension reporto.
    windows
        .iter()
        .find(|window| window.focused)
        .map(|window| window.window_id.clone())
}

async fn reassign_session_windows(state: &Arc<AppState>) {
    let windows = windows_snapshot(state).await;
    let changed: Vec<SessionView> = {
        let mut tracker = state.tracker.lock().await;
        let snapshot = tracker.snapshot();
        let mut changed = Vec::new();
        for session in snapshot {
            let window_id = resolve_window_id(&windows, None, &session.project);
            if window_id.is_some() {
                if let Some(updated) = tracker.set_window(&session.session_id, window_id) {
                    changed.push(updated);
                }
            }
        }
        changed
    };
    for session in changed {
        let _ = state.tx.send(DaemonMessage::SessionUpdated { session });
    }
}

async fn enqueue_action(state: &Arc<AppState>, window_id: &str, action: WindowAction) {
    {
        let mut queues = state.focus_queues.lock().await;
        let queue = queues.entry(window_id.to_string()).or_default();
        let duplicate = action.kind == "focus"
            && queue
                .iter()
                .any(|item| item.kind == "focus" && item.session_id == action.session_id);
        if !duplicate {
            queue.push_back(action);
        }
    }
    state.focus_notify.notify_waiters();
}

async fn resolve_session_window(state: &Arc<AppState>, session_id: &str) -> Result<Option<String>, String> {
    let session = state
        .tracker
        .lock()
        .await
        .get(session_id)
        .ok_or_else(|| "La sesion ya no existe.".to_string())?;
    if let Some(window_id) = session.window_id {
        return Ok(Some(window_id));
    }
    let windows = windows_snapshot(state).await;
    Ok(resolve_window_id(&windows, None, &session.project))
}

/// Mantiene `adb reverse tcp:<lanPort>` en los dispositivos ADB conectados
/// mientras el modo LAN esta activo. Asi la app puede emparejar por
/// `127.0.0.1` aunque el firewall de Windows bloquee el puerto LAN (p. ej. con
/// la red Wi-Fi en perfil Publico). Se reintenta cada 8 s porque el reverse se
/// pierde al reconectar ADB.
async fn run_adb_reverse_guard(state: Arc<AppState>) {
    let mut applied: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut interval = tokio::time::interval(Duration::from_secs(8));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if !state.lan_enabled {
            applied.clear();
            continue;
        }
        let devices = match adb::list_devices(&state.adb_path).await {
            Ok(devices) => devices,
            Err(_) => continue,
        };
        let mut current: std::collections::HashSet<String> = std::collections::HashSet::new();
        for device in devices.into_iter().filter(|device| device.state == "device") {
            current.insert(device.serial.clone());
            let first_time = !applied.contains(&device.serial);
            // Se reaplica siempre (es idempotente) porque el reverse se pierde
            // si se reinicia el servidor ADB o se reconecta el dispositivo.
            match adb::ensure_reverse(&state.adb_path, &device.serial, state.lan_port).await {
                Ok(()) => {
                    if first_time {
                        applied.insert(device.serial.clone());
                        info!(
                            "adb reverse tcp:{} activo en {} (fallback por Wi-Fi/ADB)",
                            state.lan_port, device.serial
                        );
                    }
                }
                Err(_) => {
                    applied.remove(&device.serial);
                }
            }
        }
        applied.retain(|serial| current.contains(serial));
    }
}

async fn run_transcript_watcher(state: Arc<AppState>) {
    let Some(root) = workspace_storage_root() else {
        info!("watcher de transcripts desactivado: sin carpeta workspaceStorage");
        return;
    };
    info!("watcher de transcripts activo en {}", root.display());
    let config = WatcherConfig::default();
    let mut watcher = TranscriptWatcher::new();
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let now = Utc::now();
        let updates = watcher.scan(&root, now, &config);
        for update in updates {
            let windows = windows_snapshot(&state).await;
            let view = {
                let mut tracker = state.tracker.lock().await;
                match tracker.apply_transcript_snapshot(
                    &update.session_id,
                    &update.project,
                    update.title.as_deref(),
                    &update.snapshot,
                    now,
                ) {
                    Some(view) => {
                        let window_id = resolve_window_id(&windows, None, &view.project);
                        tracker.set_window(&view.session_id, window_id).unwrap_or(view)
                    }
                    None => continue,
                }
            };
            let _ = state.tx.send(DaemonMessage::SessionUpdated { session: view });
        }
    }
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
    let mut revocations = state.revocations.subscribe();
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
                                    let result = match resolve_session_window(&state, &session_id).await {
                                        Ok(Some(window_id)) => {
                                            info!(
                                                "foco solicitado: sesion {} -> ventana {}",
                                                session_id, window_id
                                            );
                                            enqueue_action(
                                                &state,
                                                &window_id,
                                                WindowAction::focus(session_id.clone()),
                                            )
                                            .await;
                                            DaemonMessage::FocusResult {
                                                session_id: session_id.clone(),
                                                ok: true,
                                                window_id: Some(window_id),
                                                message: None,
                                            }
                                        }
                                        Ok(None) => DaemonMessage::FocusResult {
                                            session_id: session_id.clone(),
                                            ok: false,
                                            window_id: None,
                                            message: Some(
                                                "No hay una ventana de VS Code asociada a esta sesion."
                                                    .to_string(),
                                            ),
                                        },
                                        Err(message) => DaemonMessage::FocusResult {
                                            session_id,
                                            ok: false,
                                            window_id: None,
                                            message: Some(message),
                                        },
                                    };
                                    let _ = send_message(&mut sender, &result).await;
                                }
                                spooklink_protocol::ClientMessage::QuestionAnswer {
                                    session_id,
                                    request_id,
                                    answers,
                                } => {
                                    let blocked = {
                                        let tracker = state.tracker.lock().await;
                                        tracker
                                            .get(&session_id)
                                            .and_then(|session| session.pending_action)
                                            .filter(|action| !action.answerable)
                                            .map(|action| action.tool)
                                    };
                                    let result = if request_id.trim().is_empty() {
                                        DaemonMessage::ActionResult {
                                            kind: "answer".to_string(),
                                            session_id,
                                            ok: false,
                                            message: Some(
                                                "La pregunta no tiene un identificador para responder."
                                                    .to_string(),
                                            ),
                                        }
                                    } else if let Some(tool) = blocked {
                                        DaemonMessage::ActionResult {
                                            kind: "answer".to_string(),
                                            session_id,
                                            ok: false,
                                            message: Some(format!(
                                                "La pregunta viene de {tool} (chat CLI) y aun no se puede responder desde aqui."
                                            )),
                                        }
                                    } else {
                                        match resolve_session_window(&state, &session_id).await {
                                            Ok(Some(window_id)) => {
                                                info!(
                                                    "respuesta a pregunta: sesion {} -> ventana {}",
                                                    session_id, window_id
                                                );
                                                enqueue_action(
                                                    &state,
                                                    &window_id,
                                                    WindowAction::answer(
                                                        session_id.clone(),
                                                        request_id,
                                                        answers,
                                                    ),
                                                )
                                                .await;
                                                DaemonMessage::ActionResult {
                                                    kind: "answer".to_string(),
                                                    session_id,
                                                    ok: true,
                                                    message: None,
                                                }
                                            }
                                            Ok(None) => DaemonMessage::ActionResult {
                                                kind: "answer".to_string(),
                                                session_id,
                                                ok: false,
                                                message: Some(
                                                    "No hay una ventana de VS Code asociada a esta sesion."
                                                        .to_string(),
                                                ),
                                            },
                                            Err(message) => DaemonMessage::ActionResult {
                                                kind: "answer".to_string(),
                                                session_id,
                                                ok: false,
                                                message: Some(message),
                                            },
                                        }
                                    };
                                    let _ = send_message(&mut sender, &result).await;
                                }
                                spooklink_protocol::ClientMessage::ApprovalDecision {
                                    session_id,
                                    approve,
                                } => {
                                    let result = match resolve_session_window(&state, &session_id).await {
                                        Ok(Some(window_id)) => {
                                            info!(
                                                "decision de aprobacion ({}): sesion {} -> ventana {}",
                                                if approve { "permitir" } else { "denegar" },
                                                session_id,
                                                window_id
                                            );
                                            enqueue_action(
                                                &state,
                                                &window_id,
                                                WindowAction::approval(session_id.clone(), approve),
                                            )
                                            .await;
                                            DaemonMessage::ActionResult {
                                                kind: "approval".to_string(),
                                                session_id,
                                                ok: true,
                                                message: None,
                                            }
                                        }
                                        Ok(None) => DaemonMessage::ActionResult {
                                            kind: "approval".to_string(),
                                            session_id,
                                            ok: false,
                                            message: Some(
                                                "No hay una ventana de VS Code asociada a esta sesion."
                                                    .to_string(),
                                            ),
                                        },
                                        Err(message) => DaemonMessage::ActionResult {
                                            kind: "approval".to_string(),
                                            session_id,
                                            ok: false,
                                            message: Some(message),
                                        },
                                    };
                                    let _ = send_message(&mut sender, &result).await;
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
            revoked = revocations.recv() => {
                match revoked {
                    Ok(revoked_id) if revoked_id == device_id => {
                        info!("cierre de sesion por revocacion: {}", device_id);
                        let _ = send_message(
                            &mut sender,
                            &DaemonMessage::Error {
                                code: "revoked".to_string(),
                                message: "dispositivo revocado".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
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

/// En Windows comprueba si existe la regla de firewall de SpookLink. Se lee sin
/// privilegios (`netsh` devuelve 0 solo si la regla existe) y se cachea 15 s
/// para no lanzar un proceso por cada `/health` (el panel consulta cada 2 s).
#[cfg(windows)]
fn firewall_rule_present() -> Option<bool> {
    use std::os::windows::process::CommandExt;
    use std::sync::Mutex;
    use std::time::Instant;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static CACHE: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);
    if let Ok(guard) = CACHE.lock() {
        if let Some((at, value)) = *guard {
            if at.elapsed() < Duration::from_secs(15) {
                return value;
            }
        }
    }
    let value = std::process::Command::new("netsh")
        .args([
            "advfirewall",
            "firewall",
            "show",
            "rule",
            &format!("name={FIREWALL_RULE_NAME}"),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|output| output.status.success());
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((Instant::now(), value));
    }
    value
}

#[cfg(not(windows))]
fn firewall_rule_present() -> Option<bool> {
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: &str, name: &str, workspaces: &[&str]) -> WindowRegistration {
        WindowRegistration {
            window_id: id.to_string(),
            workspace_name: name.to_string(),
            workspaces: workspaces.iter().map(|item| item.to_string()).collect(),
            pid: None,
            focused: false,
        }
    }

    #[test]
    fn prefers_single_project_window_over_multi_root_window() {
        let windows = vec![
            window(
                "multi",
                "reblish_front_v2",
                &["c:\\work\\reblish_front_v2", "c:\\work\\spooklink"],
            ),
            window("single", "spooklink", &["c:\\work\\spooklink"]),
        ];

        let resolved = resolve_window_id(&windows, Some("c:\\work\\spooklink"), "spooklink");
        assert_eq!(resolved.as_deref(), Some("single"));

        let other = resolve_window_id(&windows, Some("c:\\work\\reblish_front_v2"), "reblish_front_v2");
        assert_eq!(other.as_deref(), Some("multi"));
    }

    #[test]
    fn unmatched_session_has_no_window() {
        let windows = vec![window("single", "spooklink", &["c:\\work\\spooklink"])];
        assert!(resolve_window_id(&windows, None, "Chat CLI").is_none());
    }
}
