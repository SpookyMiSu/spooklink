package com.spooklink.app.data

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject

@Serializable
data class EquipmentInfo(
    val id: String = "",
    val name: String = "",
)

@Serializable
data class PendingQuestion(
    val id: String = "",
    val header: String = "",
    val question: String = "",
    val options: List<String> = emptyList(),
    val multiSelect: Boolean = false,
    val allowFreeformInput: Boolean = true,
)

@Serializable
data class PendingAction(
    val kind: String = "",
    val tool: String = "",
    val title: String = "",
    val questions: List<PendingQuestion> = emptyList(),
    val requestId: String? = null,
    val answerable: Boolean = true,
)

@Serializable
data class SessionView(
    val sessionId: String,
    val project: String = "",
    val title: String? = null,
    val windowId: String? = null,
    val status: String = "unknown",
    val tool: String? = null,
    val startedAt: String = "",
    val lastActivityAt: String = "",
    val pendingAction: PendingAction? = null,
)

@Serializable
data class SnapshotMessage(
    val protocol: Int = 1,
    val equipment: EquipmentInfo = EquipmentInfo(),
    val sessions: List<SessionView> = emptyList(),
)

@Serializable
data class SessionUpdatedMessage(
    val session: SessionView,
)

@Serializable
data class SessionRemovedMessage(
    val sessionId: String = "",
)

@Serializable
data class ErrorMessage(
    val code: String = "",
    val message: String = "",
)

@Serializable
data class ClientAuth(
    val type: String = "auth",
    val token: String,
    val deviceId: String,
)

@Serializable
data class ClientFocus(
    val type: String = "session_focus",
    val sessionId: String,
)

@Serializable
data class FocusResultMessage(
    val sessionId: String = "",
    val ok: Boolean = false,
    val windowId: String? = null,
    val message: String? = null,
)

@Serializable
data class QuestionAnswerMessage(
    val type: String = "question_answer",
    val sessionId: String,
    val requestId: String,
    val answers: JsonObject,
)

@Serializable
data class ApprovalDecisionMessage(
    val type: String = "approval_decision",
    val sessionId: String,
    val approve: Boolean,
)

@Serializable
data class ActionResultMessage(
    val kind: String = "",
    val sessionId: String = "",
    val ok: Boolean = false,
    val message: String? = null,
)

sealed interface DaemonIncoming {
    data class Snapshot(val value: SnapshotMessage) : DaemonIncoming
    data class SessionUpdated(val value: SessionView) : DaemonIncoming
    data class SessionRemoved(val sessionId: String) : DaemonIncoming
    data class FocusResult(val value: FocusResultMessage) : DaemonIncoming
    data class ActionResult(val value: ActionResultMessage) : DaemonIncoming
    data class AuthError(val code: String, val message: String) : DaemonIncoming
    data object Pong : DaemonIncoming
    data object Unknown : DaemonIncoming
}

enum class SessionStatus(val wire: String, val label: String) {
    Working("working", "Trabajando"),
    NeedsInput("needs_input", "Espera respuesta"),
    Done("done", "Terminado"),
    Error("error", "Error"),
    Unknown("unknown", "Sin datos");

    companion object {
        fun fromWire(value: String): SessionStatus =
            entries.firstOrNull { it.wire == value } ?: Unknown
    }
}

interface DaemonListener {
    fun onConnected(equipment: EquipmentInfo)
    fun onSessions(sessions: List<SessionView>)
    fun onSessionUpdated(session: SessionView)
    fun onSessionRemoved(sessionId: String)
    fun onAlert(alert: AlertEvent)
    fun onDisconnected(reason: String?)
}

data class AlertEvent(
    val kind: String,
    val sessionId: String,
    val title: String,
    val body: String,
)
