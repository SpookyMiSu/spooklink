# Estado de la Fase 1 (2026-12-28)

## Entregado

### Núcleo y parser de transcripts

- `spooklink-core::transcripts`: parser aislado del formato JSONL de VS Code
  Copilot (`user.message`, `assistant.message`, `tool.execution_start`,
  `tool.execution_complete`, `assistant.turn_start`, `assistant.turn_end`,
  errores).
- Reglas de interpretación:
  - `assistant.turn_end` con inactividad -> `done`;
  - `toolRequests` con `vscode_askQuestions` sin `tool.execution_start` e
    inactividad corta -> `needs_input` (pregunta con texto y opciones);
  - otras herramientas pendientes con ventana de estabilidad de 15 s ->
    `needs_input` (aprobación);
  - error no recuperable -> `error`;
  - `user.message` posterior reinicia el estado.
- Fixtures en `crates/spooklink-core/testdata/transcripts/` para `done`,
  `question`, `approval`, `error` y `working`.
- `SessionTracker`:
  - `apply_transcript_snapshot` crea/actualiza sesiones desde transcripts;
  - los hooks tienen prioridad sobre transcripts viejos;
  - asignación de `windowId` con `set_window`.

### Watcher en el daemon

- `spooklink-daemon::watcher` descubre los transcripts recientes de
  `workspaceStorage/*/GitHub.copilot-chat/transcripts` (ventana de 30 min,
  máximo 16 archivos) y lee solo la cola (384 KiB).
- Resuelve el nombre del proyecto desde `workspace.json` y limpia el sufijo
  `.code-workspace`.
- Sondeo cada 2 s y emisión de `session_updated` solo cuando cambia la clave del
  último evento.
- Configurable con `SPOOKLINK_WORKSPACE_STORAGE` para pruebas.

### Resolución sesión -> ventana

- `resolve_window_id` compara `cwd` con los workspaces de cada ventana y
  prefiere coincidencia exacta/de prefijo más larga y la ventana de un solo
  proyecto cuando hay varias.
- Si no hay `cwd`, busca por nombre de proyecto/hoja del workspace.
- Al registrarse una ventana se reasignan las sesiones conocidas.

### Enfoque de chat desde la app

- `ClientMessage::SessionFocus` -> el daemon busca la ventana de la sesión,
  encola una solicitud y responde `FocusResult`.
- La extensión mantiene un long-poll autenticado en
  `GET /v1/windows/{windowId}/focus`; al recibir una sesión ejecuta un comando
  de foco del chat disponible en VS Code (`workbench.action.chat.open`,
  `workbench.action.chat.focus` o `workbench.panel.chat.view.copilot.focus`) y
  muestra confirmación en la status bar.
- Si la sesión no tiene ventana asociada, la app recibe un mensaje claro.

### App Android

- Lista agrupada en secciones: «Seguidas» y luego una sección por proyecto.
- Botón «Seguir» / «Dejar de seguir» por sesión (persistente).
- Interruptor «Notificar solo sesiones seguidas».
- Botón «Enfocar en VS Code» por sesión.
- Las notificaciones llevan el `sessionId` para aplicar el filtro.

## Verificación

- `cargo test --workspace` verde: 12 pruebas en core (incluidas 6 del parser con
  fixtures), 3 en protocolo, 3 en daemon (watcher y resolución de ventana).
- `pnpm run typecheck` y `pnpm run build` verdes.
- `gradlew :app:testDebugUnitTest :app:assembleDebug` verdes.
- Prueba funcional local:
  - el watcher detectó dos sesiones reales de VS Code con proyecto
    `Area de trabajo rebblis` y `windowId` asignado;
  - `session_focus` por WebSocket devolvió
    `{"type":"focus_result","ok":true,"windowId":"..."}` y el daemon registró
    «foco solicitado» y «foco entregado a ventana»;
  - la app Android mostró la sección «Seguidas», la tarjeta de la sesión de
    prueba, los botones «Enfocar en VS Code» y «Seguir», y el interruptor de
    notificaciones.

## Límites conocidos

- El foco ejecuta el comando disponible para abrir/enfocar el panel de chat;
  VS Code no expone una API estable para enfocar una conversación concreta por
  `sessionId`, así que se enfoca el panel y se identifica la sesión en la status
  bar.
- El watcher cubre el harness Local de VS Code (transcripts por workspace). Las
  sesiones de `code chat` se ven mientras existan por hooks; su transcript vive
  en `~/.copilot/session-state` y no se escanea en esta fase.
- Los transcripts sin hooks pueden permanecer en `working` si el archivo deja
  de recibir eventos sin `assistant.turn_end`; se resuelve cuando el formato o
  las reglas de cierre se amplíen.
- No se añadieron todavía notificaciones configurables por proyecto individual
  ni un historial de sesiones cerradas.
