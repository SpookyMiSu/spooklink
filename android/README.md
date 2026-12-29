# SpookLink Android

App nativa de SpookLink para Android (Kotlin + Jetpack Compose) con núcleo
compartido en Rust vía UniFFI.

## Qué hace esta etapa

- Escanea el QR de emparejamiento con CameraX + ZXing (funciona sin servicios
  de Google) o acepta el enlace `spooklink://pair?...` pegado o por deep link.
- Valida el enlace con el núcleo Rust (`parsePairingUri`, `pairingIsExpired`).
- Conecta por HTTPS al daemon con pinning de la huella SHA-256 del certificado
  y canjea el código efímero en `POST /v1/pair/claim`.
- Guarda el token del dispositivo cifrado con Android Keystore (AES-GCM).
- Abre un WebSocket TLS con pinning (`wss://host:port/v1/ws`), se autentica y
  mantiene la lista de sesiones actualizada (`snapshot`, `session_updated`,
  `session_removed`, `focus_result`).
- Corre en un foreground service (`connectedDevice`) para mantener la conexión
  y mostrar notificaciones cuando una sesión pasa a `needs_input`, `done` o
  `error`.
- Reconecta con backoff exponencial (1 s a 15 s).
- Agrupa sesiones por proyecto, permite fijar/seguir sesiones y filtrar las
  notificaciones para recibirlas solo de las sesiones seguidas.
- Envía `session_focus` al daemon para enfocar la ventana/chat de VS Code y
  muestra el resultado (`focus_result`).

## Estructura

```text
android/
├── app/                    app única con paquetes data, network, service, qr, ui
└── gradle/                 wrapper y catálogo de versiones
generated/android/          bindings Kotlin de UniFFI (versionados)
```

El código Rust compartido vive en `crates/spooklink-ffi` y expone:

- `parsePairingUri(uri)` → `PairingInfo`
- `pairingIsExpired(expiresAt, nowEpochSeconds)`
- `isValidFingerprint(fingerprint)`

## Compilar e instalar

```powershell
# Generar bindings (una vez o al cambiar el core Rust)
.\scripts\generate-bindings.ps1

# Compilar Rust para Android + APK debug
.\scripts\build-android.ps1

# Instalar y abrir en el teléfono conectado
.\scripts\install-apk.ps1
```

Requisitos ya verificados en el equipo: Rust con targets Android + `cargo-ndk`,
NDK `28.2.13676358`, JDK 21, Android SDK 36 y el `uniffi-bindgen` 0.29.

## Probar sin escanear

Con el daemon activo (`spooklinkd --lan`) y el QR generado desde la extensión,
el enlace se puede inyectar por ADB:

```powershell
adb shell am start -a android.intent.action.VIEW -d "spooklink://pair?..."
```

## Notas

- La app no usa servicios de Google ni llama a GitHub en ejecución.
- El escáner QR y el escaneo de cámara requieren el permiso `CAMERA`.
- Las notificaciones requieren `POST_NOTIFICATIONS` en Android 13+.
- El token nunca se guarda en texto plano ni se imprime en logs.
- Si el firewall de Windows bloquea el puerto LAN `17891`, el daemon mantiene
  `adb reverse tcp:17891` en los dispositivos ADB conectados (USB o ADB Wi-Fi)
  y el QR anuncia `127.0.0.1` primero, de modo que la app empareja y conecta por
  loopback aunque la red Wi-Fi este en perfil Publico. La IP LAN se guarda como
  direccion de respaldo en la app.
- Para emparejar por Wi-Fi sin ADB conectado, crea la regla de firewall desde
  VS Code (`SpookLink: Permitir en el firewall (LAN)` o el boton del panel
  lateral).
- El primer intento de compilación puede fallar si el servidor de lenguaje
  Kotlin de VS Code retiene `R.jar`; detener el daemon de Gradle o cerrar el LSP
  y reintentar lo resuelve.
