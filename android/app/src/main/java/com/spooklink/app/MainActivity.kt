package com.spooklink.app

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.spooklink.app.data.PairingStore
import com.spooklink.app.data.SessionPrefs
import com.spooklink.app.data.SpookLinkRepository
import com.spooklink.app.service.SpookLinkService
import com.spooklink.app.ui.PairingScreen
import com.spooklink.app.ui.SessionsScreen
import com.spooklink.app.ui.SettingsScreen
import com.spooklink.app.ui.SpookLinkTheme

class MainActivity : ComponentActivity() {
    private val pendingUri = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        SessionPrefs.init(applicationContext)
        handleIntent(intent)

        setContent {
            SpookLinkTheme {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    val context = LocalContext.current
                    val store = remember { PairingStore(context) }
                    var paired by remember { mutableStateOf(store.load()) }
                    var showSettings by remember { mutableStateOf(false) }
                    val uri by pendingUri
                    val revoked by SpookLinkRepository.revoked.collectAsStateWithLifecycle()

                    LaunchedEffect(revoked) {
                        if (revoked) {
                            SpookLinkService.stop(context)
                            store.clear()
                            SpookLinkRepository.reset()
                            showSettings = false
                            paired = null
                        }
                    }

                    LaunchedEffect(Unit) {
                        if (store.load() == null && paired != null) {
                            showSettings = false
                            paired = null
                        }
                    }

                    val notificationPermission = rememberLauncherForActivityResult(
                        ActivityResultContracts.RequestPermission(),
                    ) { }

                    if (paired == null || !uri.isNullOrBlank()) {
                        PairingScreen(
                            pendingUri = uri,
                            onUriConsumed = { },
                            onPaired = { device ->
                                if (Build.VERSION.SDK_INT >= 33) {
                                    notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                                }
                                pendingUri.value = null
                                SpookLinkService.stop(context)
                                SpookLinkRepository.reset()
                                paired = device
                                SpookLinkService.start(context)
                            },
                        )
                    } else {
                        val device = paired
                        if (device != null) {
                            LaunchedEffect(device) {
                                SpookLinkService.start(context)
                            }
                            if (showSettings) {
                                SettingsScreen(
                                    paired = device,
                                    onBack = { showSettings = false },
                                    onDisconnect = {
                                        SpookLinkService.stop(context)
                                        store.clear()
                                        SpookLinkRepository.reset()
                                        showSettings = false
                                        paired = null
                                    },
                                )
                            } else {
                                SessionsScreen(
                                    paired = device,
                                    onOpenSettings = { showSettings = true },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        val data = intent?.data?.toString()
        if (data != null && data.startsWith("spooklink://pair")) {
            pendingUri.value = data
        }
    }
}
