use std::path::Path;
use std::process::{Child, Command, Stdio};

use serde::Deserialize;

use crate::adb::{validate_serial, AdbError};

const MIN_MAX_SIZE: u32 = 320;
const MAX_MAX_SIZE: u32 = 4096;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrcpyStartRequest {
    pub serial: String,
    pub max_size: Option<u32>,
    #[serde(default = "default_stay_awake")]
    pub stay_awake: bool,
}

fn default_stay_awake() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct ScrcpySession {
    pub pid: u32,
    pub serial: String,
    pub title: String,
}

pub fn resolve_scrcpy_path(configured: &str) -> Option<String> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let direct = Path::new(trimmed);
        if direct.is_file() {
            return Some(trimmed.to_string());
        }
        if let Some(found) = find_in_path(trimmed) {
            return Some(found);
        }
        return None;
    }
    let name = if cfg!(windows) { "scrcpy.exe" } else { "scrcpy" };
    find_in_path(name)
}

fn find_in_path(name: &str) -> Option<String> {
    if name.contains('/') || name.contains('\\') {
        return Path::new(name).is_file().then(|| name.to_string());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

pub fn validate_start(request: &ScrcpyStartRequest) -> Result<(String, u32, String), AdbError> {
    validate_serial(&request.serial)?;
    let serial = request.serial.trim().to_string();
    let max_size = request.max_size.unwrap_or(1024).clamp(MIN_MAX_SIZE, MAX_MAX_SIZE);
    let title = format!("SpookLink - {}", serial);
    Ok((serial, max_size, title))
}

pub fn launch(
    scrcpy_path: &str,
    serial: &str,
    max_size: u32,
    title: &str,
    stay_awake: bool,
) -> Result<Child, String> {
    let mut command = Command::new(scrcpy_path);
    command
        .arg("--serial")
        .arg(serial)
        .arg("--no-audio")
        .arg("--max-size")
        .arg(max_size.to_string())
        .arg("--window-title")
        .arg(title)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if stay_awake {
        command.arg("--stay-awake");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn().map_err(|error| error.to_string())
}

pub fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_serial_and_clamps_max_size() {
        let request = ScrcpyStartRequest {
            serial: " 192.168.1.10:5555 ".to_string(),
            max_size: Some(10),
            stay_awake: true,
        };
        let (serial, max_size, title) = validate_start(&request).expect("valid");
        assert_eq!(serial, "192.168.1.10:5555");
        assert_eq!(max_size, MIN_MAX_SIZE);
        assert_eq!(title, "SpookLink - 192.168.1.10:5555");

        let huge = ScrcpyStartRequest {
            serial: "device".to_string(),
            max_size: Some(99999),
            stay_awake: false,
        };
        assert_eq!(validate_start(&huge).expect("valid").1, MAX_MAX_SIZE);
    }

    #[test]
    fn rejects_bad_serial() {
        let request = ScrcpyStartRequest {
            serial: "bad; serial".to_string(),
            max_size: None,
            stay_awake: true,
        };
        assert!(validate_start(&request).is_err());
    }
}
