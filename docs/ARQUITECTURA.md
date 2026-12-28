# Arquitectura de SpookLink

Estado: aprobada el 2026-12-28.

## Decisión principal

SpookLink se compone de:

1. **Daemon local `spooklinkd` (Rust)** por equipo. Es el único motor.
2. **Extensión de VS Code (TypeScript fina)** para UI, comandos y ciclo de vida.
3. **App Android (Kotlin/Compose + core Rust/UniFFI)**.
4. **Bridge de hooks (`spooklink-hook`)** en Rust.

Una extensión 100% Rust no es viable con la API estable de VS Code: el
extension host requiere un punto de entrada JavaScript/TypeScript y las APIs de
VS Code solo existen ahí. Por eso la lógica vive en el daemon y la extensión
solo lo consume.

## Por qué un daemon por equipo

El requisito es tener varias ventanas de VS Code abiertas, cada una con su
proyecto y agentes activos, y verlas todas desde la app. Si cada ventana abriera
su propio servidor:

- habría varios puertos, QRs y conexiones;
- la app tendría que emparejarse tres veces;
- el estado de sesiones estaría fragmentado.

Con un daemon por equipo:

- cada ventana registra `instanceId`, workspace y foco;
- el daemon agrega las sesiones y las expone en una sola conexión;
- el QR es uno por equipo y sobrevive a abrir/cerrar ventanas.

## Capas Rust

```text
crates/
├── spooklink-protocol/   DTOs, versión y mensajes (serde)
├── spooklink-core/       estados y reglas puras + tests
├── spooklink-daemon/     HTTP/WSS, TLS, pairing, ADB, transcripts, sesiones
├── spooklink-hook/       bridge de hooks por stdin
└── spooklink-ffi/        DTOs y errores UniFFI para Android
```

- `protocol` no depende de red ni de disco.
- `core` no abre sockets ni archivos.
- `daemon` es el único que toca red, disco y procesos.
- `ffi` no contiene lógica.

## Protocolo y transporte

- WebSocket sobre TLS con pinning de la huella del certificado.
- Mensaje inicial de autenticación con token de dispositivo.
- El cliente recibe `snapshot` y luego eventos incrementales.
- El transporte es intercambiable: LAN, `adb reverse`, Radmin VPN, Tailscale,
  WireGuard u otro túnel. El daemon solo necesita escuchar en una interfaz y un
  puerto alcanzables.
- La app móvil no depende de la red concreta. Ver `docs/PROTOCOLO.md`.

## Seguridad

- Loopback por defecto (`127.0.0.1`).
- LAN opt-in con aviso de riesgo.
- Certificado TLS autofirmado generado en tiempo de ejecución; la huella va en
  el QR.
- Código de emparejamiento de un solo uso y caducidad corta.
- Token aleatorio revocable por dispositivo; hash almacenado en el PC.
- Los tokens y certificados nunca se versionan ni se imprimen en logs.

## Extensión VS Code

- Arranca el daemon si no está corriendo.
- Registra la ventana y los workspaces.
- Comandos: mostrar QR, ver sesiones, gestionar dispositivos, abrir 9040,
  reiniciar motor.
- Webview para QR/estado y status bar.
- Cuando el daemon pide enfocar una ventana, la extensión correspondiente la
  trae al frente.
- No duplica lógica de sesiones, red ni ADB.

## App Android

- Kotlin + Compose multi-módulo.
- Core Rust compartido por UniFFI.
- Escáner QR offline (ZXing/CameraX), sin servicios de Google.
- WebSocket nativo con pinning TLS y reconexión.
- Keystore para tokens.
- Foreground service y notificaciones de alta prioridad.
- Sin referencias ni copias de otros proyectos.

## Open source

- Licencia MIT.
- GitHub solo para código, incidencias y releases.
- En tiempo de ejecución ni la extensión ni la app llaman a GitHub.
