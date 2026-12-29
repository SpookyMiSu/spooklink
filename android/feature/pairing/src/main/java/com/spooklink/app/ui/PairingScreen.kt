package com.spooklink.app.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import com.spooklink.app.data.PairedDevice
import com.spooklink.app.data.PairingStore
import com.spooklink.app.network.DaemonClient
import com.spooklink.app.qr.QrScannerView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.spooklink_ffi.SpookLinkException
import uniffi.spooklink_ffi.pairingIsExpired
import uniffi.spooklink_ffi.parsePairingUri

@Composable
fun PairingScreen(
    pendingUri: String?,
    onUriConsumed: () -> Unit,
    onPaired: (PairedDevice) -> Unit,
) {
    val context = LocalContext.current
    val store = remember { PairingStore(context) }
    val scope = rememberCoroutineScope()

    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var manualUri by remember { mutableStateOf("") }
    var cameraGranted by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }

    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        cameraGranted = granted
        if (!granted) {
            error = "Se necesita la camara para escanear el QR. Tambien puedes pegar el enlace manualmente."
        }
    }

    fun launchPair(rawUri: String) {
        if (busy) {
            return
        }
        val uri = rawUri.trim()
        if (uri.isEmpty()) {
            error = "Pega el enlace de emparejamiento o escanea el QR."
            return
        }
        busy = true
        error = null
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) { pairWithUri(store, uri) }
            }.onSuccess { device ->
                busy = false
                onPaired(device)
            }.onFailure { throwable ->
                busy = false
                error = throwable.message ?: "No se pudo emparejar con el equipo."
            }
        }
    }

    LaunchedEffect(pendingUri) {
        if (!pendingUri.isNullOrBlank()) {
            manualUri = pendingUri
            launchPair(pendingUri)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(
            text = "Emparejar con tu PC",
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.SemiBold,
        )
        Text(
            text = "Abre VS Code y ejecuta \"SpookLink: Mostrar QR de emparejamiento\". Escanea el codigo desde aqui.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        if (cameraGranted) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(280.dp)
                    .clip(RoundedCornerShape(16.dp)),
            ) {
                QrScannerView(
                    modifier = Modifier.fillMaxSize(),
                    onQr = { value -> launchPair(value) },
                )
                if (busy) {
                    CircularProgressIndicator(modifier = Modifier.align(Alignment.Center))
                }
            }
        } else {
            OutlinedButton(
                onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Permitir camara para escanear el QR")
            }
        }

        OutlinedTextField(
            value = manualUri,
            onValueChange = { manualUri = it },
            modifier = Modifier.fillMaxWidth(),
            label = { Text("Enlace de emparejamiento") },
            placeholder = { Text("spooklink://pair?...") },
            minLines = 2,
            maxLines = 4,
        )

        Button(
            onClick = { launchPair(manualUri) },
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        ) {
            if (busy) {
                CircularProgressIndicator(
                    modifier = Modifier.height(20.dp),
                    strokeWidth = 2.dp,
                )
                Spacer(modifier = Modifier.height(4.dp))
            } else {
                Text("Emparejar")
            }
        }

        error?.let { message ->
            Text(
                text = message,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }

        if (Build.VERSION.SDK_INT >= 33) {
            Text(
                text = "Se pedira permiso para mostrar notificaciones de las sesiones de Copilot.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private suspend fun pairWithUri(store: PairingStore, rawUri: String): PairedDevice {
    val info = try {
        parsePairingUri(rawUri)
    } catch (error: SpookLinkException) {
        throw IllegalStateException(
            when (error) {
                is SpookLinkException.InvalidPairingUri -> "El enlace de emparejamiento no es valido."
                is SpookLinkException.UnsupportedVersion -> "La version del enlace no es compatible."
                is SpookLinkException.InvalidFingerprint -> "La huella TLS del enlace es invalida."
                is SpookLinkException.PairingExpired -> "El enlace de emparejamiento expiro."
            },
        )
    }
    val nowSeconds = System.currentTimeMillis() / 1000
    if (pairingIsExpired(info.expiresAt, nowSeconds)) {
        throw IllegalStateException("El codigo del QR expiro. Genera otro QR en VS Code.")
    }

    val deviceId = store.deviceId()
    val deviceName = Build.MODEL.ifBlank { "Telefono" }
    val port = info.port.toInt()
    var lastError: Exception? = null
    val attempts = mutableListOf<String>()

    for (host in info.hosts) {
        try {
            val claim = DaemonClient.claim(
                host = host,
                port = port,
                fingerprint = info.fingerprint,
                pcId = info.pcId,
                code = info.code,
                deviceId = deviceId,
                deviceName = deviceName,
            )
            // El repositorio intenta primero 127.0.0.1 (adb reverse). Si el QR
            // emparejo por loopback, se guarda la IP LAN como direccion de
            // respaldo para cuando no haya ADB disponible.
            val fallbackHost = if (host == "127.0.0.1") {
                info.hosts.firstOrNull { it != "127.0.0.1" } ?: host
            } else {
                host
            }
            val device = PairedDevice(
                pcId = info.pcId,
                host = fallbackHost,
                port = port,
                fingerprint = info.fingerprint,
                token = claim.token,
                deviceId = claim.deviceId.ifBlank { deviceId },
                deviceName = deviceName,
            )
            store.save(device)
            return device
        } catch (exception: Exception) {
            lastError = exception
            attempts += "$host: ${exception.message ?: exception.javaClass.simpleName}"
        }
    }

    val hint = "Revisa que el movil y el PC esten en la misma Wi-Fi y que el firewall de Windows permita SpookLink " +
        "(panel lateral -> Permitir en firewall, puerto ${info.port})."
    val detail = attempts.joinToString("; ").takeIf { it.isNotBlank() }
    val message = if (detail != null) {
        "No se pudo conectar con ninguna direccion del QR ($detail). $hint"
    } else {
        "No se pudo conectar con ninguna direccion del QR. $hint"
    }
    throw IllegalStateException(message, lastError)
}
