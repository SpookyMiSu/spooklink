package com.spooklink.app.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.spooklink.app.MainActivity
import com.spooklink.app.R
import com.spooklink.app.data.AlertEvent
import com.spooklink.app.data.ConnectionStatus
import com.spooklink.app.data.PairingStore
import com.spooklink.app.data.SessionPrefs
import com.spooklink.app.data.SessionView
import com.spooklink.app.data.SpookLinkRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

class SpookLinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var connectionJob: Job? = null
    private var statusJob: Job? = null
    private var revokeJob: Job? = null

    private val alertHandler: (AlertEvent) -> Unit = { alert ->
        if (SessionPrefs.shouldNotify(alert.sessionId)) {
            postAlert(alert)
        }
    }

    override fun onCreate() {
        super.onCreate()
        SessionPrefs.init(this)
        createChannels()
        SpookLinkRepository.addAlertHandler(alertHandler)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val paired = PairingStore(this).load()
        if (paired == null) {
            stopSelf()
            return START_NOT_STICKY
        }

        startForeground(FOREGROUND_ID, buildForegroundNotification("Conectando...", false))

        if (intent?.action == ACTION_RECONNECT) {
            connectionJob?.cancel()
        }
        if (connectionJob?.isActive != true) {
            connectionJob = scope.launch {
                SpookLinkRepository.runConnection(paired)
            }
        }
        if (statusJob?.isActive != true) {
            statusJob = scope.launch {
                combine(SpookLinkRepository.connection, SpookLinkRepository.sessions) { status, sessions ->
                    status to sessions
                }.collectLatest { (status, sessions) ->
                    val manager = getSystemService(NotificationManager::class.java)
                    manager.notify(
                        FOREGROUND_ID,
                        buildForegroundNotification(
                            foregroundText(status, paired.host, paired.port, sessions),
                            status == ConnectionStatus.Connected,
                        ),
                    )
                }
            }
        }
        if (revokeJob?.isActive != true) {
            revokeJob = scope.launch {
                SpookLinkRepository.revoked.collectLatest { revoked ->
                    if (revoked) {
                        PairingStore(this@SpookLinkService).clear()
                        stopSelf()
                    }
                }
            }
        }

        return START_STICKY
    }

    override fun onDestroy() {
        SpookLinkRepository.removeAlertHandler(alertHandler)
        connectionJob?.cancel()
        statusJob?.cancel()
        revokeJob?.cancel()
        scope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun foregroundText(
        status: ConnectionStatus,
        host: String,
        port: Int,
        sessions: List<SessionView>,
    ): String {
        val base = when (status) {
            ConnectionStatus.Connected -> "Conectado a $host:$port"
            ConnectionStatus.Connecting -> "Conectando con $host:$port..."
            ConnectionStatus.Disconnected -> "Desconectado; reintentando..."
        }
        if (sessions.isEmpty()) {
            return base
        }
        val waiting = sessions.count { it.status == "needs_input" }
        val working = sessions.count { it.status == "working" }
        val parts = mutableListOf<String>()
        if (waiting > 0) parts.add("$waiting espera respuesta")
        if (working > 0) parts.add("$working trabajando")
        if (parts.isEmpty()) parts.add("${sessions.size} sesiones")
        return "$base · ${parts.joinToString(" · ")}"
    }

    private fun createChannels() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            return
        }
        val manager = getSystemService(NotificationManager::class.java)
        manager.deleteNotificationChannel("spooklink_alerts")
        val connectionChannel = NotificationChannel(
            CHANNEL_CONNECTION,
            "Conexion con el equipo",
            NotificationManager.IMPORTANCE_LOW,
        )
        connectionChannel.description = "Estado de la conexion con SpookLink en el PC"
        manager.createNotificationChannel(connectionChannel)

        val attentionChannel = NotificationChannel(
            CHANNEL_ATTENTION,
            "Sesiones que esperan respuesta o fallan",
            NotificationManager.IMPORTANCE_HIGH,
        )
        attentionChannel.description = "Preguntas pendientes, aprobaciones y errores de Copilot"
        attentionChannel.enableVibration(true)
        attentionChannel.vibrationPattern = longArrayOf(0, 250, 150, 250)
        attentionChannel.lockscreenVisibility = Notification.VISIBILITY_PRIVATE
        manager.createNotificationChannel(attentionChannel)

        val updatesChannel = NotificationChannel(
            CHANNEL_UPDATES,
            "Fin de turno de Copilot",
            NotificationManager.IMPORTANCE_HIGH,
        )
        updatesChannel.description = "Avisos cuando un turno de Copilot termina"
        updatesChannel.enableVibration(true)
        updatesChannel.vibrationPattern = longArrayOf(0, 180)
        manager.createNotificationChannel(updatesChannel)
    }

    private fun buildForegroundNotification(text: String, connected: Boolean): Notification {
        val intent = Intent(this, MainActivity::class.java)
        val contentIntent = PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val reconnectIntent = Intent(this, SpookLinkService::class.java).apply {
            action = ACTION_RECONNECT
        }
        val reconnectPending = PendingIntent.getService(
            this,
            RECONNECT_REQUEST_CODE,
            reconnectIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL_CONNECTION)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("SpookLink")
            .setContentText(text)
            .setContentIntent(contentIntent)
            .setOngoing(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setShowWhen(false)
            .addAction(0, if (connected) "Reconectar" else "Reintentar", reconnectPending)
            .build()
    }

    private fun postAlert(alert: AlertEvent) {
        val manager = getSystemService(NotificationManager::class.java)
        val intent = Intent(this, MainActivity::class.java)
        val pendingIntent = PendingIntent.getActivity(
            this,
            ALERT_REQUEST_CODE,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val channel = if (alert.kind == "done") CHANNEL_UPDATES else CHANNEL_ATTENTION
        val notification = NotificationCompat.Builder(this, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(alert.title)
            .setContentText(alert.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(alert.body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setGroup(ALERT_GROUP)
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()
        val id = "${alert.sessionId}:${alert.kind}".hashCode() and 0xFFFF
        manager.notify(id, notification)
    }

    companion object {
        private const val CHANNEL_CONNECTION = "spooklink_connection"
        private const val CHANNEL_ATTENTION = "spooklink_attention"
        private const val CHANNEL_UPDATES = "spooklink_updates"
        private const val ALERT_GROUP = "spooklink_alerts"
        private const val FOREGROUND_ID = 1701
        private const val ALERT_REQUEST_CODE = 1702
        private const val RECONNECT_REQUEST_CODE = 1703
        private const val ACTION_RECONNECT = "com.spooklink.app.action.RECONNECT"

        fun start(context: Context) {
            val intent = Intent(context, SpookLinkService::class.java)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, SpookLinkService::class.java))
        }
    }
}
