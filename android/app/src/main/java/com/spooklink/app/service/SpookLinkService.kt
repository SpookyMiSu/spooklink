package com.spooklink.app.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.spooklink.app.MainActivity
import com.spooklink.app.R
import com.spooklink.app.data.AlertEvent
import com.spooklink.app.data.ConnectionStatus
import com.spooklink.app.data.PairedDevice
import com.spooklink.app.data.PairingStore
import com.spooklink.app.data.SessionPrefs
import com.spooklink.app.data.SpookLinkRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

class SpookLinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var connectionJob: Job? = null
    private var alertsJob: Job? = null
    private var statusJob: Job? = null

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

        startForeground(FOREGROUND_ID, buildForegroundNotification("Conectando con el equipo..."))

        if (connectionJob?.isActive != true) {
            connectionJob = scope.launch {
                SpookLinkRepository.runConnection(paired)
            }
        }
        if (statusJob?.isActive != true) {
            statusJob = scope.launch {
                SpookLinkRepository.connection.collectLatest { status ->
                    val text = when (status) {
                        ConnectionStatus.Connected -> "Conectado: ${paired.host}:${paired.port}"
                        ConnectionStatus.Connecting -> "Conectando con ${paired.host}:${paired.port}..."
                        ConnectionStatus.Disconnected -> "Desconectado; reintentando..."
                    }
                    val manager = getSystemService(NotificationManager::class.java)
                    manager.notify(FOREGROUND_ID, buildForegroundNotification(text))
                }
            }
        }

        return START_STICKY
    }

    override fun onDestroy() {
        SpookLinkRepository.removeAlertHandler(alertHandler)
        connectionJob?.cancel()
        statusJob?.cancel()
        alertsJob?.cancel()
        scope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createChannels() {
        val manager = getSystemService(NotificationManager::class.java)
        val connectionChannel = NotificationChannel(
            CHANNEL_CONNECTION,
            "Conexion con el equipo",
            NotificationManager.IMPORTANCE_LOW,
        )
        connectionChannel.description = "Estado de la conexion con SpookLink en el PC"
        manager.createNotificationChannel(connectionChannel)

        val alertChannel = NotificationChannel(
            CHANNEL_ALERTS,
            "Avisos de sesiones de Copilot",
            NotificationManager.IMPORTANCE_HIGH,
        )
        alertChannel.description = "Preguntas pendientes, fin de turno y errores de Copilot"
        manager.createNotificationChannel(alertChannel)
    }

    private fun buildForegroundNotification(text: String): Notification {
        val intent = Intent(this, MainActivity::class.java)
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL_CONNECTION)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("SpookLink")
            .setContentText(text)
            .setContentIntent(pendingIntent)
            .setOngoing(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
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
        val notification = NotificationCompat.Builder(this, CHANNEL_ALERTS)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(alert.title)
            .setContentText(alert.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(alert.body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()
        manager.notify(alert.kind.hashCode() and 0xFFFF, notification)
    }

    companion object {
        private const val CHANNEL_CONNECTION = "spooklink_connection"
        private const val CHANNEL_ALERTS = "spooklink_alerts"
        private const val FOREGROUND_ID = 1701
        private const val ALERT_REQUEST_CODE = 1702

        fun start(context: Context) {
            val intent = Intent(context, SpookLinkService::class.java)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, SpookLinkService::class.java))
        }
    }
}
