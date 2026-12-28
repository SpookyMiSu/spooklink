package com.spooklink.app.ui

import androidx.compose.foundation.background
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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.spooklink.app.data.ConnectionStatus
import com.spooklink.app.data.PairedDevice
import com.spooklink.app.data.PendingQuestion
import com.spooklink.app.data.SessionStatus
import com.spooklink.app.data.SessionView
import com.spooklink.app.data.SpookLinkRepository
import kotlinx.coroutines.delay
import java.time.Instant

@Composable
fun SessionsScreen(
    paired: PairedDevice,
    onDisconnect: () -> Unit,
) {
    val connection by SpookLinkRepository.connection.collectAsStateWithLifecycle()
    val equipment by SpookLinkRepository.equipment.collectAsStateWithLifecycle()
    val sessions by SpookLinkRepository.sessions.collectAsStateWithLifecycle()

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
            LazyColumn(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                items(sessions, key = { it.sessionId }) { session ->
                    SessionCard(session)
                }
            }
        }

        Button(
            onClick = onDisconnect,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text("Desconectar")
        }
    }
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
private fun SessionCard(session: SessionView) {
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
                Text(
                    text = session.project.ifEmpty { "Sesion" },
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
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
                PendingActionBlock(pending.title, pending.questions)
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
private fun PendingActionBlock(title: String, questions: List<PendingQuestion>) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(Color(0xFFFFF7E6), RoundedCornerShape(12.dp))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = title.ifBlank { "Accion pendiente" },
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold,
            color = Color(0xFF92400E),
        )
        questions.forEach { question ->
            if (question.question.isNotBlank()) {
                Text(
                    text = question.question,
                    style = MaterialTheme.typography.bodyMedium,
                    color = Color(0xFF78350F),
                )
            }
            if (question.options.isNotEmpty()) {
                Text(
                    text = question.options.joinToString(" · "),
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
