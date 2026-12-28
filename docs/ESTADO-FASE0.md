# Estado de la Fase 0 (2026-12-28)

## Entregado

### Motor y protocolo (Rust)

- `crates/spooklink-protocol`: DTOs, `PairingPayload` (`spooklink://pair?...`),
  normalización de eventos de hooks y preguntas.
- `crates/spooklink-core`: `SessionTracker` con estados `working`,
  `needs_input`, `done`, `error`, `unknown`.
- `crates/spooklink-daemon`: `spooklinkd` con:
  - API local en `127.0.0.1:17890` (`/health`, `/v1/pairing/start`,
    `/v1/pair/claim`, `/v1/hooks/event`, `/v1/sessions`, windows, `/v1/ws`);
  - TLS autofirmado generado en ejecución + huella SHA-256 (puerto LAN 17891
    con `--lan`);
  - identidad estable del equipo y `runtime.json`;
  - emparejamiento con código efímero de un solo uso;
  - WebSocket autenticado con `snapshot`, `session_updated`, `session_removed`.
- `crates/spooklink-hook`: bridge de hooks por stdin con timeout corto.
- `crates/spooklink-ffi`: `parsePairingUri`, `pairingIsExpired`,
  `isValidFingerprint` para Android vía UniFFI.

### Extensión de VS Code

- Comandos: Mostrar QR, Mostrar estado, Abrir 9040 en el movil, Detener motor.
- Registro y latido de ventana/workspace en el daemon.
- Webview con QR SVG y datos del enlace.

### App Android

- Kotlin + Jetpack Compose, paquete `com.spooklink.app`.
- Escáner QR offline con CameraX + ZXing.
- Validación del enlace en Rust vía UniFFI.
- Emparejamiento HTTPS con pinning del certificado y canje del código.
- Token cifrado en Android Keystore (AES-GCM).
- WebSocket TLS con pinning, autenticación, snapshot y reconexión con backoff.
- Foreground service y notificaciones de `needs_input`, `done` y `error`.
- Pantalla de sesiones con estado, proyecto, herramienta, tiempo y pregunta
  pendiente.

## Evidencias verificadas

- `cargo test --workspace` verde.
- `pnpm run typecheck`, `pnpm run build`, `pnpm run package` verdes.
- `scripts/smoke-fase0.mjs`: salud, hook `preToolUse`, `agentStop`, QR,
  emparejamiento TLS, WebSocket `snapshot` y `pong`.
- En el teléfono de pruebas (conexión ADB inalámbrica):
  - APK instalado y abierto;
  - emparejamiento por deep link `spooklink://pair?...` con fallback a
    `127.0.0.1:17891` por `adb reverse`;
  - sesión `needs_input` visible con pregunta y opciones;
  - transición a `done` y a `error` visible;
  - notificación de fin de turno emitida;
  - reconexión tras reiniciar el daemon y tras forzar cierre de la app;
  - foreground service activo;
  - tema oscuro y barra de estado correctos.

## Validación real con Copilot (2026-12-28)

- Extensión instalada en VS Code 1.151.1 (`spooklink.spooklink@0.1.0`).
- El motor arranca automáticamente en loopback al abrir VS Code (`autostart`) y
  registra cada ventana/workspace; con varias ventanas abiertas, el daemon
  expone todas en `/v1/windows`.
- Hooks de SpookLink en `~/.copilot/hooks/spooklink-dev.json` con
  `--event <nombre>` por evento; no reemplazan los hooks existentes.
- Se invocó una sesión real de Copilot con `code chat` y la app Android mostró:
  - `Chat CLI` en estado `done` tras el fin de turno;
  - `reblish_front_v2` en estado `working` con la herramienta
    `run_in_terminal` en curso;
  - notificación de fin de turno emitida («Chat CLI termino»).
- Corregido que el payload real de `preToolUse` trae `toolCalls[]` en lugar de
  `tool_name`, y que el hook `notification` de permiso trae
  `notificationType: permission_prompt`.

## Limitaciones actuales y siguiente paso

- El puerto LAN `17891` no fue alcanzable desde el teléfono en la prueba
  (`curl` por la IP LAN del PC agotó tiempo), probablemente por Windows
  Firewall o aislamiento del punto de acceso. El fallback por `ADB reverse`
  funcionó. Siguiente: regla de firewall guiada o diagnóstico desde la extensión
  y probar en una red sin aislamiento.
- El emparejamiento por cámara no se probó físicamente; sí el mismo flujo por
  deep link y enlace manual.
- Fase 1 pendiente: múltiples ventanas con sesiones reales, transcript watcher,
  fijar/seguir sesiones, notificaciones configurables y enfocar ventana desde
  la app.
- No se reemplazó el sistema de avisos actual de `~/.copilot/hooks`.
- No se verificó la apertura de `9040` en el navegador del teléfono por el
  bloqueo de aplicaciones del sistema.
