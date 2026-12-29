use std::collections::HashMap;

use chrono::{DateTime, Utc};
use spooklink_protocol::{
    attach_question_ids, is_local_question_tool, HookEvent, HookEventKind, PendingAction,
    PendingKind, SessionStatus, SessionView,
};

pub mod transcripts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionSource {
    Hook,
    Transcript,
}

#[derive(Debug, Clone)]
struct SessionState {
    session_id: String,
    project: String,
    title: Option<String>,
    window_id: Option<String>,
    status: SessionStatus,
    tool: Option<String>,
    started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    pending_action: Option<PendingAction>,
    source: SessionSource,
    source_key: String,
}

impl SessionState {
    fn new(session_id: String, project: String, now: DateTime<Utc>) -> Self {
        Self {
            session_id,
            project,
            title: None,
            window_id: None,
            status: SessionStatus::Unknown,
            tool: None,
            started_at: now,
            last_activity_at: now,
            pending_action: None,
            source: SessionSource::Hook,
            source_key: String::new(),
        }
    }

    fn view(&self) -> SessionView {
        SessionView {
            session_id: self.session_id.clone(),
            project: self.project.clone(),
            title: self.title.clone(),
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
        state.source = SessionSource::Hook;
        state.source_key.clear();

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
                    let questions = attach_question_ids(
                        event.questions.clone(),
                        event.tool_call_id.as_deref(),
                    );
                    let title = event
                        .title
                        .clone()
                        .or_else(|| questions.first().map(|question| question.header.clone()))
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or_else(|| "Pregunta pendiente".to_string());
                    state.pending_action = Some(PendingAction {
                        kind: PendingKind::Question,
                        tool: tool.clone(),
                        title,
                        questions,
                        request_id: event.tool_call_id.clone(),
                        answerable: is_local_question_tool(&tool),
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
                        request_id: event.tool_call_id.clone(),
                        answerable: true,
                    });
                } else {
                    state.status = SessionStatus::Working;
                }
            }
        }

        state.view()
    }

    pub fn apply_transcript_snapshot(
        &mut self,
        session_id: &str,
        project: &str,
        title: Option<&str>,
        snapshot: &transcripts::TranscriptSnapshot,
        now: DateTime<Utc>,
    ) -> Option<SessionView> {
        if session_id.trim().is_empty() {
            return None;
        }
        let title = title.map(str::trim).filter(|value| !value.is_empty());
        let mut is_new = false;
        let state = match self.sessions.get_mut(session_id) {
            Some(state) => state,
            None => {
                is_new = true;
                self.sessions.insert(
                    session_id.to_string(),
                    SessionState::new(session_id.to_string(), project.to_string(), now),
                );
                self.sessions.get_mut(session_id)?
            }
        };

        if !is_new {
            let snapshot_is_approval = snapshot
                .pending_action
                .as_ref()
                .map(|action| action.kind == PendingKind::Approval)
                .unwrap_or(false);
            if state.source == SessionSource::Hook {
                // Los hooks no emiten evento cuando VS Code abre el dialogo de
                // permiso: eso solo se ve en el transcript (herramienta pedida
                // y sin `tool.execution_start` pasados unos segundos). Solo ese
                // caso puede pisar el estado de un hook.
                if !snapshot_is_approval {
                    if title.is_some() && state.title.as_deref() != title {
                        state.title = title.map(ToString::to_string);
                        return Some(state.view());
                    }
                    return None;
                }
                if let Some(tool) = snapshot
                    .pending_action
                    .as_ref()
                    .map(|action| action.tool.as_str())
                    .filter(|tool| !tool.is_empty())
                {
                    if let Some(current) = state.tool.as_deref() {
                        if current != tool {
                            return None;
                        }
                    }
                }
            } else {
                if state.source == SessionSource::Transcript
                    && state.source_key == snapshot.last_event_key
                    && state.title.as_deref() == title
                {
                    return None;
                }
                if let Some(stamp) = snapshot.last_activity_at {
                    if stamp < state.last_activity_at {
                        return None;
                    }
                }
            }
        }

        if !project.is_empty() {
            state.project = project.to_string();
        }
        if title.is_some() {
            state.title = title.map(ToString::to_string);
        }
        state.status = snapshot.status;
        state.tool = snapshot.tool.clone();
        state.pending_action = snapshot.pending_action.clone();
        if let Some(stamp) = snapshot.last_activity_at {
            state.last_activity_at = stamp;
        }
        if let Some(stamp) = snapshot.started_at {
            if is_new || stamp < state.started_at {
                state.started_at = stamp;
            }
        }
        state.source = SessionSource::Transcript;
        state.source_key = snapshot.last_event_key.clone();
        Some(state.view())
    }

    pub fn set_window(&mut self, session_id: &str, window_id: Option<String>) -> Option<SessionView> {
        let state = self.sessions.get_mut(session_id)?;
        if state.window_id == window_id {
            return None;
        }
        state.window_id = window_id;
        Some(state.view())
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
            tool_call_id: None,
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
        question_event.tool_call_id = Some("call-42".to_string());
        question_event.title = Some("Alcance".to_string());
        question_event.questions = vec![PendingQuestion {
            id: String::new(),
            header: "Alcance".to_string(),
            question: "Con que arrancamos?".to_string(),
            options: vec!["Viajes".to_string()],
            multi_select: false,
            allow_freeform_input: true,
        }];

        let waiting = tracker.apply_hook_event(&question_event);
        assert_eq!(waiting.status, SessionStatus::NeedsInput);
        let pending = waiting.pending_action.expect("pending action");
        assert_eq!(pending.kind, PendingKind::Question);
        assert_eq!(pending.questions.len(), 1);
        assert_eq!(pending.request_id.as_deref(), Some("call-42"));
        assert_eq!(pending.questions[0].id, "call-42:0");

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

    #[test]
    fn transcript_snapshot_creates_session_and_keeps_window() {
        let mut tracker = SessionTracker::new();
        let snapshot = transcripts::TranscriptSnapshot {
            status: SessionStatus::Working,
            tool: Some("read_file".to_string()),
            pending_action: None,
            awaiting_tool: false,
            started_at: Some(Utc::now()),
            last_activity_at: Some(Utc::now()),
            last_event_key: "e1".to_string(),
        };

        let view = tracker
            .apply_transcript_snapshot("sess-1", "demo", Some("Titulo"), &snapshot, Utc::now())
            .expect("new session");
        assert_eq!(view.project, "demo");
        assert_eq!(view.title.as_deref(), Some("Titulo"));
        assert_eq!(view.status, SessionStatus::Working);
        assert_eq!(view.tool.as_deref(), Some("read_file"));

        let same =
            tracker.apply_transcript_snapshot("sess-1", "demo", Some("Titulo"), &snapshot, Utc::now());
        assert!(same.is_none(), "mismo event key no debe emitir cambio");

        let assigned = tracker
            .set_window("sess-1", Some("win-1".to_string()))
            .expect("window changed");
        assert_eq!(assigned.window_id.as_deref(), Some("win-1"));
    }

    #[test]
    fn transcript_approval_overrides_hook_working() {
        let mut tracker = SessionTracker::new();
        let mut pre = event(HookEventKind::PreToolUse);
        pre.tool_name = Some("run_in_terminal".to_string());
        let working = tracker.apply_hook_event(&pre);
        assert_eq!(working.status, SessionStatus::Working);
        assert!(working.pending_action.is_none());

        let approval = transcripts::TranscriptSnapshot {
            status: SessionStatus::NeedsInput,
            tool: Some("run_in_terminal".to_string()),
            pending_action: Some(PendingAction {
                kind: PendingKind::Approval,
                tool: "run_in_terminal".to_string(),
                title: "Permiso".to_string(),
                questions: Vec::new(),
                request_id: Some("call-1".to_string()),
                answerable: true,
            }),
            awaiting_tool: true,
            started_at: None,
            last_activity_at: Some(Utc::now() - chrono::Duration::seconds(20)),
            last_event_key: "m1".to_string(),
        };
        let waiting = tracker
            .apply_transcript_snapshot("s1", "demo", None, &approval, Utc::now())
            .expect("approval debe mostrarse aunque el hook haya dejado Working");
        assert_eq!(waiting.status, SessionStatus::NeedsInput);
        assert_eq!(
            waiting.pending_action.map(|action| action.kind),
            Some(PendingKind::Approval)
        );
    }

    #[test]
    fn hook_event_prevents_older_transcript_overwrite() {
        let mut tracker = SessionTracker::new();
        let hook_view = tracker.apply_hook_event(&event(HookEventKind::UserPromptSubmitted));
        assert_eq!(hook_view.status, SessionStatus::Working);

        let snapshot = transcripts::TranscriptSnapshot {
            status: SessionStatus::Done,
            tool: None,
            pending_action: None,
            awaiting_tool: false,
            started_at: None,
            last_activity_at: None,
            last_event_key: "old".to_string(),
        };
        let applied = tracker.apply_transcript_snapshot("s1", "demo", None, &snapshot, Utc::now());
        assert!(applied.is_none());
        assert_eq!(
            tracker.get("s1").map(|view| view.status),
            Some(SessionStatus::Working)
        );
    }
}
