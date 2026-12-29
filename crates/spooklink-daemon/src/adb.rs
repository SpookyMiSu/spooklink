use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

const MAX_SERIAL_LEN: usize = 128;
const MAX_COORDINATE: i64 = 10_000;
const MAX_SWIPE_DURATION_MS: u32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: Option<String>,
    pub product: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputAction {
    Tap,
    Swipe,
    Home,
    Back,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputRequest {
    pub serial: String,
    pub action: InputAction,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub x2: Option<i64>,
    pub y2: Option<i64>,
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedInput {
    pub serial: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdbError {
    InvalidSerial,
    InvalidCoordinate,
    InvalidDuration,
    MissingCoordinate,
    CommandFailed(String),
    NoDevice,
    OutputTooLarge,
}

impl AdbError {
    pub fn message(&self) -> String {
        match self {
            Self::InvalidSerial => "identificador de dispositivo invalido".to_string(),
            Self::InvalidCoordinate => {
                "las coordenadas deben ser enteros entre 0 y 10000".to_string()
            }
            Self::InvalidDuration => {
                "la duracion del gesto debe estar entre 50 y 5000 ms".to_string()
            }
            Self::MissingCoordinate => "faltan coordenadas para el gesto".to_string(),
            Self::CommandFailed(detail) => format!("adb fallo: {detail}"),
            Self::NoDevice => "no hay dispositivos Android conectados".to_string(),
            Self::OutputTooLarge => "la captura excede el limite permitido".to_string(),
        }
    }
}

pub fn validate_serial(serial: &str) -> Result<(), AdbError> {
    let trimmed = serial.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SERIAL_LEN {
        return Err(AdbError::InvalidSerial);
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '.' | '-' | '_'))
    {
        return Err(AdbError::InvalidSerial);
    }
    Ok(())
}

fn validate_coordinate(value: Option<i64>) -> Result<i64, AdbError> {
    let coordinate = value.ok_or(AdbError::MissingCoordinate)?;
    if !(0..=MAX_COORDINATE).contains(&coordinate) {
        return Err(AdbError::InvalidCoordinate);
    }
    Ok(coordinate)
}

pub fn validate_input(request: &InputRequest) -> Result<ValidatedInput, AdbError> {
    validate_serial(&request.serial)?;
    let serial = request.serial.trim().to_string();
    let args = match request.action {
        InputAction::Tap => {
            let x = validate_coordinate(request.x)?;
            let y = validate_coordinate(request.y)?;
            vec![
                "shell".to_string(),
                "input".to_string(),
                "tap".to_string(),
                x.to_string(),
                y.to_string(),
            ]
        }
        InputAction::Swipe => {
            let x1 = validate_coordinate(request.x)?;
            let y1 = validate_coordinate(request.y)?;
            let x2 = validate_coordinate(request.x2)?;
            let y2 = validate_coordinate(request.y2)?;
            let duration = request.duration_ms.unwrap_or(250);
            if !(50..=MAX_SWIPE_DURATION_MS).contains(&duration) {
                return Err(AdbError::InvalidDuration);
            }
            vec![
                "shell".to_string(),
                "input".to_string(),
                "swipe".to_string(),
                x1.to_string(),
                y1.to_string(),
                x2.to_string(),
                y2.to_string(),
                duration.to_string(),
            ]
        }
        InputAction::Home => vec![
            "shell".to_string(),
            "input".to_string(),
            "keyevent".to_string(),
            "KEYCODE_HOME".to_string(),
        ],
        InputAction::Back => vec![
            "shell".to_string(),
            "input".to_string(),
            "keyevent".to_string(),
            "KEYCODE_BACK".to_string(),
        ],
    };
    Ok(ValidatedInput { serial, args })
}

pub fn parse_devices(output: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of devices")
            || trimmed.starts_with('*')
            || trimmed.starts_with("adb server")
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        if validate_serial(serial).is_err() {
            continue;
        }
        let mut model = None;
        let mut product = None;
        for part in parts {
            if let Some(value) = part.strip_prefix("model:") {
                model = Some(value.to_string());
            } else if let Some(value) = part.strip_prefix("product:") {
                product = Some(value.to_string());
            }
        }
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
            product,
        });
    }
    devices
}

pub async fn list_devices(adb_path: &str) -> Result<Vec<AdbDevice>, AdbError> {
    let output = run_command(adb_path, &["devices", "-l"]).await?;
    let text = String::from_utf8_lossy(&output);
    Ok(parse_devices(&text))
}

/// Publica el puerto del daemon en el telefono con `adb reverse`, para que la
/// app pueda alcanzar el PC por `127.0.0.1` aunque el firewall bloquee la LAN.
pub async fn ensure_reverse(adb_path: &str, serial: &str, port: u16) -> Result<(), AdbError> {
    validate_serial(serial)?;
    let mapping = format!("tcp:{port}");
    let args = ["-s", serial.trim(), "reverse", &mapping, &mapping];
    let _ = run_command(adb_path, &args).await?;
    Ok(())
}

pub async fn screencap(adb_path: &str, serial: &str) -> Result<Vec<u8>, AdbError> {
    validate_serial(serial)?;
    let serial = serial.trim();
    let args = ["-s", serial, "exec-out", "screencap", "-p"];
    let output = run_binary(adb_path, &args).await?;
    if output.len() < 8 || output[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err(AdbError::CommandFailed(
            "la captura no es un PNG valido".to_string(),
        ));
    }
    Ok(output)
}

pub async fn send_input(adb_path: &str, validated: &ValidatedInput) -> Result<(), AdbError> {
    let mut args: Vec<&str> = Vec::with_capacity(validated.args.len() + 2);
    args.push("-s");
    args.push(&validated.serial);
    for item in &validated.args {
        args.push(item.as_str());
    }
    let _ = run_command(adb_path, &args).await?;
    Ok(())
}

async fn run_command(adb_path: &str, args: &[&str]) -> Result<Vec<u8>, AdbError> {
    let mut command = Command::new(adb_path);
    command.args(args);
    // Sin esto, cada `adb` lanzado por el daemon (guard de adb reverse, capturas,
    // input) abre una consola visible en Windows y la ventana parpadea.
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .map_err(|_| AdbError::CommandFailed("tiempo de espera agotado".to_string()))?
        .map_err(|error| AdbError::CommandFailed(error.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("codigo {}", output.status)
        } else {
            stderr
        };
        return Err(AdbError::CommandFailed(detail));
    }
    Ok(output.stdout)
}

async fn run_binary(adb_path: &str, args: &[&str]) -> Result<Vec<u8>, AdbError> {
    let output = run_command(adb_path, args).await?;
    if output.len() > 30 * 1024 * 1024 {
        return Err(AdbError::OutputTooLarge);
    }
    Ok(output)
}

pub fn ensure_device_exists(devices: &[AdbDevice], serial: &str) -> Result<(), AdbError> {
    if devices.is_empty() {
        return Err(AdbError::NoDevice);
    }
    if devices
        .iter()
        .any(|device| device.serial == serial && device.state == "device")
    {
        Ok(())
    } else {
        Err(AdbError::InvalidSerial)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adb_devices_output() {
        let raw = "List of devices attached\n\
            2ASVB22118003492       device product:NAM-L29 model:NAM_LX9 device:HWNAM transport_id:2\n\
            192.168.1.155:5555     device product:NAM-L29 model:NAM_LX9 device:HWNAM transport_id:3\n\
            emulator-5554          unauthorized\n";
        let devices = parse_devices(raw);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].serial, "2ASVB22118003492");
        assert_eq!(devices[0].model.as_deref(), Some("NAM_LX9"));
        assert_eq!(devices[1].serial, "192.168.1.155:5555");
        assert_eq!(devices[2].state, "unauthorized");
    }

    #[test]
    fn rejects_dangerous_serial_and_coordinates() {
        assert!(validate_serial("ok-serial:5555").is_ok());
        assert_eq!(validate_serial("bad; serial"), Err(AdbError::InvalidSerial));
        assert_eq!(validate_serial(""), Err(AdbError::InvalidSerial));
        assert_eq!(
            validate_serial(&"a".repeat(MAX_SERIAL_LEN + 1)),
            Err(AdbError::InvalidSerial)
        );

        let request = InputRequest {
            serial: "device-1".to_string(),
            action: InputAction::Tap,
            x: Some(-1),
            y: Some(10),
            x2: None,
            y2: None,
            duration_ms: None,
        };
        assert_eq!(validate_input(&request), Err(AdbError::InvalidCoordinate));
    }

    #[test]
    fn validates_tap_swipe_home_and_back() {
        let tap = validate_input(&InputRequest {
            serial: "device-1".to_string(),
            action: InputAction::Tap,
            x: Some(100),
            y: Some(200),
            x2: None,
            y2: None,
            duration_ms: None,
        })
        .expect("tap");
        assert_eq!(
            tap.args,
            vec!["shell", "input", "tap", "100", "200"]
        );

        let swipe = validate_input(&InputRequest {
            serial: "device-1".to_string(),
            action: InputAction::Swipe,
            x: Some(10),
            y: Some(20),
            x2: Some(30),
            y2: Some(40),
            duration_ms: Some(300),
        })
        .expect("swipe");
        assert_eq!(
            swipe.args,
            vec!["shell", "input", "swipe", "10", "20", "30", "40", "300"]
        );

        let home = validate_input(&InputRequest {
            serial: "device-1".to_string(),
            action: InputAction::Home,
            x: None,
            y: None,
            x2: None,
            y2: None,
            duration_ms: None,
        })
        .expect("home");
        assert_eq!(home.args[3], "KEYCODE_HOME");

        let bad_duration = validate_input(&InputRequest {
            serial: "device-1".to_string(),
            action: InputAction::Swipe,
            x: Some(10),
            y: Some(20),
            x2: Some(30),
            y2: Some(40),
            duration_ms: Some(10),
        });
        assert_eq!(bad_duration, Err(AdbError::InvalidDuration));
    }
}
