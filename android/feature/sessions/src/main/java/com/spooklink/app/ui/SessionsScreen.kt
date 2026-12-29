package com.spooklink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.spooklink.app.data.ConnectionStatus
import com.spooklink.app.data.PairedDevice
import com.spooklink.app.data.PendingAction
import com.spooklink.app.data.SessionPrefs
import com.spooklink.app.data.SessionStatus
import com.spooklink.app.data.SessionView
import com.spooklink.app.data.SpookLinkRepository
import com.spooklink.app.data.buildQuestionAnswers
import kotlinx.coroutines.delay
import java.time.Instant

@Composable
fun SessionsScreen(
    paired: PairedDevice,
    onOpenSettings: () -> Unit,
) {
    val connection by SpookLinkRepository.connection.collectAsStateWithLifecycle()
    val equipment by SpookLinkRepository.equipment.collectAsStateWithLifecycle()
    val sessions by SpookLinkRepository.sessions.collectAsStateWithLifecycle()
    val pinned by SessionPrefs.pinned.collectAsStateWithLifecycle()
    val notifyOnlyPinned by SessionPrefs.notifyOnlyPinned.collectAsStateWithLifecycle()
    val focusResult by SpookLinkRepository.focusResult.collectAsStateWithLifecycle()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = equipment?.name?.ifBlank { null } ?: "Equipo conectado",
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.SemiBold,
        )
        ConnectionRow(connection, "${paired.host}:${paired.port}")

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "Notificar solo sesiones seguidas",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Switch(
                checked = notifyOnlyPinned,
                onCheckedChange = { SessionPrefs.setNotifyOnlyPinned(it) },
            )
        }

        focusResult?.let { message ->
            Text(
                text = message,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.primary,
            )
        }

        if (sessions.isEmpty()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "No hay sesiones de Copilot activas todavia.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        } else {
            val sections = remember(sessions, pinned) { buildSections(sessions, pinned) }
            val connected = connection == ConnectionStatus.Connected
            LazyColumn(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                sections.forEach { section ->
                    item(key = "section-${section.title}") {
                        SectionHeader(section.title, section.sessions.size)
                    }
                    items(section.sessions, key = { it.sessionId }) { session ->
                        SessionCard(
                            session = session,
                            pinned = pinned.contains(session.sessionId),
                            focusEnabled = connected,
                            onTogglePin = { SessionPrefs.togglePin(session.sessionId) },
                            onFocus = { SpookLinkRepository.focusSession(session.sessionId) },
                        )
                    }
                }
            }
        }

        Button(
            onClick = onOpenSettings,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text("Ajustes")
        }
    }
}

data class SessionSection(val title: String, val sessions: List<SessionView>)

private fun buildSections(sessions: List<SessionView>, pinned: Set<String>): List<SessionSection> {
    val sections = mutableListOf<SessionSection>()
    val pinnedSessions = sessions
        .filter { pinned.contains(it.sessionId) }
        .sortedByDescending { it.lastActivityAt }
    if (pinnedSessions.isNotEmpty()) {
        sections.add(SessionSection("Seguidas", pinnedSessions))
    }
    val others = sessions
        .filterNot { pinned.contains(it.sessionId) }
        .groupBy { it.project.ifBlank { "Sin proyecto" } }
        .toSortedMap()
    others.forEach { (project, list) ->
        sections.add(SessionSection(project, list.sortedByDescending { it.lastActivityAt }))
    }
    return sections
}

@Composable
private fun SectionHeader(title: String, count: Int) {
    Text(
        text = "$title · $count",
        style = MaterialTheme.typography.labelLarge,
        fontWeight = FontWeight.SemiBold,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
private fun ConnectionRow(status: ConnectionStatus, target: String) {
    val (color, label) = when (status) {
        ConnectionStatus.Connected -> Color(0xFF16A34A) to "Conectado"
        ConnectionStatus.Connecting -> Color(0xFFD97706) to "Conectando"
        ConnectionStatus.Disconnected -> Color(0xFFDC2626) to "Desconectado"
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(
            modifier = Modifier
                .size(10.dp)
                .background(color, CircleShape),
        )
        Spacer(modifier = Modifier.width(8.dp))
        Text(
            text = "$label · $target",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun SessionCard(
    session: SessionView,
    pinned: Boolean,
    focusEnabled: Boolean,
    onTogglePin: () -> Unit,
    onFocus: () -> Unit,
) {
    val status = SessionStatus.fromWire(session.status)
    val elapsed by produceState(initialValue = formatElapsed(session.startedAt), session.startedAt) {
        while (true) {
            value = formatElapsed(session.startedAt)
            delay(1000)
        }
    }

    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surface,
            contentColor = MaterialTheme.colorScheme.onSurface,
        ),
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = session.title?.takeIf { it.isNotBlank() } ?: session.project.ifEmpty { "Sesion" },
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (!session.title.isNullOrBlank() && session.project.isNotBlank() &&
                        session.title != session.project
                    ) {
                        Text(
                            text = session.project,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (pinned) {
                        Text(
                            text = "Siguiendo",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
                StatusBadge(status)
            }

            val tool = session.tool
            if (!tool.isNullOrBlank()) {
                Text(
                    text = "Herramienta: $tool",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (elapsed.isNotBlank()) {
                Text(
                    text = "Tiempo: $elapsed",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            val pending = session.pendingAction
            if (pending != null) {
                PendingActionBlock(
                    sessionId = session.sessionId,
                    pending = pending,
                    connected = focusEnabled,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = onFocus,
                    enabled = focusEnabled,
                    modifier = Modifier.weight(1f),
                ) {
                    Text("Enfocar en VS Code")
                }
                TextButton(onClick = onTogglePin) {
                    Text(if (pinned) "Dejar de seguir" else "Seguir")
                }
            }
        }
    }
}

@Composable
private fun StatusBadge(status: SessionStatus) {
    val color = when (status) {
        SessionStatus.Working -> Color(0xFF2563EB)
        SessionStatus.NeedsInput -> Color(0xFFD97706)
        SessionStatus.Done -> Color(0xFF16A34A)
        SessionStatus.Error -> Color(0xFFDC2626)
        SessionStatus.Unknown -> Color(0xFF64748B)
    }
    Text(
        text = status.label,
        style = MaterialTheme.typography.labelMedium,
        color = Color.White,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier
            .background(color, RoundedCornerShape(50))
            .padding(horizontal = 10.dp, vertical = 4.dp),
    )
}

@Composable
private fun PendingActionBlock(
    sessionId: String,
    pending: PendingAction,
    connected: Boolean,
) {
    val selections = remember(pending.requestId, pending.questions) {
        mutableStateMapOf<String, Set<String>>()
    }
    val freeTexts = remember(pending.requestId, pending.questions) {
        mutableStateMapOf<String, String>()
    }
    var submitted by remember(pending.requestId, pending.kind) { mutableStateOf(false) }
    val isQuestion = pending.kind == "question" && pending.questions.isNotEmpty()

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(Color(0xFFFFF7E6), RoundedCornerShape(12.dp))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = pending.title.ifBlank { "Accion pendiente" },
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold,
            color = Color(0xFF92400E),
        )

        if (isQuestion) {
            pending.questions.forEach { question ->
                val key = question.id.ifBlank { question.header }
                val selected = selections[key].orEmpty()

                if (question.header.isNotBlank()) {
                    Text(
                        text = question.header,
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = Color(0xFF78350F),
                    )
                }
                if (question.question.isNotBlank()) {
                    Text(
                        text = question.question,
                        style = MaterialTheme.typography.bodyMedium,
                        color = Color(0xFF78350F),
                    )
                }
                question.options.forEach { option ->
                    val isSelected = selected.contains(option)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                selections[key] = if (question.multiSelect) {
                                    if (isSelected) selected - option else selected + option
                                } else {
                                    setOf(option)
                                }
                            },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (question.multiSelect) {
                            Checkbox(checked = isSelected, onCheckedChange = null)
                        } else {
                            RadioButton(selected = isSelected, onClick = null)
                        }
                        Text(
                            text = option,
                            style = MaterialTheme.typography.bodySmall,
                            color = Color(0xFF78350F),
                            modifier = Modifier.padding(start = 4.dp),
                        )
                    }
                }
                if (question.allowFreeformInput) {
                    OutlinedTextField(
                        value = freeTexts[key].orEmpty(),
                        onValueChange = { freeTexts[key] = it },
                        modifier = Modifier.fillMaxWidth(),
                        singleLine = true,
                        placeholder = { Text("Respuesta libre") },
                    )
                }
            }

            if (pending.answerable) {
                Button(
                    onClick = {
                        val answers = buildQuestionAnswers(pending.questions, selections, freeTexts)
                        val requestId = pending.requestId
                        if (answers.isEmpty() || requestId.isNullOrBlank()) {
                            return@Button
                        }
                        SpookLinkRepository.answerQuestion(sessionId, requestId, answers)
                        submitted = true
                    },
                    enabled = connected && !submitted && !pending.requestId.isNullOrBlank(),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(if (submitted) "Respuesta enviada" else "Enviar respuesta")
                }
            } else {
                Text(
                    text = "Pregunta del chat CLI: responde en VS Code.",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(0xFF92400E),
                )
            }
        } else {
            if (pending.tool.isNotBlank()) {
                Text(
                    text = "Herramienta: ${pending.tool}",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(0xFF92400E),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = {
                        SpookLinkRepository.approvalDecision(sessionId, true)
                        submitted = true
                    },
                    enabled = connected && !submitted,
                    modifier = Modifier.weight(1f),
                ) {
                    Text("Permitir")
                }
                OutlinedButton(
                    onClick = {
                        SpookLinkRepository.approvalDecision(sessionId, false)
                        submitted = true
                    },
                    enabled = connected && !submitted,
                    modifier = Modifier.weight(1f),
                ) {
                    Text("Denegar")
                }
            }
            if (submitted) {
                Text(
                    text = "Decision enviada",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(0xFF92400E),
                )
            }
        }
    }
}

private fun formatElapsed(iso: String): String {
    if (iso.isBlank()) {
        return ""
    }
    val start = runCatching { Instant.parse(iso).toEpochMilli() }.getOrNull() ?: return ""
    val seconds = ((System.currentTimeMillis() - start) / 1000).coerceAtLeast(0)
    val hours = seconds / 3600
    val minutes = (seconds % 3600) / 60
    val rest = seconds % 60
    return if (hours > 0) {
        "%dh %02dm %02ds".format(hours, minutes, rest)
    } else {
        "%dm %02ds".format(minutes, rest)
    }
}
