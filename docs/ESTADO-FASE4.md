# Estado de la Fase 4 y panel lateral (2026-12-28)

## Entregado

### Respuesta desde el móvil

- Protocolo (`crates/spooklink-protocol`):
  - `PendingQuestion` añade `id` (`<requestId>:<indice>`), `multiSelect` y
    `allowFreeformInput`.
  - `PendingAction` añade `requestId` y `answerable`.
  - Mensajes `question_answer` y `approval_decision` del cliente; `action_result`
    del daemon.
  - `extract_questions` cubre `questions[]`, `tool_input`, `toolCalls[0].args` y
    los argumentos como texto JSON (`toolArgs`), además del JSON Schema de
    `ask_user` (`message` + `requestedSchema`).
- Core (`crates/spooklink-core`): `PendingAction` con `requestId` e `id` de
  preguntas; `answerable` solo es `true` para la herramienta de preguntas del
  chat local (`vscode_askQuestions`).
- Daemon (`spooklinkd`):
  - `GET /v1/windows/{windowId}/actions` sustituye al long-poll de foco y
    entrega foco, respuesta o aprobación.
  - `POST /v1/actions/result` recibe la confirmación de la extensión.
  - El WebSocket procesa `question_answer` y `approval_decision`; rechaza las
    preguntas no respondibles (chat CLI) con un `action_result` explicativo.
  - La resolución de ventana usa la ventana con foco cuando la sesión no tiene
    proyecto reconocible (chat CLI).
- Extensión:
  - `actions.ts`: `answerQuestion` ejecuta
    `_chat.notifyQuestionCarouselAnswer(requestId, answers)`;
    `approvalDecision` usa `workbench.action.chat.acceptTool` /
    `workbench.action.chat.skipTool`.
  - `windowRegistration` envía `focused` y el heartbeat se refresca al cambiar
    el foco de la ventana.
- App Android:
  - `PendingAction` interactiva: radios/checks, texto libre y botón
    «Enviar respuesta» con el formato de respuestas de VS Code
    (`PendingAnswers.kt`, con pruebas).
  - «Permitir»/«Denegar» para aprobaciones.
  - Las preguntas del chat CLI se muestran con la nota «responde en VS Code».

### Panel lateral de VS Code

- Nuevo contenedor de barra de actividad `SpookLink` con webview
  `spooklink.sidebar` y comando `SpookLink: Abrir panel lateral`.
- El panel muestra:
  - estado del motor (equipo, puerto local, LAN);
  - QR de emparejamiento a demanda (modo LAN con aviso de riesgo);
  - sesiones de Copilot con su estado, herramienta y tiempo, con controles para
    responder preguntas, aprobar/denegar herramientas y enfocar el chat;
  - dispositivos emparejados (revocar) y dispositivos ADB (espejo);
  - acciones del motor (configurar hooks, detener motor);
  - ajustes (`autostart`, rutas de `spooklinkd`, `adb`, `spooklink-hook` y
    `scrcpy`).
- El panel refresca cada 2 s mientras está visible.
- `Configurar hooks` copia `spooklink-hook` a `~/.spooklink/bin` y escribe
  `~/.copilot/hooks/spooklink-dev.json` apuntando a esa ruta estable, para que
  la configuración sobreviva a las actualizaciones de la extensión.

## Verificación realizada

- `cargo test --workspace` verde (incluye pruebas de `toolArgs` como texto JSON,
  del schema de `ask_user` y de `attach_question_ids`).
- `pnpm run typecheck`, `pnpm run build` y `pnpm run package` verdes;
  VSIX 0.1.3 instalado.
- Android: `gradlew :app:assembleDebug testDebugUnitTest` verde; APK instalado
  en el Huawei (`2ASVB22118003492`).
- Prueba real en el teléfono:
  - la app mostró la pregunta pendiente con opciones y texto libre;
  - al pulsar «Enviar respuesta» el daemon registró
    `respuesta a pregunta ... -> ventana ...` y la extensión confirmó
    `resultado de accion answer ...: ok=true`;
  - el panel lateral se validó en un navegador con el HTML real del webview
    (estado, sesiones, pregunta interactiva, aprobación, dispositivos, ADB,
    motor y ajustes) y se corrigió el cronómetro que sobrescribía la línea de
    herramienta.
- `ask_user` del chat CLI: un evento `preToolUse` con `toolArgs` en texto JSON se
  parsea y la app muestra sus opciones (antes llegaba sin preguntas).

## Límites conocidos

- Responder una elicitación del chat CLI (`ask_user`) no está soportado: VS Code
  no expone un comando para contestar el RPC de elicitación del agent host. La
  app y el panel la muestran en modo lectura.
- El panel lateral solo carga tras reiniciar VS Code (las extensiones se
  detectan al arrancar el proceso principal); actualizar la extensión desde la
  CLI requiere cerrar y abrir VS Code.
- Las respuestas dependen de que el chat esté en una ventana registrada; si no
  hay ventana asociada, el daemon responde con error explicativo.
