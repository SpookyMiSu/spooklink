use std::collections::HashMap;

use chrono::{DateTime, Utc};
use spooklink_protocol::{
    HookEvent, HookEventKind, PendingAction, PendingKind, SessionStatus, SessionView,
};

#[derive(Debug, Clone)]
struct SessionState {
    session_id: String,
    project: String,
    window_id: Option<String>,
    status: SessionStatus,
    tool: Option<String>,
    started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    pending_action: Option<PendingAction>,
}

impl SessionState {
    fn new(session_id: String, project: String, now: DateTime<Utc>) -> Self {
        Self {
            session_id,
            project,
            window_id: None,
            status: SessionStatus::Unknown,
            tool: None,
            started_at: now,
            last_activity_at: now,
            pending_action: None,
        }
    }

    fn view(&self) -> SessionView {
        SessionView {
            session_id: self.session_id.clone(),
            project: self.project.clone(),
            window_id: self.window_id.clone(),
            status: self.status,
            tool: self.tool.clone(),
            started_at: self.started_at,
            last_activity_at: self.last_activity_at,
            pending_action: self.pending_action.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub struct SessionTracker {
    sessions: HashMap<String, SessionState>,
}

impl SessionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_hook_event(&mut self, event: &HookEvent) -> SessionView {
        self.apply_hook_event_at(event, Utc::now())
    }

    pub fn apply_hook_event_at(&mut self, event: &HookEvent, now: DateTime<Utc>) -> SessionView {
        let session_id = event
            .session_id
            .clone()
            .filter(|item| !item.trim().is_empty())
            .unwrap_or_else(|| "local".to_string());
        let project = project_from_cwd(event.cwd.as_deref());

        let state = self
            .sessions
            .entry(session_id.clone())
            .or_insert_with(|| SessionState::new(session_id, project.clone(), now));

        if state.project.is_empty() && !project.is_empty() {
            state.project = project;
        }
        state.last_activity_at = now;

        match event.event {
            HookEventKind::SessionStart | HookEventKind::Unknown => {}
            HookEventKind::UserPromptSubmitted => {
                state.status = SessionStatus::Working;
                state.tool = None;
                state.pending_action = None;
            }
            HookEventKind::PreToolUse => {
                let tool = event.tool_name.clone().unwrap_or_default();
                if event.is_question_event() {
                    state.status = SessionStatus::NeedsInput;
                    state.tool = non_empty(Some(tool.clone()));
                    state.pending_action = Some(PendingAction {
                        kind: PendingKind::Question,
                        tool: tool.clone(),
                        title: event
                            .title
                            .clone()
                            .unwrap_or_else(|| "Pregunta pendiente".to_string()),
                        questions: event.questions.clone(),
                    });
                } else {
                    state.status = SessionStatus::Working;
                    state.tool = non_empty(Some(tool));
                    state.pending_action = None;
                }
            }
            HookEventKind::PostToolUse => {
                state.status = SessionStatus::Working;
                state.tool = event.tool_name.clone();
                state.pending_action = None;
            }
            HookEventKind::AgentStop => {
                state.status = SessionStatus::Done;
                state.tool = None;
                state.pending_action = None;
            }
            HookEventKind::ErrorOccurred => {
                if event.recoverable == Some(true) {
                    state.status = SessionStatus::Working;
                } else {
                    state.status = SessionStatus::Error;
                    state.tool = None;
                    state.pending_action = None;
                }
            }
            HookEventKind::Notification => {
                let label = event
                    .title
                    .clone()
                    .or_else(|| event.message.clone())
                    .unwrap_or_default()
                    .to_lowercase();
                if label.contains("permission") || label.contains("elicitation") {
                    state.status = SessionStatus::NeedsInput;
                    state.pending_action = Some(PendingAction {
                        kind: PendingKind::Approval,
                        tool: event.tool_name.clone().unwrap_or_default(),
                        title: event
                            .title
                            .clone()
                            .unwrap_or_else(|| "Aprobacion pendiente".to_string()),
                        questions: Vec::new(),
                    });
                } else {
                    state.status = SessionStatus::Working;
                }
            }
        }

        state.view()
    }

    pub fn remove_session(&mut self, session_id: &str) -> Option<SessionView> {
        self.sessions.remove(session_id).map(|state| state.view())
    }

    pub fn get(&self, session_id: &str) -> Option<SessionView> {
        self.sessions.get(session_id).map(SessionState::view)
    }

    pub fn snapshot(&self) -> Vec<SessionView> {
        let mut views: Vec<SessionView> = self.sessions.values().map(SessionState::view).collect();
        views.sort_by(|left, right| {
            right
                .last_activity_at
                .cmp(&left.last_activity_at)
                .then_with(|| left.session_id.cmp(&right.session_id))
        });
        views
    }
}

fn project_from_cwd(cwd: Option<&str>) -> String {
    let Some(cwd) = cwd else {
        return String::new();
    };
    let trimmed = cwd.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed.replace('\\', "/").to_lowercase();
    if normalized.contains("/.copilot/chats/") || normalized.contains("/.copilot/chats") {
        return "Chat CLI".to_string();
    }
    trimmed
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .last()
        .unwrap_or_default()
        .to_string()
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|item| !item.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spooklink_protocol::{PendingKind, PendingQuestion};

    fn event(kind: HookEventKind) -> HookEvent {
        HookEvent {
            event: kind,
            session_id: Some("s1".to_string()),
            cwd: Some("C:\\work\\demo".to_string()),
            tool_name: None,
            title: None,
            questions: Vec::new(),
            recoverable: None,
            message: None,
        }
    }

    #[test]
    fn prompt_then_question_then_done() {
        let mut tracker = SessionTracker::new();

        let working = tracker.apply_hook_event(&event(HookEventKind::UserPromptSubmitted));
        assert_eq!(working.status, SessionStatus::Working);
        assert_eq!(working.project, "demo");

        let mut question_event = event(HookEventKind::PreToolUse);
        question_event.tool_name = Some("vscode_askQuestions".to_string());
        question_event.title = Some("Alcance".to_string());
        question_event.questions = vec![PendingQuestion {
            header: "Alcance".to_string(),
            question: "Con que arrancamos?".to_string(),
            options: vec!["Viajes".to_string()],
        }];

        let waiting = tracker.apply_hook_event(&question_event);
        assert_eq!(waiting.status, SessionStatus::NeedsInput);
        let pending = waiting.pending_action.expect("pending action");
        assert_eq!(pending.kind, PendingKind::Question);
        assert_eq!(pending.questions.len(), 1);

        let done = tracker.apply_hook_event(&event(HookEventKind::AgentStop));
        assert_eq!(done.status, SessionStatus::Done);
        assert!(done.pending_action.is_none());
    }

    #[test]
    fn normal_tool_keeps_working_and_error_sets_error() {
        let mut tracker = SessionTracker::new();

        let mut pre = event(HookEventKind::PreToolUse);
        pre.tool_name = Some("read_file".to_string());
        let working = tracker.apply_hook_event(&pre);
        assert_eq!(working.status, SessionStatus::Working);
        assert_eq!(working.tool.as_deref(), Some("read_file"));

        let mut error = event(HookEventKind::ErrorOccurred);
        error.recoverable = Some(false);
        let failed = tracker.apply_hook_event(&error);
        assert_eq!(failed.status, SessionStatus::Error);

        let mut recoverable = event(HookEventKind::ErrorOccurred);
        recoverable.recoverable = Some(true);
        let recovered = tracker.apply_hook_event(&recoverable);
        assert_eq!(recovered.status, SessionStatus::Working);
    }

    #[test]
    fn cli_chat_cwd_uses_readable_project_name() {
        let mut cli_event = event(HookEventKind::UserPromptSubmitted);
        cli_event.cwd = Some("c:\\Users\\demo\\.copilot\\chats\\abc-123".to_string());

        let mut tracker = SessionTracker::new();
        let view = tracker.apply_hook_event(&cli_event);
        assert_eq!(view.project, "Chat CLI");
    }

    #[test]
    fn permission_notification_sets_needs_input() {
        let mut tracker = SessionTracker::new();
        let mut notification = event(HookEventKind::Notification);
        notification.title = Some("permission_prompt".to_string());

        let waiting = tracker.apply_hook_event(&notification);
        assert_eq!(waiting.status, SessionStatus::NeedsInput);
        assert_eq!(
            waiting.pending_action.map(|action| action.kind),
            Some(PendingKind::Approval)
        );
    }
}
