use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use serde::Deserialize;
use spooklink_protocol::HookEvent;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeFile {
    local_port: u16,
    local_token: String,
}

fn main() -> ExitCode {
    let _ = forward();
    ExitCode::SUCCESS
}

fn forward() -> Option<()> {
    let input = read_stdin_json()?;
    let value: serde_json::Value = input;
    let event_name = event_arg();
    let event = HookEvent::from_value_with_event(&value, event_name.as_deref());
    let body = serde_json::to_string(&event).ok()?;

    let runtime = read_runtime()?;
    let address: SocketAddr = ([127, 0, 0, 1], runtime.local_port).into();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(600)).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(600))).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(600))).ok()?;

    let request = format!(
        "POST /v1/hooks/event HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-SpookLink-Token: {}\r\nConnection: close\r\n\r\n{}",
        runtime.local_port,
        body.len(),
        runtime.local_token,
        body
    );
    stream.write_all(request.as_bytes()).ok()?;

    let mut response = [0u8; 512];
    let _ = stream.read(&mut response);
    Some(())
}

fn read_stdin_json() -> Option<serde_json::Value> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut stdin = std::io::stdin();

    loop {
        if let Ok(text) = std::str::from_utf8(&buffer) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    return Some(value);
                }
            }
        }
        if Instant::now() >= deadline || buffer.len() > 4 * 1024 * 1024 {
            break;
        }
        match stdin.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
            Err(_) => break,
        }
    }

    let text = std::str::from_utf8(&buffer).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    serde_json::from_str(text).ok()
}

fn event_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--event" {
            return args.next();
        }
        if let Some(value) = arg.strip_prefix("--event=") {
            return Some(value.to_string());
        }
    }
    None
}

fn read_runtime() -> Option<RuntimeFile> {
    let path = runtime_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn runtime_path() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()
        .map(|dirs| dirs.data_local_dir().to_path_buf())
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    Some(base.join("SpookLink").join("runtime.json"))
}
