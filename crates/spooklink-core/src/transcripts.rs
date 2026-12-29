use chrono::{DateTime, Utc};
use serde_json::Value;
use spooklink_protocol::{
    attach_question_ids, extract_questions, is_local_question_tool, is_question_tool, PendingAction,
    PendingKind, SessionStatus,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptSnapshot {
    pub status: SessionStatus,
    pub tool: Option<String>,
    pub pending_action: Option<PendingAction>,
    /// Hay una herramienta pedida por el asistente que todavia no empezo a
    /// ejecutarse; hay que re-evaluar el archivo aunque no cambie para detectar
    /// la espera de permiso o de respuesta.
    pub awaiting_tool: bool,
    pub started_at: Option<DateTime<Utc>>,
    pub last_activity_at: Option<DateTime<Utc>>,
    pub last_event_key: String,
}

impl TranscriptSnapshot {
    pub fn status_for_empty_file() -> Self {
        Self {
            status: SessionStatus::Unknown,
            tool: None,
            pending_action: None,
            awaiting_tool: false,
            started_at: None,
            last_activity_at: None,
            last_event_key: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct PendingTool {
    tool_call_id: String,
    name: String,
    arguments: Value,
}

struct ParserState {
    status: SessionStatus,
    tool: Option<String>,
    pending_action: Option<PendingAction>,
    started_at: Option<DateTime<Utc>>,
    last_activity_at: Option<DateTime<Utc>>,
    last_event_key: String,
    last_event_type: String,
    last_timestamp: Option<DateTime<Utc>>,
    pending_message_at: Option<DateTime<Utc>>,
    pending_message_key: String,
    pending_tools: Vec<PendingTool>,
    started_calls: Vec<String>,
    error_active: bool,
    awaiting_tool: bool,
}

impl ParserState {
    fn new() -> Self {
        Self {
            status: SessionStatus::Unknown,
            tool: None,
            pending_action: None,
            started_at: None,
            last_activity_at: None,
            last_event_key: String::new(),
            last_event_type: String::new(),
            last_timestamp: None,
            pending_message_at: None,
            pending_message_key: String::new(),
            pending_tools: Vec::new(),
            started_calls: Vec::new(),
            error_active: false,
            awaiting_tool: false,
        }
    }

    fn record_event(&mut self, event_type: &str, timestamp: Option<DateTime<Utc>>, key: &str) {
        self.last_event_type = event_type.to_string();
        self.last_timestamp = timestamp;
        self.last_event_key = key.to_string();
        if let Some(stamp) = timestamp {
            self.last_activity_at = Some(stamp);
            if self.started_at.is_none() {
                self.started_at = Some(stamp);
            }
        }
    }

    fn start_working(&mut self) {
        self.status = SessionStatus::Working;
        self.pending_action = None;
        self.error_active = false;
    }

    fn clear_pending(&mut self) {
        self.pending_tools.clear();
        self.started_calls.clear();
        self.pending_message_at = None;
        self.pending_message_key.clear();
    }
}

/// Interpreta la cola visible de un transcript JSONL de Copilot.
///
/// El formato se considera no confiable: las líneas inválidas se ignoran y los
/// contenidos se recortan con los mismos límites del protocolo.
pub fn interpret_transcript(
    content: &str,
    now: DateTime<Utc>,
    question_idle_seconds: i64,
    approval_idle_seconds: i64,
    done_idle_seconds: i64,
) -> TranscriptSnapshot {
    let mut state = ParserState::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let event_type = value
            .get("type")
            .and_then(|item| item.as_str())
            .unwrap_or_default();
        if event_type.is_empty() {
            continue;
        }
        let data = value.get("data").unwrap_or(&Value::Null);
        let timestamp = value
            .get("timestamp")
            .and_then(|item| item.as_str())
            .and_then(parse_timestamp);
        let key = value
            .get("id")
            .and_then(|item| item.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("{event_type}:{}", timestamp.map(|t| t.timestamp_millis()).unwrap_or(0)));

        match event_type {
            "user.message" => {
                state.clear_pending();
                state.start_working();
                state.tool = None;
                state.pending_message_at = None;
                state.pending_message_key.clear();
                state.record_event(event_type, timestamp, &key);
            }
            "assistant.message" => {
                let requests = extract_tool_requests(data);
                if requests.is_empty() {
                    state.start_working();
                    state.tool = None;
                    state.clear_pending();
                } else {
                    state.pending_tools = requests;
                    state.started_calls.clear();
                    state.pending_message_at = timestamp;
                    state.pending_message_key = key.clone();
                    state.start_working();
                    state.pending_message_at = timestamp;
                }
                state.record_event(event_type, timestamp, &key);
            }
            "tool.execution_start" => {
                if let Some(call_id) = data.get("toolCallId").and_then(|v| v.as_str()) {
                    state.started_calls.push(call_id.to_string());
                }
                state.start_working();
                state.tool = data
                    .get("toolName")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
                state.record_event(event_type, timestamp, &key);
            }
            "tool.execution_complete" => {
                if let Some(call_id) = data.get("toolCallId").and_then(|v| v.as_str()) {
                    state.started_calls.push(call_id.to_string());
                }
                if state.status != SessionStatus::Error {
                    state.status = SessionStatus::Working;
                }
                state.record_event(event_type, timestamp, &key);
            }
            "assistant.turn_start" => {
                if state.status == SessionStatus::Unknown {
                    state.start_working();
                }
                state.record_event(event_type, timestamp, &key);
            }
            "assistant.turn_end" => {
                state.record_event(event_type, timestamp, &key);
            }
            "error" | "session.error" | "assistant.error" | "tool.error" => {
                state.error_active = true;
                state.status = SessionStatus::Error;
                state.tool = None;
                state.pending_action = None;
                state.clear_pending();
                state.record_event(event_type, timestamp, &key);
            }
            _ => {
                state.record_event(event_type, timestamp, &key);
            }
        }
    }

    finalize(state, now, question_idle_seconds, approval_idle_seconds, done_idle_seconds)
}

fn finalize(
    mut state: ParserState,
    now: DateTime<Utc>,
    question_idle_seconds: i64,
    approval_idle_seconds: i64,
    done_idle_seconds: i64,
) -> TranscriptSnapshot {
    let reference_time = state.pending_message_at.or(state.last_timestamp).unwrap_or(now);
    let idle_seconds = (now - reference_time).num_seconds().max(0);

    let active_pending: Vec<PendingTool> = state
        .pending_tools
        .iter()
        .filter(|tool| !state.started_calls.contains(&tool.tool_call_id))
        .cloned()
        .collect();
    state.awaiting_tool = !active_pending.is_empty();

    if state.error_active {
        state.awaiting_tool = false;
        return snapshot_from(state);
    }

    if !active_pending.is_empty() {
        let ask_tools: Vec<&PendingTool> = active_pending
            .iter()
            .filter(|tool| is_question_tool(&tool.name))
            .collect();
        if !ask_tools.is_empty() {
            if idle_seconds >= question_idle_seconds {
                let first = ask_tools[0];
                let request_id = if first.tool_call_id.trim().is_empty() {
                    None
                } else {
                    Some(first.tool_call_id.clone())
                };
                let questions = attach_question_ids(
                    extract_questions(&first.arguments),
                    request_id.as_deref(),
                );
                let title = questions
                    .first()
                    .map(|question| question.header.clone())
                    .filter(|header| !header.trim().is_empty())
                    .unwrap_or_else(|| "Pregunta pendiente".to_string());
                state.status = SessionStatus::NeedsInput;
                state.tool = Some(first.name.clone());
                state.pending_action = Some(PendingAction {
                    kind: PendingKind::Question,
                    tool: first.name.clone(),
                    title,
                    questions,
                    request_id,
                    answerable: is_local_question_tool(&first.name),
                });
            } else {
                state.status = SessionStatus::Working;
                state.tool = Some(ask_tools[0].name.clone());
                state.pending_action = None;
            }
            return snapshot_from(state);
        }

        if idle_seconds >= approval_idle_seconds {
            let first = &active_pending[0];
            let request_id = if first.tool_call_id.trim().is_empty() {
                None
            } else {
                Some(first.tool_call_id.clone())
            };
            state.status = SessionStatus::NeedsInput;
            state.tool = Some(first.name.clone());
            state.pending_action = Some(PendingAction {
                kind: PendingKind::Approval,
                tool: first.name.clone(),
                title: format!("Permiso para ejecutar {}", first.name),
                questions: Vec::new(),
                request_id,
                answerable: true,
            });
            return snapshot_from(state);
        }

        state.status = SessionStatus::Working;
        state.tool = Some(active_pending[0].name.clone());
        state.pending_action = None;
        return snapshot_from(state);
    }

    if state.last_event_type == "assistant.turn_end" {
        if idle_seconds >= done_idle_seconds {
            state.status = SessionStatus::Done;
            state.tool = None;
            state.pending_action = None;
        } else {
            state.status = SessionStatus::Working;
            state.pending_action = None;
        }
        return snapshot_from(state);
    }

    if state.status == SessionStatus::Unknown && state.last_timestamp.is_some() {
        state.status = SessionStatus::Working;
    }

    snapshot_from(state)
}

fn snapshot_from(state: ParserState) -> TranscriptSnapshot {
    TranscriptSnapshot {
        status: state.status,
        tool: state.tool,
        pending_action: state.pending_action,
        awaiting_tool: state.awaiting_tool,
        started_at: state.started_at,
        last_activity_at: state.last_activity_at,
        last_event_key: state.last_event_key,
    }
}

fn extract_tool_requests(data: &Value) -> Vec<PendingTool> {
    let Some(requests) = data.get("toolRequests").and_then(|item| item.as_array()) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for request in requests {
        let Some(name) = request.get("name").and_then(|item| item.as_str()) else {
            continue;
        };
        let tool_call_id = request
            .get("toolCallId")
            .or_else(|| request.get("id"))
            .and_then(|item| item.as_str())
            .unwrap_or_default()
            .to_string();
        let arguments = request
            .get("arguments")
            .map(|item| match item {
                Value::String(text) => serde_json::from_str::<Value>(text).unwrap_or(Value::Null),
                other => other.clone(),
            })
            .unwrap_or(Value::Null);
        result.push(PendingTool {
            tool_call_id,
            name: name.to_string(),
            arguments,
        });
    }
    result
}

fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|stamp| stamp.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("timestamp")
            .with_timezone(&Utc)
    }

    #[test]
    fn turn_end_after_idle_is_done() {
        let content = include_str!("../testdata/transcripts/done.jsonl");
        let snapshot = interpret_transcript(
            content,
            now("2026-12-28T22:00:10Z"),
            3,
            15,
            3,
        );
        assert_eq!(snapshot.status, SessionStatus::Done);
        assert!(snapshot.pending_action.is_none());
        assert!(snapshot.tool.is_none());
    }

    #[test]
    fn pending_question_is_detected() {
        let content = include_str!("../testdata/transcripts/question.jsonl");
        let snapshot = interpret_transcript(
            content,
            now("2026-12-28T22:00:10Z"),
            3,
            15,
            3,
        );
        assert_eq!(snapshot.status, SessionStatus::NeedsInput);
        let pending = snapshot.pending_action.expect("pending");
        assert_eq!(pending.kind, PendingKind::Question);
        assert_eq!(pending.tool, "vscode_askQuestions");
        assert_eq!(pending.questions.len(), 1);
        assert_eq!(pending.questions[0].options, vec!["Viajes", "Posiciones"]);
        assert_eq!(snapshot.tool.as_deref(), Some("vscode_askQuestions"));
    }

    #[test]
    fn pending_approval_respects_stability_window() {
        let content = include_str!("../testdata/transcripts/approval.jsonl");
        let recent = interpret_transcript(
            content,
            now("2026-12-28T22:00:05Z"),
            3,
            15,
            3,
        );
        assert_eq!(recent.status, SessionStatus::Working);
        assert!(recent.pending_action.is_none());

        let stable = interpret_transcript(
            content,
            now("2026-12-28T22:00:40Z"),
            3,
            15,
            3,
        );
        assert_eq!(stable.status, SessionStatus::NeedsInput);
        let pending = stable.pending_action.expect("pending");
        assert_eq!(pending.kind, PendingKind::Approval);
        assert_eq!(pending.tool, "run_in_terminal");
    }

    #[test]
    fn error_event_sets_error_until_next_prompt() {
        let content = include_str!("../testdata/transcripts/error.jsonl");
        let snapshot = interpret_transcript(
            content,
            now("2026-12-28T22:00:10Z"),
            3,
            15,
            3,
        );
        assert_eq!(snapshot.status, SessionStatus::Error);
        assert!(snapshot.pending_action.is_none());
    }

    #[test]
    fn working_tool_is_reported() {
        let content = include_str!("../testdata/transcripts/working.jsonl");
        let snapshot = interpret_transcript(
            content,
            now("2026-12-28T22:00:05Z"),
            3,
            15,
            3,
        );
        assert_eq!(snapshot.status, SessionStatus::Working);
        assert_eq!(snapshot.tool.as_deref(), Some("read_file"));
        assert!(snapshot.pending_action.is_none());
    }

    #[test]
    fn invalid_lines_are_ignored() {
        let content = "not-json\n{\"type\":\"user.message\",\"timestamp\":\"2026-12-28T22:00:00Z\"}\n{broken";
        let snapshot = interpret_transcript(
            content,
            now("2026-12-28T22:00:05Z"),
            3,
            15,
            3,
        );
        assert_eq!(snapshot.status, SessionStatus::Working);
    }
}
