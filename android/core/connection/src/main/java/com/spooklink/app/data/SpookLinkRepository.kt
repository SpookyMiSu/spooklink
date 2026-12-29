package com.spooklink.app.data

import com.spooklink.app.network.pinnedClient
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.resume

enum class ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
}

object SpookLinkRepository {
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }

    private val _connection = MutableStateFlow(ConnectionStatus.Disconnected)
    val connection: StateFlow<ConnectionStatus> = _connection

    private val _equipment = MutableStateFlow<EquipmentInfo?>(null)
    val equipment: StateFlow<EquipmentInfo?> = _equipment

    private val _sessions = MutableStateFlow<List<SessionView>>(emptyList())
    val sessions: StateFlow<List<SessionView>> = _sessions

    private val _focusResult = MutableStateFlow<String?>(null)
    val focusResult: StateFlow<String?> = _focusResult

    private val _revoked = MutableStateFlow(false)
    val revoked: StateFlow<Boolean> = _revoked

    private val activeSocket = AtomicReference<WebSocket?>(null)

    private val alertHandlers = mutableListOf<(AlertEvent) -> Unit>()

    fun addAlertHandler(handler: (AlertEvent) -> Unit) {
        alertHandlers += handler
    }

    fun removeAlertHandler(handler: (AlertEvent) -> Unit) {
        alertHandlers -= handler
    }

    fun reset() {
        activeSocket.set(null)
        _connection.value = ConnectionStatus.Disconnected
        _equipment.value = null
        _sessions.value = emptyList()
        _focusResult.value = null
        _revoked.value = false
    }

    fun focusSession(sessionId: String) {
        val socket = activeSocket.get()
        if (socket == null) {
            _focusResult.value = "Sin conexion con el equipo"
            return
        }
        val payload = json.encodeToString(ClientFocus(sessionId = sessionId))
        socket.send(payload)
    }

    fun answerQuestion(sessionId: String, requestId: String, answers: JsonObject) {
        val socket = activeSocket.get()
        if (socket == null) {
            _focusResult.value = "Sin conexion con el equipo"
            return
        }
        val payload = json.encodeToString(
            QuestionAnswerMessage(sessionId = sessionId, requestId = requestId, answers = answers),
        )
        socket.send(payload)
    }

    fun approvalDecision(sessionId: String, approve: Boolean) {
        val socket = activeSocket.get()
        if (socket == null) {
            _focusResult.value = "Sin conexion con el equipo"
            return
        }
        val payload = json.encodeToString(
            ApprovalDecisionMessage(sessionId = sessionId, approve = approve),
        )
        socket.send(payload)
    }

    fun clearFocusResult() {
        _focusResult.value = null
    }

    suspend fun runConnection(paired: PairedDevice) {
        var backoff = 1_000L
        val candidates = buildList {
            add("127.0.0.1")
            if (paired.host.isNotBlank() && paired.host != "127.0.0.1") add(paired.host)
        }
        while (currentCoroutineContext().isActive && !_revoked.value) {
            _connection.value = ConnectionStatus.Connecting
            var reached = false
            for (host in candidates) {
                val previousStatus = mutableMapOf<String, String>()
                reached = connectOnce(paired, host, previousStatus)
                if (reached) break
            }
            _connection.value = ConnectionStatus.Disconnected
            if (_revoked.value) {
                break
            }
            if (reached) {
                backoff = 1_000L
            }
            delay(backoff)
            backoff = (backoff * 2).coerceAtMost(15_000L)
        }
    }

    private suspend fun connectOnce(
        paired: PairedDevice,
        host: String,
        previousStatus: MutableMap<String, String>,
    ): Boolean = suspendCancellableCoroutine { continuation ->
        val finished = AtomicBoolean(false)
        val firstSnapshot = AtomicBoolean(true)
        var reachedConnected = false
        val client = pinnedClient(paired.fingerprint)
        val request = Request.Builder().url("wss://$host:${paired.port}/v1/ws").build()

        fun finish() {
            if (finished.compareAndSet(false, true) && continuation.isActive) {
                continuation.resume(reachedConnected)
            }
        }

        val listener = object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                activeSocket.set(webSocket)
                val auth = json.encodeToString(
                    ClientAuth(token = paired.token, deviceId = paired.deviceId),
                )
                webSocket.send(auth)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val initial = firstSnapshot.getAndSet(false)
                val connectedNow = handleMessage(text, initial, previousStatus)
                if (connectedNow) {
                    reachedConnected = true
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                activeSocket.compareAndSet(webSocket, null)
                finish()
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                activeSocket.compareAndSet(webSocket, null)
                finish()
            }
        }

        val socket = client.newWebSocket(request, listener)
        continuation.invokeOnCancellation {
            socket.cancel()
        }
    }

    private fun handleMessage(
        text: String,
        firstSnapshot: Boolean,
        previousStatus: MutableMap<String, String>,
    ): Boolean {
        val incoming = parseMessage(text)
        when (incoming) {
            is DaemonIncoming.Snapshot -> {
                _equipment.value = incoming.value.equipment
                _sessions.value = incoming.value.sessions
                _connection.value = ConnectionStatus.Connected
                incoming.value.sessions.forEach { session ->
                    val old = previousStatus[session.sessionId]
                    if (!firstSnapshot && old != session.status) {
                        notifyIfNeeded(session)
                    }
                    previousStatus[session.sessionId] = session.status
                }
                return true
            }
            is DaemonIncoming.SessionUpdated -> {
                val session = incoming.value
                val current = _sessions.value.toMutableList()
                val index = current.indexOfFirst { it.sessionId == session.sessionId }
                if (index >= 0) {
                    current[index] = session
                } else {
                    current.add(0, session)
                }
                _sessions.value = current
                val old = previousStatus[session.sessionId]
                if (old != null && old != session.status) {
                    notifyIfNeeded(session)
                }
                previousStatus[session.sessionId] = session.status
                return false
            }
            is DaemonIncoming.SessionRemoved -> {
                _sessions.value = _sessions.value.filterNot { it.sessionId == incoming.sessionId }
                previousStatus.remove(incoming.sessionId)
                return false
            }
            is DaemonIncoming.FocusResult -> {
                _focusResult.value = if (incoming.value.ok) {
                    "Enfocando la ventana en VS Code"
                } else {
                    incoming.value.message ?: "No se pudo enfocar la ventana"
                }
                return false
            }
            is DaemonIncoming.ActionResult -> {
                val value = incoming.value
                _focusResult.value = when {
                    !value.ok -> value.message ?: "No se pudo completar la accion"
                    value.kind == "answer" -> "Respuesta enviada"
                    value.kind == "approval" -> "Decision enviada"
                    else -> value.message ?: "Accion completada"
                }
                return false
            }
            is DaemonIncoming.AuthError -> {
                _connection.value = ConnectionStatus.Disconnected
                if (incoming.code == "revoked") {
                    _revoked.value = true
                }
                return false
            }
            DaemonIncoming.Pong, DaemonIncoming.Unknown -> return false
        }
    }

    private fun notifyIfNeeded(session: SessionView) {
        val project = session.title?.takeIf { it.isNotBlank() }
            ?: session.project.ifEmpty { "Sesion" }
        val alert = when (session.status) {
            "needs_input" -> {
                val pending = session.pendingAction
                val body = pending?.questions?.firstOrNull()?.question?.takeIf { it.isNotBlank() }
                    ?: pending?.title?.takeIf { it.isNotBlank() }
                    ?: "Copilot espera tu respuesta."
                AlertEvent(
                    kind = "needs_input",
                    sessionId = session.sessionId,
                    title = "$project espera tu respuesta",
                    body = body,
                )
            }
            "done" -> AlertEvent(
                kind = "done",
                sessionId = session.sessionId,
                title = "$project termino",
                body = "El turno de Copilot termino.",
            )
            "error" -> AlertEvent(
                kind = "error",
                sessionId = session.sessionId,
                title = "Error en $project",
                body = "Copilot reporto un error no recuperable.",
            )
            else -> return
        }
        alertHandlers.toList().forEach { handler -> handler(alert) }
    }

    private fun parseMessage(text: String): DaemonIncoming {
        val root = runCatching { json.parseToJsonElement(text) as? JsonObject }.getOrNull()
            ?: return DaemonIncoming.Unknown
        val type = root["type"]?.jsonPrimitive?.contentOrNull ?: return DaemonIncoming.Unknown
        return runCatching {
            when (type) {
                "snapshot" -> DaemonIncoming.Snapshot(
                    json.decodeFromJsonElement<SnapshotMessage>(root),
                )
                "session_updated" -> DaemonIncoming.SessionUpdated(
                    json.decodeFromJsonElement<SessionUpdatedMessage>(root).session,
                )
                "session_removed" -> DaemonIncoming.SessionRemoved(
                    json.decodeFromJsonElement<SessionRemovedMessage>(root).sessionId,
                )
                "focus_result" -> DaemonIncoming.FocusResult(
                    json.decodeFromJsonElement<FocusResultMessage>(root),
                )
                "action_result" -> DaemonIncoming.ActionResult(
                    json.decodeFromJsonElement<ActionResultMessage>(root),
                )
                "error" -> {
                    val error = json.decodeFromJsonElement<ErrorMessage>(root)
                    DaemonIncoming.AuthError(error.code, error.message)
                }
                "pong" -> DaemonIncoming.Pong
                else -> DaemonIncoming.Unknown
            }
        }.getOrDefault(DaemonIncoming.Unknown)
    }
}
