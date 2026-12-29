use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, Utc};
use spooklink_core::transcripts::{
    interpret_transcript, TranscriptSnapshot,
};
use tracing::debug;

const TAIL_BYTES: u64 = 384 * 1024;
const MAX_FILES_PER_SCAN: usize = 16;

#[derive(Debug, Clone)]
pub struct TranscriptUpdate {
    pub session_id: String,
    pub project: String,
    pub snapshot: TranscriptSnapshot,
}

#[derive(Debug, Clone)]
pub struct WatcherConfig {
    pub active_window: Duration,
    pub question_idle_seconds: i64,
    pub approval_idle_seconds: i64,
    pub done_idle_seconds: i64,
}

impl Default for WatcherConfig {
    fn default() -> Self {
        Self {
            active_window: Duration::from_secs(30 * 60),
            question_idle_seconds: 3,
            approval_idle_seconds: 15,
            done_idle_seconds: 4,
        }
    }
}

#[derive(Debug, Default)]
pub struct TranscriptWatcher {
    seen: HashMap<PathBuf, SeenFile>,
}

#[derive(Debug, Clone)]
struct SeenFile {
    modified_ms: i64,
    size: u64,
    last_event_key: String,
}

impl TranscriptWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scan(
        &mut self,
        storage_root: &Path,
        now: DateTime<Utc>,
        config: &WatcherConfig,
    ) -> Vec<TranscriptUpdate> {
        let mut updates = Vec::new();
        let files = discover_transcripts(storage_root, now, config.active_window);
        for file in files {
            let metadata = match fs::metadata(&file.path) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            let size = metadata.len();
            let modified_ms = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0);

            if let Some(seen) = self.seen.get(&file.path) {
                if seen.modified_ms == modified_ms && seen.size == size {
                    continue;
                }
            }

            let Some(content) = read_tail(&file.path, TAIL_BYTES) else {
                continue;
            };
            let snapshot = interpret_transcript(
                &content,
                now,
                config.question_idle_seconds,
                config.approval_idle_seconds,
                config.done_idle_seconds,
            );

            let previous_key = self
                .seen
                .get(&file.path)
                .map(|seen| seen.last_event_key.clone());
            self.seen.insert(
                file.path.clone(),
                SeenFile {
                    modified_ms,
                    size,
                    last_event_key: snapshot.last_event_key.clone(),
                },
            );

            if previous_key.as_deref() == Some(snapshot.last_event_key.as_str()) {
                continue;
            }
            if snapshot.status == spooklink_protocol::SessionStatus::Unknown {
                continue;
            }

            debug!(
                "transcript actualizado: {} ({} -> {:?})",
                file.session_id, file.project, snapshot.status
            );
            updates.push(TranscriptUpdate {
                session_id: file.session_id,
                project: file.project,
                snapshot,
            });
        }
        updates
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredTranscript {
    pub session_id: String,
    pub project: String,
    pub path: PathBuf,
}

pub fn workspace_storage_root() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("SPOOKLINK_WORKSPACE_STORAGE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let base = directories::BaseDirs::new()?;
    let candidates = [
        base.config_dir().join("Code").join("User").join("workspaceStorage"),
        base.config_dir()
            .join("Code - Insiders")
            .join("User")
            .join("workspaceStorage"),
    ];
    candidates.into_iter().find(|path| path.is_dir())
}

pub fn discover_transcripts(
    storage_root: &Path,
    now: DateTime<Utc>,
    active_window: Duration,
) -> Vec<DiscoveredTranscript> {
    let mut files: Vec<(DateTime<Utc>, DiscoveredTranscript)> = Vec::new();
    let entries = match fs::read_dir(storage_root) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let max_age_ms = active_window.as_millis() as i64;

    for entry in entries.flatten() {
        let workspace_dir = entry.path();
        if !workspace_dir.is_dir() {
            continue;
        }
        let project = read_workspace_project(&workspace_dir);
        let transcript_dir = workspace_dir
            .join("GitHub.copilot-chat")
            .join("transcripts");
        let Ok(transcripts) = fs::read_dir(&transcript_dir) else {
            continue;
        };
        for transcript in transcripts.flatten() {
            let path = transcript.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            let modified = match meta.modified() {
                Ok(time) => DateTime::<Utc>::from(time),
                Err(_) => continue,
            };
            if (now - modified).num_milliseconds() > max_age_ms {
                continue;
            }
            files.push((
                modified,
                DiscoveredTranscript {
                    session_id: stem.to_string(),
                    project: project.clone(),
                    path,
                },
            ));
        }
    }

    files.sort_by(|left, right| right.0.cmp(&left.0));
    files
        .into_iter()
        .take(MAX_FILES_PER_SCAN)
        .map(|(_, file)| file)
        .collect()
}

fn read_workspace_project(workspace_dir: &Path) -> String {
    let workspace_json = workspace_dir.join("workspace.json");
    let Ok(raw) = fs::read_to_string(&workspace_json) else {
        return String::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return String::new();
    };
    let uri = value
        .get("folder")
        .or_else(|| value.get("workspace"))
        .and_then(|item| item.as_str())
        .unwrap_or_default();
    project_from_uri(uri)
}

pub fn project_from_uri(uri: &str) -> String {
    let decoded = percent_decode(uri);
    let without_prefix = decoded
        .strip_prefix("file:///")
        .or_else(|| decoded.strip_prefix("file://"))
        .unwrap_or(&decoded);
    let normalized = without_prefix.replace('\\', "/");
    let leaf = normalized
        .trim_end_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .last()
        .unwrap_or_default();
    leaf.trim_end_matches(".code-workspace").to_string()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                output.push(byte);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).to_string()
}

fn read_tail(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let start = size.saturating_sub(max_bytes);
    if start > 0 {
        file.seek(SeekFrom::Start(start)).ok()?;
    }
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).ok()?;
    let text = String::from_utf8_lossy(&buffer).to_string();
    if start == 0 {
        return Some(text);
    }
    let newline = text.find('\n')?;
    Some(text[newline + 1..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn decodes_workspace_folder_uri() {
        assert_eq!(project_from_uri("file:///c%3A/Programacion/spooklink"), "spooklink");
        assert_eq!(project_from_uri("file:///home/demo/mi%20proyecto"), "mi proyecto");
        assert_eq!(
            project_from_uri("file:///c%3A/work/Area%20de%20trabajo%20demo.code-workspace"),
            "Area de trabajo demo"
        );
        assert_eq!(project_from_uri(""), "");
    }

    #[test]
    fn discovers_only_recent_transcripts() {
        let root = std::env::temp_dir().join(format!("spooklink-watcher-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("abc123");
        let transcripts = workspace.join("GitHub.copilot-chat").join("transcripts");
        fs::create_dir_all(&transcripts).expect("crear directorios");
        fs::write(
            workspace.join("workspace.json"),
            "{\"folder\":\"file:///c%3A/work/demo\"}",
        )
        .expect("workspace.json");
        fs::write(transcripts.join("session-1.jsonl"), "{}").expect("transcript");

        let now = Utc::now();
        let found = discover_transcripts(&root, now, Duration::from_secs(300));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session_id, "session-1");
        assert_eq!(found[0].project, "demo");

        let old_now = Utc.with_ymd_and_hms(2030, 1, 1, 0, 0, 0).unwrap();
        let none = discover_transcripts(&root, old_now, Duration::from_secs(300));
        assert!(none.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_emits_update_once_per_event_key() {
        let root = std::env::temp_dir().join(format!("spooklink-scan-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("h1");
        let transcripts = workspace.join("GitHub.copilot-chat").join("transcripts");
        fs::create_dir_all(&transcripts).expect("crear directorios");
        fs::write(
            workspace.join("workspace.json"),
            "{\"folder\":\"file:///c%3A/work/demo\"}",
        )
        .expect("workspace.json");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../spooklink-core/testdata/transcripts/working.jsonl");
        let copied = transcripts.join("session-x.jsonl");
        fs::copy(fixture, &copied).expect("copiar fixture");
        if let Ok(file) = fs::File::options().write(true).open(&copied) {
            let _ = file.set_modified(std::time::SystemTime::now());
        }

        let now = Utc::now() + chrono::Duration::seconds(30);
        let mut watcher = TranscriptWatcher::new();
        let config = WatcherConfig {
            active_window: Duration::from_secs(3600),
            ..WatcherConfig::default()
        };

        let first = watcher.scan(&root, now, &config);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].session_id, "session-x");
        assert_eq!(first[0].project, "demo");

        let second = watcher.scan(&root, now, &config);
        assert!(second.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
