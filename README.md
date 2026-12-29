# SpookLink

Nombre de trabajo para una extensión de VS Code y su compañera Android que
conectan el teléfono con VS Code en local.

Es una herramienta transversal para trabajar con Copilot y con la pantalla
del teléfono desde el mismo entorno.

## Qué se quiere conseguir

- Ver en el móvil cómo avanza la sesión de Copilot: trabajando, herramienta
  actual, tiempo transcurrido, pregunta pendiente, error o fin de turno.
- Mantener los avisos locales fuertes cuando Copilot termina, pregunta o falla.
- Abrir en el móvil una aplicación web local que escuche en `127.0.0.1:9040`,
  usando ADB inverso.
- Ver la pantalla del teléfono dentro de VS Code y, más adelante, controlarla.
- Hacer todo sin nube: ADB por USB o Wi-Fi y un servidor local en el PC.

## Estado

- Plan actualizado en [docs/PLAN.md](docs/PLAN.md), arquitectura en
  [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md) y protocolo en
  [docs/PROTOCOLO.md](docs/PROTOCOLO.md).
- **Fase 0 entregada** (ver [docs/ESTADO-FASE0.md](docs/ESTADO-FASE0.md)):
  daemon Rust `spooklinkd`, extensión VS Code con QR, bridge de hooks y app
  Android nueva con escáner QR, emparejamiento TLS con pinning, WebSocket,
  session tracker y notificaciones.
- **Fase 1 entregada** (ver [docs/ESTADO-FASE1.md](docs/ESTADO-FASE1.md)):
  watcher de transcripts con fixtures, resolución de sesión a ventana,
  long-poll para enfocar el chat en VS Code, sesiones fijadas/seguidas y
  filtro de notificaciones en la app.
- **Fase 1b entregada** (ver [docs/ESTADO-FASE1B.md](docs/ESTADO-FASE1B.md)):
  motor ADB en el daemon, comando `SpookLink: Ver telefono` con capturas a
  ~1,5 fps, selector de dispositivo, clic, deslizamiento, Inicio y Atrás.
- **Fase 2 entregada** (ver [docs/ESTADO-FASE2.md](docs/ESTADO-FASE2.md)):
  app Android multi-módulo (core/feature), foreground service con notificación
  de estado y acción de reconectar, canales de notificación de alta prioridad,
  pantalla de Ajustes y revocación de dispositivos desde la extensión.
- **Fase 3 entregada** (ver [docs/ESTADO-FASE3.md](docs/ESTADO-FASE3.md)):
  espejo fluido con ventana externa de `scrcpy` gestionada por el daemon y la
  extensión, con parada, selección de dispositivo y estado del espejo.
- **Fase 4 y panel lateral** (ver [docs/ESTADO-FASE4.md](docs/ESTADO-FASE4.md)):
  responder preguntas y aprobar/denegar herramientas desde el móvil y desde un
  panel lateral de VS Code (`SpookLink` en la barra de actividad) con el estado
  del motor, QR de emparejamiento, sesiones, dispositivos, ADB y ajustes.
- Arquitectura aprobada: daemon Rust local por equipo (`spooklinkd`) +
  extensión VS Code fina en TypeScript + app Android nueva con Kotlin/Compose
  y core Rust/UniFFI. Un QR único por equipo para todas las ventanas de VS
  Code.
- SpookLink no reemplaza los hooks ni sistemas de avisos que el usuario ya tenga
  en `~/.copilot/hooks`.
- El proyecto está pensado para trabajarse con Copilot en VS Code usando el
  agente [SpookLink Dev](.github/agents/spooklink-dev.agent.md).

## Arquitectura del repo

- `crates/spooklink-protocol`: DTOs, versión y mensajes del protocolo.
- `crates/spooklink-core`: máquina de estados y reglas puras con pruebas.
- `crates/spooklink-daemon`: motor local Rust (`spooklinkd`) con HTTP/WSS, TLS,
  emparejamiento, sesiones, ADB y watcher de transcripts.
- `crates/spooklink-hook`: bridge de hooks por stdin.
- `crates/spooklink-ffi`: bindings UniFFI para Android.
- `extension/`: extensión VS Code fina en TypeScript.
- `android/`: app Android Kotlin/Compose (ver `android/README.md`).
- `scripts/smoke-fase0.mjs`: prueba de humo del flujo completo.

Comandos:

```powershell
pnpm install
cargo test --workspace
cargo build --workspace
pnpm run typecheck
pnpm run build
pnpm run test
pnpm run package
pnpm run android:bindings
pnpm run android:build
pnpm run android:install
pnpm run android:test
```

## Emparejamiento por QR

Al pedir el QR desde la extensión, el daemon activa el modo LAN opt-in y
muestra un código con identidad del equipo, una o varias direcciones
alcanzables, puerto TLS, huella SHA-256 del certificado y un código efímero de
un solo uso. La app valida la huella TLS, canjea el código y guarda un token
revocable por dispositivo.

## Hallazgos del entorno (28 de diciembre de 2026)

- VS Code 1.151.1, Node 26.10 y pnpm 12.6 en el PC.
- Teléfono Android 12 (API 31), 1080x2340, 480 dpi, ARM64.
- ADB por Wi-Fi funcionando: `adb connect <ip-del-pc>:<puerto>`.
- Una web local que escuche solo en `127.0.0.1:9040` se puede abrir en el
  teléfono con `adb reverse tcp:9040 tcp:9040`.
- Abrir el navegador por ADB puede chocar con el bloqueo de aplicaciones de
  algunos fabricantes. Para la UI móvil conviene la app propia; el navegador
  puede servir como alternativa si el usuario lo desbloquea.
- Capturar una pantalla completa por Wi-Fi tarda aproximadamente 0,44 a 1,0
  segundos. Un espejo por capturas daría 1 a 2 fps; sirve para ver estados, no
  para movimiento fluido.
- `scrcpy` no está instalado en el PC.
- Una sesión de Copilot que queda esperando pregunta usa la herramienta
  `vscode_askQuestions` y su transcript puede terminar en
  `assistant.turn_start`, no en `assistant.turn_end`.

## Cómo empezar a trabajarlo

1. Abrir esta carpeta en VS Code.
2. Leer [docs/PLAN.md](docs/PLAN.md) y [AGENTS.md](AGENTS.md).
3. Iniciar un chat con el agente **SpookLink Dev** o pegar el contenido de
   [PROMPT_INICIAL.md](PROMPT_INICIAL.md) en Copilot.
4. Pedir primero la Fase 0 completa. No empezar por el espejo de pantalla ni
   por responder preguntas desde el móvil.

## Documentos

- [docs/PLAN.md](docs/PLAN.md): alcance, arquitectura, fases, complejidad,
  riesgos y criterios de aceptación.
- [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md): decisión del daemon Rust por
  equipo y capas del monorepo.
- [docs/PROTOCOLO.md](docs/PROTOCOLO.md): QR, emparejamiento, WebSocket y modelo
  de sesión.
- [AGENTS.md](AGENTS.md): reglas de trabajo para cualquier agente.
- [SECURITY.md](SECURITY.md): modelo de seguridad y reporte de vulnerabilidades.
- [PROMPT_INICIAL.md](PROMPT_INICIAL.md): primer mensaje listo para Copilot.
- [.github/agents/spooklink-dev.agent.md](.github/agents/spooklink-dev.agent.md):
  agente de VS Code para este proyecto.

## Regla de convivencia

El sistema de avisos actual está instalado en `~/.copilot/hooks` y se usa a
diario. SpookLink debe probar sus hooks en archivos propios y no reemplazar los
actuales hasta que el usuario lo pida expresamente.
