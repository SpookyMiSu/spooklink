use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::ExitCode,
    time::Duration,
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
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).ok()?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let event = HookEvent::from_value(&value);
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
