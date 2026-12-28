# Estado de la Fase 2 (2026-12-28)

## Entregado

### App Android multi-módulo

```text
android/
├── app/                     MainActivity, navegación y SpookLinkService
├── core/designsystem/       tema (claro/oscuro) y colores
├── core/data/               modelos, PairingStore (Keystore), SessionPrefs, bindings UniFFI
├── core/connection/         cliente TLS pinning, WebSocket, repositorio de sesiones
├── feature/pairing/         escáner QR + pantalla de emparejamiento
├── feature/sessions/        lista de sesiones agrupadas, seguir y enfocar
└── feature/settings/        pantalla de Ajustes
```

- Versión de la app `0.2.0` (versionCode 2).
- Los bindings de UniFFI viven en `core:data` y la app ya no los compila por su
  cuenta.

### Servicio foreground y notificaciones de alta prioridad

- Foreground service (`connectedDevice`) con notificación persistente que
  muestra el estado de conexión y el conteo de sesiones (`espera respuesta`,
  `trabajando`) y ofrece la acción «Reconectar/Reintentar».
- Canales separados:
  - `spooklink_connection`: estado de conexión (importancia baja).
  - `spooklink_attention`: preguntas, aprobaciones y errores (importancia alta
    con vibración).
  - `spooklink_updates`: fin de turno (importancia alta con vibración).
- El canal legado `spooklink_alerts` se elimina al crear los canales nuevos.
- Las notificaciones se identifican por sesión + tipo para no pisarse entre
  sesiones y respetan el filtro «solo sesiones seguidas».

### Revocación de dispositivos

- Daemon: `GET /v1/devices` (solo id y nombre, sin hashes) y
  `POST /v1/devices/revoke` (elimina el dispositivo, persiste `devices.json` y
  emite una notificación interna).
- Los WebSocket abiertos de un dispositivo revocado reciben `error` con
  `code: "revoked"` y se cierran.
- Extensión: comando `SpookLink: Gestionar dispositivos` para listar y revocar
  con confirmación.
- App: al recibir `revoked`, borra el emparejamiento local, detiene el
  servicio y vuelve a la pantalla de emparejamiento.

### Pantalla de Ajustes

- Datos del equipo emparejado: nombre, dirección, estado de conexión,
  identificador de dispositivo, prefijo de huella TLS y número de sesiones.
- Interruptor «Solo sesiones seguidas» y conteo de sesiones seguidas.
- Sección «Acerca de» con versión y protocolo.
- Botón «Desemparejar este equipo».

## Verificación

- `cargo test --workspace` verde, incluida una prueba nueva de que el resumen de
  dispositivos no expone el hash del token.
- `pnpm run typecheck`, `pnpm run build` y `pnpm run package` verdes; VSIX
  reinstalado.
- `gradlew :app:assembleDebug testDebugUnitTest` verde con los 7 módulos.
- En el Huawei (transporte USB con `adb reverse tcp:17891 tcp:17891`):
  - emparejamiento por deep link y conexión (`Conectado · 127.0.0.1:17891`);
  - pantalla de sesiones con dos sesiones reales (una `working` y una `done`);
  - pantalla de Ajustes con todos los datos del equipo y el botón de
    desemparejar;
  - canales `spooklink_connection`, `spooklink_attention` y
    `spooklink_updates` creados;
  - revocación desde `POST /v1/devices/revoke` con la app abierta: la app volvió
    sola a la pantalla de emparejamiento y borró la sesión.

## Límites conocidos

- El aviso de «Sesiones que esperan respuesta o fallan» y «Fin de turno»
  comparte vibración y alto; no hay todavía sonido o canal individual por
  sesión.
- El daemon no persiste una lista de avisos descartados ni un historial de
  sesiones cerradas.
- La migración del sistema de avisos actual (`~/.copilot/hooks`) queda para
  cuando el usuario lo autorice.
- La app no incluye todavía un modo de reintento manual con diagnóstico de
  firewall/LAN; el fallback es `ADB reverse` o la red correcta.
