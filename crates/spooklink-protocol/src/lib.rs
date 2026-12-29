use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Unknown,
    Working,
    NeedsInput,
    Done,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuestion {
    #[serde(default)]
    pub id: String,
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default = "default_true")]
    pub allow_freeform_input: bool,
}

fn default_true() -> bool {
    true
}

impl PendingQuestion {
    pub fn with_id(mut self, id: String) -> Self {
        self.id = id;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingKind {
    Question,
    Approval,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAction {
    pub kind: PendingKind,
    pub tool: String,
    pub title: String,
    #[serde(default)]
    pub questions: Vec<PendingQuestion>,
    /// Identificador de la llamada (toolCallId / resolveId del carrusel)
    /// necesario para responder una pregunta o confirmar una herramienta.
    #[serde(default)]
    pub request_id: Option<String>,
    /// `true` si la accion se puede resolver desde la app. Las elicitaciones
    /// del chat CLI (`ask_user`) aun no se pueden responder desde aqui.
    #[serde(default = "default_true")]
    pub answerable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub session_id: String,
    pub project: String,
    /// Titulo de la sesion de chat que muestra VS Code, si se conoce.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub window_id: Option<String>,
    pub status: SessionStatus,
    pub tool: Option<String>,
    pub started_at: DateTime<Utc>,
    pub last_activity_at: DateTime<Utc>,
    pub pending_action: Option<PendingAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquipmentInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum DaemonMessage {
    Snapshot {
        protocol: u32,
        equipment: EquipmentInfo,
        sessions: Vec<SessionView>,
    },
    SessionUpdated {
        session: SessionView,
    },
    SessionRemoved {
        session_id: String,
    },
    FocusRequest {
        session_id: String,
        window_id: Option<String>,
    },
    FocusResult {
        session_id: String,
        ok: bool,
        window_id: Option<String>,
        message: Option<String>,
    },
    ActionResult {
        kind: String,
        session_id: String,
        ok: bool,
        message: Option<String>,
    },
    Pong,
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ClientMessage {
    Auth {
        token: String,
        device_id: String,
    },
    SessionFocus {
        session_id: String,
    },
    SessionPin {
        session_id: String,
        pinned: bool,
    },
    QuestionAnswer {
        session_id: String,
        request_id: String,
        answers: serde_json::Value,
    },
    ApprovalDecision {
        session_id: String,
        approve: bool,
    },
    Ping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEventKind {
    SessionStart,
    UserPromptSubmitted,
    PreToolUse,
    PostToolUse,
    AgentStop,
    ErrorOccurred,
    Notification,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookEvent {
    pub event: HookEventKind,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub tool_name: Option<String>,
    pub tool_call_id: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub questions: Vec<PendingQuestion>,
    pub recoverable: Option<bool>,
    pub message: Option<String>,
}

impl HookEvent {
    pub fn from_value(value: &serde_json::Value) -> Self {
        Self::from_value_with_event(value, None)
    }

    pub fn from_value_with_event(value: &serde_json::Value, explicit_event: Option<&str>) -> Self {
        // El chat CLI envia los argumentos de la herramienta como texto JSON en
        // `toolArgs`; se normaliza antes de leerlos.
        let normalized = normalize_hook_payload(value);
        let value = &normalized;
        let event_name = explicit_event
            .map(ToString::to_string)
            .or_else(|| first_string(value, &["hook_event_name", "hookEventName", "event", "type"]))
            .unwrap_or_default();
        let event = event_kind_from_name(&event_name);

        let session_id = first_string(value, &["sessionId", "session_id", "sessionID"]);
        let cwd = first_string(value, &["cwd", "workingDirectory", "workspaceFolder"]);
        let first_call = value
            .get("toolCalls")
            .and_then(|calls| calls.as_array())
            .and_then(|calls| calls.first());
        let tool_name = first_string(value, &["tool_name", "toolName", "tool"]).or_else(|| {
            first_call.and_then(|call| first_string(call, &["name", "toolName", "tool_name"]))
        });
        let tool_call_id = first_string(
            value,
            &["tool_use_id", "toolCallId", "toolCallID", "tool_call_id", "id"],
        )
        .or_else(|| {
            first_call.and_then(|call| {
                first_string(call, &["id", "toolCallId", "toolCallID", "tool_use_id"])
            })
        })
        .map(|id| id.split("__vscode").next().unwrap_or(&id).to_string());
        let message = first_string(value, &["message", "errorMessage"]).map(|text| truncate(&text, 500));
        let title = first_non_empty(&[
            first_string(value, &["title"]),
            message.clone(),
            first_string(value, &["notification_type", "notificationType"]),
        ])
        .map(|text| truncate(&text, 200));

        let recoverable = value
            .get("recoverable")
            .and_then(|item| item.as_bool())
            .or_else(|| value.get("error").and_then(|error| error.get("recoverable")).and_then(|item| item.as_bool()));

        let questions = extract_questions(value);

        let questions = attach_question_ids(questions, tool_call_id.as_deref());

        Self {
            event,
            session_id,
            cwd,
            tool_name,
            tool_call_id,
            title,
            questions,
            recoverable,
            message,
        }
    }

    pub fn is_question_event(&self) -> bool {
        self.event == HookEventKind::PreToolUse
            && self
                .tool_name
                .as_deref()
                .map(is_question_tool)
                .unwrap_or(false)
    }
}

pub fn event_kind_from_name(name: &str) -> HookEventKind {
    match normalize_name(name).as_str() {
        "sessionstart" | "session_start" => HookEventKind::SessionStart,
        "userpromptsubmitted" | "user_prompt_submitted" => HookEventKind::UserPromptSubmitted,
        "pretooluse" | "pre_tool_use" => HookEventKind::PreToolUse,
        "posttooluse" | "post_tool_use" => HookEventKind::PostToolUse,
        "agentstop" | "agent_stop" => HookEventKind::AgentStop,
        "erroroccurred" | "error_occurred" => HookEventKind::ErrorOccurred,
        "notification" => HookEventKind::Notification,
        _ => HookEventKind::Unknown,
    }
}

pub fn is_question_tool(tool: &str) -> bool {
    let lower = tool.to_lowercase();
    lower.contains("ask_questions")
        || lower.contains("ask_question")
        || lower.contains("askquestions")
        || lower.contains("ask_user")
        || lower.contains("askuser")
}

/// La herramienta de preguntas del chat local de VS Code (carrusel), que es la
/// unica que puede responderse con `_chat.notifyQuestionCarouselAnswer`.
pub fn is_local_question_tool(tool: &str) -> bool {
    let lower = tool.to_lowercase();
    lower.contains("askquestions") || lower.contains("ask_questions") || lower.contains("askquestion")
}

pub fn extract_questions(value: &serde_json::Value) -> Vec<PendingQuestion> {
    let candidates = [
        value.pointer("/toolCalls/0/args/questions"),
        value.pointer("/toolCalls/0/args"),
        value.pointer("/toolCalls/0/arguments/questions"),
        value.pointer("/tool_input/questions"),
        value.pointer("/toolInput/questions"),
        value.pointer("/toolArgs/questions"),
        value.pointer("/toolArgs"),
        value.pointer("/tool_args/questions"),
        value.pointer("/args/questions"),
        value.pointer("/arguments/questions"),
        value.pointer("/input/questions"),
        value.pointer("/questions"),
    ];

    for candidate in candidates.into_iter().flatten() {
        let Some(items) = candidate.as_array() else {
            continue;
        };
        let mut questions = Vec::new();
        for item in items {
            let header = item
                .get("header")
                .and_then(|v| v.as_str())
                .unwrap_or("Pregunta")
                .to_string();
            let question = item
                .get("question")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let options = item
                .get("options")
                .and_then(|v| v.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|option| {
                            option
                                .as_str()
                                .map(ToString::to_string)
                                .or_else(|| {
                                    option
                                        .get("label")
                                        .and_then(|label| label.as_str())
                                        .map(ToString::to_string)
                                })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let multi_select = item
                .get("multiSelect")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let allow_freeform_input = item
                .get("allowFreeformInput")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            if !question.is_empty() {
                questions.push(PendingQuestion {
                    id: String::new(),
                    header,
                    question,
                    options,
                    multi_select,
                    allow_freeform_input,
                });
            }
        }
        if !questions.is_empty() {
            return questions;
        }
    }

    extract_schema_questions(value)
}

/// Las herramientas tipo `ask_user` del chat CLI describen la pregunta con un
/// JSON Schema (`message` + `requestedSchema.properties`). Se traduce a la
/// misma forma que `vscode_askQuestions` para mostrarla en la UI.
fn extract_schema_questions(value: &serde_json::Value) -> Vec<PendingQuestion> {
    let candidates = [
        value.pointer("/toolCalls/0/args/requestedSchema"),
        value.pointer("/toolCalls/0/args"),
        value.pointer("/toolCalls/0/arguments/requestedSchema"),
        value.pointer("/tool_input/requestedSchema"),
        value.pointer("/toolInput/requestedSchema"),
        value.pointer("/toolArgs/requestedSchema"),
        value.pointer("/toolArgs"),
        value.pointer("/tool_args/requestedSchema"),
        value.pointer("/args/requestedSchema"),
        value.pointer("/arguments/requestedSchema"),
        value.pointer("/input/requestedSchema"),
        value.pointer("/requestedSchema"),
    ];
    // Un objeto de argumentos que trae `properties` es ya el propio schema.
    let schema = candidates
        .into_iter()
        .flatten()
        .find(|item| item.is_object() && item.get("properties").is_some());
    let Some(schema) = schema else {
        return Vec::new();
    };
    let message = value
        .pointer("/toolCalls/0/args/message")
        .or_else(|| value.pointer("/tool_input/message"))
        .or_else(|| value.pointer("/toolInput/message"))
        .or_else(|| value.pointer("/toolArgs/message"))
        .or_else(|| value.pointer("/tool_args/message"))
        .or_else(|| value.pointer("/args/message"))
        .or_else(|| value.get("message"))
        .and_then(|item| item.as_str())
        .unwrap_or_default()
        .to_string();

    let mut questions = Vec::new();
    if let Some(properties) = schema.get("properties").and_then(|item| item.as_object()) {
        for (name, property) in properties {
            let title = property
                .get("title")
                .and_then(|item| item.as_str())
                .unwrap_or(name)
                .to_string();
            let description = property
                .get("description")
                .and_then(|item| item.as_str())
                .unwrap_or(&message)
                .to_string();
            let options: Vec<String> = property
                .get("enum")
                .or_else(|| property.pointer("/items/enum"))
                .and_then(|item| item.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            item.as_str()
                                .map(ToString::to_string)
                                .or_else(|| item.as_i64().map(|n| n.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let multi_select = property.get("type").and_then(|item| item.as_str()) == Some("array");
            let has_options =
                property.get("enum").is_some() || property.pointer("/items/enum").is_some();
            questions.push(PendingQuestion {
                id: String::new(),
                header: title,
                question: if description.trim().is_empty() {
                    message.clone()
                } else {
                    description
                },
                options,
                multi_select,
                allow_freeform_input: !has_options,
            });
        }
    }
    questions
}

/// Asigna a cada pregunta el id interno que usa VS Code en el carrusel:
/// `<resolveId>:<indice>`. Si ya vienen con id, se conserva.
pub fn attach_question_ids(
    questions: Vec<PendingQuestion>,
    request_id: Option<&str>,
) -> Vec<PendingQuestion> {
    let Some(request_id) = request_id.filter(|id| !id.trim().is_empty()) else {
        return questions;
    };
    questions
        .into_iter()
        .enumerate()
        .map(|(index, question)| {
            if question.id.is_empty() {
                question.with_id(format!("{request_id}:{index}"))
            } else {
                question
            }
        })
        .collect()
}

fn first_string(value: &serde_json::Value, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(item) = value.get(*name) {
            if let Some(text) = item.as_str() {
                if !text.trim().is_empty() {
                    return Some(text.trim().to_string());
                }
            }
        }
    }
    None
}

fn first_non_empty(values: &[Option<String>]) -> Option<String> {
    values.iter().flatten().find(|text| !text.trim().is_empty()).cloned()
}

/// El chat CLI envia los argumentos de la herramienta como texto JSON
/// (`toolArgs`, `arguments`, ...). Se convierten a objeto antes de leerlos.
fn normalize_hook_payload(value: &serde_json::Value) -> serde_json::Value {
    const COERCED_FIELDS: [&str; 8] = [
        "toolArgs",
        "tool_args",
        "tool_input",
        "toolInput",
        "args",
        "arguments",
        "input",
        "toolArgsJson",
    ];
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    let mut result = serde_json::Map::with_capacity(object.len());
    for (key, item) in object {
        if COERCED_FIELDS.contains(&key.as_str()) {
            if let Some(parsed) = parse_json_field(item) {
                result.insert(key.clone(), parsed);
                continue;
            }
        }
        if key == "toolCalls" {
            if let Some(calls) = item.as_array() {
                let normalized_calls = calls
                    .iter()
                    .map(|call| match call.as_object() {
                        Some(call_object) => {
                            let mut cloned = call_object.clone();
                            for field in ["args", "arguments", "input", "tool_input", "toolInput"] {
                                if let Some(parsed) = cloned.get(field).and_then(parse_json_field) {
                                    cloned.insert(field.to_string(), parsed);
                                }
                            }
                            serde_json::Value::Object(cloned)
                        }
                        None => call.clone(),
                    })
                    .collect();
                result.insert(key.clone(), serde_json::Value::Array(normalized_calls));
                continue;
            }
        }
        result.insert(key.clone(), item.clone());
    }
    serde_json::Value::Object(result)
}

fn parse_json_field(value: &serde_json::Value) -> Option<serde_json::Value> {
    let text = value.as_str()?.trim();
    if !text.starts_with('{') && !text.starts_with('[') {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(text).ok()
}

fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn truncate(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let mut result: String = clean.chars().take(max_chars).collect();
        result.push_str("...");
        result
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingPayload {
    pub version: u32,
    pub pc_id: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub fingerprint: String,
    pub code: String,
    pub expires_at: i64,
}

impl PairingPayload {
    pub fn to_uri(&self) -> String {
        let hosts = self.hosts.join(",");
        format!(
            "spooklink://pair?v={}&pc={}&host={}&port={}&fp={}&code={}&exp={}",
            self.version, self.pc_id, hosts, self.port, self.fingerprint, self.code, self.expires_at
        )
    }

    pub fn parse_uri(uri: &str) -> Result<Self, ProtocolError> {
        let rest = uri.strip_prefix("spooklink://pair?").ok_or(ProtocolError::InvalidPairingUri)?;
        let mut version = None;
        let mut pc_id = None;
        let mut hosts = None;
        let mut port = None;
        let mut fingerprint = None;
        let mut code = None;
        let mut expires_at = None;

        for pair in rest.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            match key {
                "v" => version = value.parse::<u32>().ok(),
                "pc" => pc_id = Some(value.to_string()),
                "host" => {
                    hosts = Some(
                        value
                            .split(',')
                            .filter(|item| !item.is_empty())
                            .map(ToString::to_string)
                            .collect::<Vec<_>>(),
                    )
                }
                "port" => port = value.parse::<u16>().ok(),
                "fp" => fingerprint = Some(value.to_string()),
                "code" => code = Some(value.to_string()),
                "exp" => expires_at = value.parse::<i64>().ok(),
                _ => {}
            }
        }

        Ok(Self {
            version: version.ok_or(ProtocolError::InvalidPairingUri)?,
            pc_id: pc_id.filter(|item| !item.is_empty()).ok_or(ProtocolError::InvalidPairingUri)?,
            hosts: hosts.filter(|items| !items.is_empty()).ok_or(ProtocolError::InvalidPairingUri)?,
            port: port.ok_or(ProtocolError::InvalidPairingUri)?,
            fingerprint: fingerprint
                .filter(|item| !item.is_empty())
                .ok_or(ProtocolError::InvalidPairingUri)?,
            code: code.filter(|item| !item.is_empty()).ok_or(ProtocolError::InvalidPairingUri)?,
            expires_at: expires_at.ok_or(ProtocolError::InvalidPairingUri)?,
        })
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProtocolError {
    #[error("invalid pairing URI")]
    InvalidPairingUri,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairClaimRequest {
    pub pc_id: String,
    pub code: String,
    pub device_id: String,
    pub device_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairClaimResponse {
    pub token: String,
    pub device_id: String,
    pub equipment: EquipmentInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRegistration {
    pub window_id: String,
    pub workspace_name: String,
    pub workspaces: Vec<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub focused: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_uri_roundtrip() {
        let payload = PairingPayload {
            version: 1,
            pc_id: "pc-1".to_string(),
            hosts: vec!["192.168.1.10".to_string(), "127.0.0.1".to_string()],
            port: 17891,
            fingerprint: "ab".repeat(32),
            code: "code-123".to_string(),
            expires_at: 1_800_000_000,
        };

        let uri = payload.to_uri();
        let parsed = PairingPayload::parse_uri(&uri).expect("uri valid");
        assert_eq!(payload, parsed);
    }

    #[test]
    fn normalizes_hook_payload_with_tool_questions() {
        let payload = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "sessionId": "s1",
            "cwd": "C:\\work\\demo",
            "tool_name": "vscode_askQuestions",
            "tool_input": {
                "questions": [
                    {
                        "header": "Alcance",
                        "question": "Con que pestanas arrancamos?",
                        "options": ["Viajes", { "label": "Posiciones" }]
                    }
                ]
            }
        });

        let event = HookEvent::from_value(&payload);
        assert_eq!(event.event, HookEventKind::PreToolUse);
        assert!(event.is_question_event());
        assert_eq!(event.questions.len(), 1);
        assert_eq!(event.questions[0].options, vec!["Viajes", "Posiciones"]);
    }

    #[test]
    fn reads_tool_calls_array_from_copilot_runtime() {
        let payload = serde_json::json!({
            "sessionId": "s2",
            "cwd": "c:\\Users\\demo\\.copilot\\chats\\abc",
            "toolCalls": [
                {
                    "id": "call-1",
                    "name": "vscode_askQuestions",
                    "args": {
                        "questions": [
                            { "header": "H", "question": "Q?", "options": ["A"] }
                        ]
                    }
                }
            ]
        });

        let event = HookEvent::from_value_with_event(&payload, Some("preToolUse"));
        assert_eq!(event.event, HookEventKind::PreToolUse);
        assert_eq!(event.tool_name.as_deref(), Some("vscode_askQuestions"));
        assert!(event.is_question_event());
        assert_eq!(event.questions.len(), 1);
        assert_eq!(event.questions[0].question, "Q?");
    }

    #[test]
    fn reads_cli_tool_args_sent_as_json_string() {
        let payload = serde_json::json!({
            "hookEventName": "preToolUse",
            "sessionId": "cli-1",
            "cwd": "C:\\work\\cli",
            "toolName": "ask_user",
            "toolCallId": "call-9",
            "toolArgs": "{\"message\":\"Que entorno?\",\"requestedSchema\":{\"type\":\"object\",\"properties\":{\"entorno\":{\"type\":\"string\",\"title\":\"Entorno\",\"enum\":[\"Staging\",\"Produccion\"]}}}}"
        });

        let event = HookEvent::from_value(&payload);
        assert_eq!(event.event, HookEventKind::PreToolUse);
        assert_eq!(event.tool_name.as_deref(), Some("ask_user"));
        assert!(event.is_question_event());
        assert_eq!(event.tool_call_id.as_deref(), Some("call-9"));
        assert_eq!(event.questions.len(), 1);
        assert_eq!(event.questions[0].id, "call-9:0");
        assert_eq!(event.questions[0].header, "Entorno");
        assert_eq!(event.questions[0].options, vec!["Staging", "Produccion"]);
        assert!(!event.questions[0].allow_freeform_input);
    }

    #[test]
    fn reads_cli_tool_calls_arguments_as_json_string() {
        let args = serde_json::json!({
            "questions": [
                {
                    "header": "Ruta",
                    "question": "A donde?",
                    "options": ["LAN", "ADB"],
                    "multiSelect": true
                }
            ]
        });
        let payload = serde_json::json!({
            "toolCalls": [
                { "id": "call-10", "name": "ask_questions", "arguments": args.to_string() }
            ]
        });

        let event = HookEvent::from_value_with_event(&payload, Some("preToolUse"));
        assert_eq!(event.questions.len(), 1);
        assert_eq!(event.questions[0].id, "call-10:0");
        assert_eq!(event.questions[0].options, vec!["LAN", "ADB"]);
        assert!(event.questions[0].multi_select);
    }
}
