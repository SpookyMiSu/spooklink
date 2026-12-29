# Protocolo de SpookLink (v1)

Estado: vigente tras la Fase 4 (incluye panel lateral y acciones).

## 1. QR de emparejamiento

Formato URI:

```text
spooklink://pair?v=1&pc=<uuid>&host=<host1,host2>&port=<puerto>&fp=<sha256-hex>&code=<token-efimero>&exp=<epoch>
```

Campos:

| Campo | Descripción |
|---|---|
| `v` | Versión del protocolo. |
| `pc` | Identidad estable del equipo (UUID). |
| `host` | Una o varias direcciones alcanzables separadas por coma. La primera es la preferida. |
| `port` | Puerto TLS del daemon. |
| `fp` | Huella SHA-256 del certificado TLS (hex). |
| `code` | Código efímero de un solo uso para el emparejamiento. |
| `exp` | Caducidad del código en segundos epoch. |

El QR se regenera cuando el usuario lo pide. La identidad `pc` y el certificado
son estables; el `code` y `exp` cambian.

## 2. Emparejamiento

1. La app escanea el QR y valida `v`, `exp` y el formato.
2. La app abre TLS hacia `host:port` y comprueba que la huella del certificado
   coincide con `fp`.
3. La app envía `POST /v1/pair/claim` con `pc`, `code` y datos del dispositivo.
4. El daemon valida el código (un solo uso y vigente), registra el dispositivo
   y devuelve un token aleatorio.
5. La app guarda el token en Keystore. El daemon guarda solo su hash.

## 3. WebSocket

Endpoint: `wss://<host>:<port>/v1/ws`

Primer mensaje del cliente:

```json
{
  "type": "auth",
  "token": "<token-dispositivo>",
  "deviceId": "<uuid>"
}
```

Respuesta del daemon:

```json
{
  "type": "snapshot",
  "protocol": 1,
  "equipment": {
    "id": "<uuid>",
    "name": "<nombre>"
  },
  "sessions": []
}
```

Después, el daemon envía eventos incrementales con el mismo modelo de sesión.

### Mensajes del cliente

| Tipo | Uso |
|---|---|
| `auth` | Autenticación inicial. |
| `session_focus` | Pedir a VS Code que enfoque la ventana/chat de una sesión. |
| `question_answer` | Responder una pregunta pendiente (`sessionId`, `requestId`, `answers`). |
| `approval_decision` | Permitir o denegar una herramienta (`sessionId`, `approve`). |
| `session_pin` | Fijar/seguir una sesión en el dispositivo. |
| `ping` | Latido. |

### Mensajes del daemon

| Tipo | Uso |
|---|---|
| `snapshot` | Estado completo inicial o tras reconexión. |
| `session_updated` | Cambio de estado, herramienta o pregunta pendiente. |
| `session_removed` | Sesión cerrada o ventana desconectada. |
| `focus_result` | Resultado de `session_focus` (`ok`, `windowId`, `message`). |
| `action_result` | Resultado de una respuesta o decisión (`kind`, `sessionId`, `ok`, `message`). |
| `pong` | Respuesta a `ping`. |
| `error` | Error de protocolo, autenticación o revocación (`code: "revoked"`). |

## 4. Modelo de sesión

```json
{
  "sessionId": "abc",
  "project": "mi-proyecto",
  "title": "Mejora responsiva del dashboard",
  "windowId": "ventana-1",
  "status": "needs_input",
  "tool": "vscode_askQuestions",
  "startedAt": "2026-12-28T21:17:11.891Z",
  "lastActivityAt": "2026-12-28T21:17:11.891Z",
  "pendingAction": {
    "kind": "question",
    "tool": "vscode_askQuestions",
    "title": "Alcance modulo Sistema",
    "requestId": "<resolveId>",
    "answerable": true,
    "questions": [
      {
        "id": "<resolveId>:0",
        "header": "Alcance modulo Sistema",
        "question": "Con que pestanas arrancamos?",
        "options": ["Viajes + Posiciones + Sondeo"],
        "multiSelect": false,
        "allowFreeformInput": true
      }
    ]
  }
}
```

Estados: `working`, `needs_input`, `done`, `error`, `unknown`.

- `title` es el nombre visible de la sesion de chat que VS Code guarda en
  `state.vscdb` (`ItemTable`, clave `chat.ChatSessionStore.index`, objetos
  `entries`); es opcional y el cliente cae a `project` si no llega.
- `requestId` es el `resolveId` del carrusel (`vscode_askQuestions`) o el
  `toolCallId` de la herramienta.
- Cada pregunta lleva `id` = `<requestId>:<indice>`, que es la clave que espera
  VS Code al responder.
- `answerable` es `false` cuando la pregunta viene de una elicitación del chat
  CLI (`ask_user`); se muestra pero no se puede responder desde SpookLink
  todavía.
- `answers` viaja con la forma de VS Code: `{"<id>": "texto"}`,
  `{"<id>": {"selectedValue": "...", "freeformValue": "..."}}` o
  `{"<id>": {"selectedValues": [...], "freeformValue": "..."}}`.

## 4.1 Fuentes de datos y ventanas

- Los hooks de Copilot llegan por `POST /v1/hooks/event` y tienen prioridad.
- El daemon vigila las colas recientes de los transcripts de VS Code
  (`workspaceStorage/*/GitHub.copilot-chat/transcripts/*.jsonl`) cada 2 s para
  cubrir sesiones sin hooks activos. El formato se interpreta en
  `spooklink-core::transcripts` y está cubierto con fixtures.
- VS Code no emite hook al abrir el dialogo de permiso de una herramienta: la
  espera de permiso se deduce del transcript (herramienta pedida en
  `assistant.message` sin `tool.execution_start` tras el tiempo de estabilidad).
  Aunque el archivo no cambie, el daemon lo re-evalua mientras haya una
  herramienta pedida sin ejecutar, y ese caso `approval` puede sobreescribir el
  `working` que dejo el hook.
- Cada sesión se asocia a la ventana de VS Code cuyo workspace coincide con el
  `cwd` o el nombre del proyecto. En empate se prefiere la ventana de un solo
  proyecto.
- La extensión mantiene un long-poll autenticado en
  `GET /v1/windows/{windowId}/actions` para recibir solicitudes de foco y
  acciones (`focus`, `answer`, `approval`) y las confirma en
  `POST /v1/actions/result`.

## 5. HTTP local

| Método | Ruta | Uso |
|---|---|---|
| `GET` | `/health` | Salud del daemon (sin datos sensibles). |
| `POST` | `/v1/pairing/start` | Generar QR y código efímero (requiere token local). |
| `POST` | `/v1/pair/claim` | Canjear el código efímero del QR. |
| `POST` | `/v1/hooks/event` | Eventos normalizados de `spooklink-hook`. |
| `GET` | `/v1/sessions` | Snapshot de sesiones (token local). |
| `GET` | `/v1/windows` | Ventanas de VS Code registradas (token local). |
| `POST` | `/v1/windows/register` | Registro de una ventana de VS Code. |
| `POST` | `/v1/windows/heartbeat` | Latido de ventana. |
| `POST` | `/v1/windows/unregister` | Cierre de ventana. |
| `GET` | `/v1/windows/{windowId}/actions` | Long-poll de foco y acciones para esa ventana. |
| `POST` | `/v1/actions/result` | Resultado de una acción (`kind`, `sessionId`, `ok`, `message`). |
| `GET` | `/v1/adb/devices` | Dispositivos ADB en estado `device` (token local). |
| `GET` | `/v1/adb/screencap?serial=...` | Captura PNG del dispositivo (token local). |
| `POST` | `/v1/adb/input` | Clic, deslizamiento, Inicio o Atrás con coordenadas validadas. |
| `GET` | `/v1/devices` | Dispositivos emparejados (id y nombre, sin hashes). |
| `POST` | `/v1/devices/revoke` | Revoca un dispositivo y cierra sus WebSocket. |
| `GET` | `/v1/scrcpy/status` | Disponibilidad y estado de la ventana de espejo. |
| `POST` | `/v1/scrcpy/start` | Abre el espejo fluido de `scrcpy` para un serial. |
| `POST` | `/v1/scrcpy/stop` | Cierra la ventana de espejo activa. |

Las rutas `/v1/*` requieren token local para la extensión o token de
dispositivo para la app, según corresponda.
