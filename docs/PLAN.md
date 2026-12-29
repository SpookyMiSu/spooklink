# Plan de SpookLink

## 1. Resumen

SpookLink es un puente local entre VS Code y un teléfono Android. El objetivo
principal es que el móvil sirva como segunda pantalla para el trabajo con
Copilot:

- mostrar el estado del chat en tiempo real;
- avisar cuando hace falta responder, cuando termina o cuando falla;
- abrir en el móvil una aplicación web local del PC;
- mostrar la pantalla del teléfono dentro de VS Code.

El proyecto es independiente y open source. No usa nube, no usa telemetría y
no depende de servicios externos. La conexión con el teléfono se hace por ADB
(USB o Wi-Fi) o por un servidor local en el PC con TLS y emparejamiento por QR.

Recomendación de arranque: hacer primero la Fase 0 y después la Fase 1. El
espejo fluido y la respuesta desde el móvil son fases posteriores y no deben
bloquear el MVP.

## 1.1 Decisiones cerradas (2026-12-28)

- **Motor Rust por equipo (`spooklinkd`)**: el daemon concentra servidor
  HTTP/WSS, emparejamiento, sesiones, ADB, watcher de transcripts y bridge de
  hooks. La extensión de VS Code queda fina en TypeScript: comandos, webview,
  status bar, registro de ventana y ciclo de vida del daemon. Una extensión
  100% Rust no es viable con la API estable de VS Code.
- **App Android nueva** con Kotlin/Compose y core Rust compartido vía UniFFI.
  El escáner QR funciona sin servicios de Google.
- **Un QR único por equipo**. El emparejamiento es teléfono ↔ PC; todas las
  ventanas de VS Code se registran en el mismo daemon y la app ve sus sesiones.
- **LAN opt-in + TLS autofirmado con pinning**. El QR incluye IP(s), puerto,
  huella del certificado y un código efímero de un solo uso. Cada teléfono
  recibe un token aleatorio revocable. Loopback + `ADB reverse` quedan como
  respaldo.
- **Transporte intercambiable**: el protocolo no depende de la red; debe
  funcionar sobre LAN, `ADB reverse`, Radmin VPN, Tailscale, WireGuard u otro
  túnel configurado por el usuario. GitHub solo se usa para código, incidencias
  y releases; la app y la extensión no llaman a GitHub en ejecución.
- **MVP de interacción**: solo lectura, notificaciones y enfocar la ventana o
  el chat en VS Code. Responder o aprobar desde el móvil queda para una fase de
  investigación.
- **Vincular sesiones**: la app permite fijar/seguir sesiones, agruparlas por
  PC/proyecto y configurar qué eventos notifican.
- **Licencia MIT** y repositorio open source sin referencias a proyectos
  privados.

## 2. Hallazgos verificados el 28 de diciembre de 2026

- PC: VS Code 1.151.1, Node 26.10.0, pnpm 12.6, ADB.
- Teléfono: Android 12 (API 31), 1080x2340, 480 dpi, ARM64.
- ADB por Wi-Fi funcionando en la red local.
- Una web local que escucha en `127.0.0.1:9040` respondió `HTTP 200` en 38 ms
  desde el teléfono con `adb reverse tcp:9040 tcp:9040`. Es viable ver la web
  local en el móvil sin abrir puertos en la LAN.
- Abrir el navegador del teléfono por ADB puede activar el bloqueo de
  aplicaciones del fabricante. La UI móvil debe ir en una app/WebView propia.
- Capturar una pantalla completa por Wi-Fi tarda entre 0,44 y 1,0 segundos
  (unos 300 KB por fotograma). Un espejo por capturas ofrece 1 a 2 fps; sirve
  para revisar estados y pantallas, no para animaciones fluidas.
- `scrcpy` no está instalado en el PC.
- La sesión de Copilot que estaba en curso usó el harness Local y se detuvo con
  la herramienta `vscode_askQuestions`. El transcript terminó en
  `assistant.turn_start`, con la petición de pregunta pendiente, no en
  `assistant.turn_end`.
- Los hooks de usuario no se aplican retroactivamente a una sesión ya abierta.
  Hace falta un lector de transcripts para la sesión actual y para el harness
  Local; los hooks quedan como fuente principal para sesiones nuevas.
- El transcript puede escribir con retraso los eventos de ejecución. En la
  sesión del 28 de diciembre, una herramienta normal apareció como pendiente
  durante varios segundos aunque ya se había ejecutado. Para aprobaciones
  genéricas hace falta una ventana de estabilidad amplia (15 s o más); para
  preguntas explícitas como `vscode_askQuestions` se puede usar una ventana
  corta.
- Un servicio foreground de la app Android puede despertar incluso si el
  sistema la mató o el usuario la forzó a detenerse.

Los valores de IP, número de serie, sessionId y puerto son datos del entorno.
No deben quedar fijos en el código del producto.

## 3. Alcance

### 3.1 MVP de la Fase 1

1. Daemon Rust local por equipo con servidor HTTP/WSS, TLS, identidad y
   emparejamiento por QR.
2. Extensión de VS Code fina en TypeScript que arranca el daemon, registra su
   ventana/workspace y muestra QR y estado.
3. Monitor de sesiones múltiples con estados:
   - `working`: el agente está trabajando;
   - `needs_input`: hay una pregunta o una aprobación pendiente;
   - `done`: el turno terminó;
   - `error`: ocurrió un error no recuperable;
   - `unknown`: sin datos suficientes.
4. App Android con emparejamiento QR, lista de sesiones de todas las ventanas
   de VS Code emparejadas, notificaciones y reconexión.
5. Vista de estado por sesión: proyecto, ventana, estado, tiempo transcurrido,
   herramienta actual, última actualización y pregunta pendiente.
6. Comando para abrir una URL local (por defecto `9040`) en el móvil usando ADB
   inverso.
7. Integración con los avisos existentes sin duplicarlos.

La pregunta pendiente se muestra en solo lectura en el MVP. Se puede enfocar la
ventana/chat en VS Code y notificar; responder desde el móvil queda para una
fase de investigación.

### 3.2 Fase 1b opcional: ver el teléfono

Vista de la pantalla del teléfono dentro de un Webview de VS Code a partir de
capturas periódicas (1 a 2 fps), con botones para toque, deslizamiento e
inicio. No es un espejo fluido; es una forma de revisar la pantalla sin cambiar
de ventana.

### 3.3 Fases posteriores

- Fase 2: integrar el panel en una WebView de la app Android, para evitar el
  bloqueo del navegador y mantener una conexión WebSocket viva.
- Fase 3: espejo fluido y control. Primero lanzar `scrcpy` como ventana
  externa; después investigar si se puede integrar el video en el Webview.
- Fase 4: responder preguntas, aprobar permisos o enviar prompts desde el
  móvil. Requiere investigar APIs estables; no se promete hasta tener un spike
  exitoso.

### 3.4 No objetivos iniciales

- Streaming token por token de la respuesta del modelo.
- Acceso desde fuera de la red local o desde Internet.
- iOS.
- Audio del teléfono dentro de VS Code.
- Control remoto completo del teléfono en la primera versión.
- Reemplazar otras herramientas o su infraestructura.

## 4. Arquitectura aprobada

```text
PC (una instancia de spooklinkd por equipo)
  VS Code ventana 1 ──┐
  VS Code ventana 2 ──┼──> registro de ventanas / sesiones
  VS Code ventana 3 ──┘         │
                                 v
  Copilot / harness Local        spooklinkd (Rust)
    |-- hooks (JSON por stdin)     |-- identidad de equipo + TLS propio
    |     `--> spooklink-hook ────>|-- HTTP/WSS en loopback
    |                              |-- WSS LAN opt-in + QR de emparejamiento
    `-- transcripts (*.jsonl)      |-- SessionTracker + agregador multi-ventana
          `--> TranscriptAdapter   |-- ADB Manager (reverse, capturas, input)
                                   `-- watcher de transcripts
                                            │
                                            v
Teléfono Android (Kotlin/Compose + core Rust UniFFI)
  |-- QR de emparejamiento (ZXing/CameraX offline)
  |-- WebSocket TLS con pinning y token revocable
  |-- Notificaciones + foreground service
  `-- Transporte: LAN, ADB reverse, Radmin VPN, Tailscale, WireGuard u otro túnel
```

### Componentes

**Daemon `spooklinkd` (Rust)**: único motor por equipo. Mantiene la identidad
estable del equipo y el certificado TLS, genera el QR y los tokens, recibe el
registro de ventanas de VS Code, agrega sesiones, escucha hooks y transcripts,
comprueba la huella TLS en las conexiones y administra ADB.

**Extensión VS Code (TypeScript)**: fina. Arranca el daemon si no está en
marcha, registra la ventana y sus workspaces, expone comandos (mostrar QR,
sesiones, dispositivos, abrir `9040`, reiniciar motor), muestra webview de QR y
status bar, y enfoca la ventana/chat desde una petición del daemon.

**Hook bridge (`spooklink-hook`)**: binario Rust pequeño invocado por los hooks.
Lee el JSON de stdin, normaliza alias de campos y hace un POST corto al daemon.
Si el daemon no está, termina en menos de 2 segundos sin bloquear al agente. La
configuración de ejecución (puerto y token local) vive en un archivo generado
por el daemon, no dentro del JSON del hook.

**TranscriptAdapter**: lee solo la cola de los transcripts del harness Local y
reconstruye eventos cuando los hooks no están disponibles. El formato se aísla
detrás de una interfaz y se cubre con fixtures.

**SessionTracker**: convierte eventos de hooks y transcripts en un estado por
sesión. Es la única pieza que conoce ambos formatos. La UI y la API no dependen
del formato crudo.

**App Android**: Kotlin/Compose multi-módulo con core Rust compartido vía
UniFFI. Usa WebSocket TLS con pinning, Keystore para tokens, foreground service
y notificaciones de alta prioridad. No depende de Chrome ni de servicios de
Google para el escáner QR.

**Transportes**: LAN, `ADB reverse`, Radmin VPN, Tailscale, WireGuard u otro
túnel configurado por el usuario. El protocolo es igual en todos; la seguridad
no depende de la red.

## 5. Fuentes de datos del chat

### Hooks, fuente principal

Eventos previstos:

- `sessionStart`
- `userPromptSubmitted`
- `preToolUse`
- `postToolUse`
- `agentStop`
- `errorOccurred`
- `notification`

El bridge debe normalizar también los alias PascalCase que use el harness Local.
Para preguntas se usa `preToolUse` con nombres como `vscode_askQuestions`,
`ask_user` o `ask_questions`. Como el parser Local ignora `matcher`, el filtro
por nombre de herramienta debe hacerse en el script, no solo en la
configuración del hook.

Los hooks no se cargan en sesiones que ya estaban abiertas. Por eso el MVP
necesita el respaldo de transcripts.

### Transcripts, respaldo

Ubicación observada:

```text
%APPDATA%\Code\User\workspaceStorage\<hash>\GitHub.copilot-chat\transcripts\<sessionId>.jsonl
```

El adaptador debe descubrir el workspace por `workspace.json` o por la ventana
activa y trabajar con el archivo más reciente que esté siendo escrito. Reglas
mínimas de interpretación:

- `assistant.turn_end` sin herramientas pendientes y con inactividad: fin de
  turno.
- `assistant.turn_start` después de un mensaje con `toolRequests` sin
  `tool.execution_start` posterior: espera de pregunta o aprobación.
- `user.message` posterior invalida una espera antigua.

Hay que leer solo la cola del archivo y evitar releer megabytes en cada tick.
El formato puede cambiar entre versiones de VS Code; debe quedar aislado y
cubierto con fixtures.

### Lo que no se puede prometer

Los transcripts del harness Local registran el mensaje del asistente cuando
termina una llamada del modelo, no necesariamente cada token de la respuesta.
El dashboard mostrará estado y pasos, no necesariamente texto en streaming.
Para texto token por token habría que usar APIs internas o propuestas de VS
Code; eso no es parte del MVP.

## 6. Modelo de estado

Ejemplo orientativo de lo que verá la UI móvil:

```json
{
  "sessionId": "abc",
  "project": "mi-proyecto",
  "status": "needs_input",
  "tool": "vscode_askQuestions",
  "startedAt": "2026-12-28T21:17:11.891Z",
  "lastActivityAt": "2026-12-28T21:17:11.891Z",
  "pendingAction": {
    "kind": "question",
    "tool": "vscode_askQuestions",
    "title": "Alcance modulo Sistema",
    "questions": [
      {
        "header": "Alcance modulo Sistema",
        "question": "Con que pestanas arrancamos?",
        "options": ["Viajes + Posiciones + Sondeo"]
      }
    ]
  }
}
```

Estados y transiciones:

- sin sesión -> `unknown`;
- `userPromptSubmitted` o primer `preToolUse` -> `working`;
- pregunta detectada o herramienta pendiente -> `needs_input`;
- `agentStop` -> `done`;
- `errorOccurred` no recuperable -> `error`;
- nueva petición en la misma sesión -> vuelve a `working`.

Una pregunta pendiente no se convierte en `done` hasta que se responda y el
turno termine de verdad.

## 7. Fases

### Fase 0: base y spike (1 a 2 días)

Objetivo: demostrar el circuito completo con la menor cantidad de código.

- Scaffold del monorepo: crates Rust (protocol, core, daemon, hook, ffi),
  extensión TypeScript con esbuild y pnpm, scripts de verificación y licencia
  MIT.
- Daemon con `/health`, identidad de equipo, certificado TLS propio, puerto
  loopback y WebSocket autenticado.
- Archivo de ejecución con puerto y token local generados al arrancar.
- Emparejamiento por QR único de equipo con código efímero, huella TLS y tokens
  por dispositivo; modo LAN opt-in.
- Extensión que arranca el daemon, registra su ventana/workspace y muestra QR.
- `adb reverse` automático al iniciar y limpieza al detener.
- Bridge de hooks propio (`spooklink-hook`) y archivo de hooks de prueba
  separado del sistema actual.
- Un evento `preToolUse` de pregunta y un `agentStop` enviados de punta a
  punta.
- Comando "SpookLink: Abrir 9040 en el móvil" con `adb reverse` y apertura de
  URL.

Criterio de aceptación: la app o cliente de prueba conecta con el QR, valida la
huella TLS y recibe un evento de hook en menos de 2 segundos; una web local se
abre en el móvil con ADB inverso. No se toca el sistema de avisos actual.

### Fase 1: MVP de monitor de chat (entregada 2026-12-28)

- SessionTracker completo con estados normalizados y soporte multi-ventana.
- Agregador de sesiones por equipo y agrupación por proyecto/ventana.
- Descubrimiento de sesiones y transcript watcher para el harness Local.
- Hook bridge para sesiones nuevas, con filtro de herramientas de pregunta.
- App Android con lista de sesiones, estado, tiempo, herramienta actual y
  pregunta pendiente en solo lectura.
- Fijar/seguir sesiones y configurar notificaciones por sesión y proyecto.
- Reconexión de WebSocket y estado de conexión visible.
- Integración con los avisos actuales: no duplicar notificaciones.
- Tests unitarios de normalización y fixtures de transcripts: fin de turno,
  pregunta pendiente, error y aprobación pendiente.
- Comprobación de punta a punta con el Huawei.

Criterio de aceptación: durante una tarea real, la app muestra `working` con la
herramienta actual; al aparecer `vscode_askQuestions` pasa a `needs_input` y
muestra el texto de la pregunta; al responder y terminar pasa a `done`; si hay
un error no recuperable pasa a `error`. Con varias ventanas abiertas se ven
sus sesiones y se puede enfocar la ventana correcta. La app sigue funcionando
tras recargar la extensión y tras reconectar el WebSocket.

### Fase 1b: ver el teléfono por capturas (entregada 2026-12-28)

- Comando "SpookLink: Ver teléfono".
- Panel Webview con capturas de `adb exec-out screencap -p` a 1-2 fps.
- Traducción de clics y gestos a `adb shell input`.
- Botón de inicio y selector de dispositivo si hay más de uno.

Criterio de aceptación: se ve la pantalla del teléfono en VS Code con latencia
de hasta 1 segundo por fotograma y se puede volver al inicio desde el panel.
No se presenta como espejo de video fluido.

### Fase 2: app Android de SpookLink (entregada 2026-12-28)

- App Kotlin/Compose multi-módulo con core Rust/UniFFI compartido.
- Emparejamiento QR offline y conexión WSS con pinning TLS.
- Foreground service y canales de notificación de alta prioridad.
- WebSocket persistente con reconexión y token revocable.
- Migrar los avisos actuales solo con autorización del usuario.

### Fase 3: espejo fluido (entregada 2026-12-28)

- Spike con `scrcpy` como ventana externa (elegido).
- Investigar si se puede integrar el video en un Webview; alternativas:
  `ws-scrcpy`, un cliente scrcpy en Node o `screenrecord` con WebCodecs
  (evaluadas y aparcadas; ver `docs/ESTADO-FASE3.md`).
- Decisión: la ventana externa de `scrcpy` es el espejo fluido oficial y
  `SpookLink: Ver telefono` queda como visor ligero integrado.

### Fase 4: interacción de chat desde el móvil (entregada 2026-12-28)

- Entregado: responder `vscode_askQuestions` desde la app y desde un panel
  lateral de VS Code (`SpookLink`) y aprobar/denegar herramientas con
  `workbench.action.chat.acceptTool` / `skipTool`. Ver
  [ESTADO-FASE4.md](ESTADO-FASE4.md).
- Vía usada: comando interno `_chat.notifyQuestionCarouselAnswer` con el
  `resolveId` del carrusel y las respuestas en el formato de VS Code.
- Límite: las elicitaciones `ask_user` del chat CLI se muestran pero no se
  pueden responder todavía (no hay comando público para el RPC del agent host).
- No se simulan clics de la UI.

## 8. Complejidad estimada

| Módulo | Fase | Complejidad | Esfuerzo aproximado |
|---|---|---|---|
| Extensión, servidor local, token y ADB reverse | 0 | Baja-media | 1 a 2 días |
| Bridge de hooks y SessionTracker | 1 | Media | 2 a 4 días |
| Lector de transcripts del harness Local | 1 | Media | 1 a 3 días |
| Dashboard móvil servido por la extensión | 1 | Media | 2 a 4 días |
| Vista previa web local con ADB reverse | 0-1 | Baja | 0,5 días |
| Ver el teléfono por capturas e input | 1b | Media | 2 a 4 días |
| WebView + WebSocket en app Android | 2 | Media | 3 a 5 días |
| Espejo de video fluido embebido | 3 | Alta | 1 a 3 semanas |
| Responder preguntas desde el móvil | 4 | Alta/incierta | Spike de 2 a 3 días y luego 1 a 2 semanas |

Las estimaciones son gruesas, para un desarrollador y sin contar diseño visual.
El MVP de las fases 0 y 1 es el bloque de mayor valor y menor riesgo. El espejo
fluido es la parte más cara; para ver webs locales, la vista previa por ADB
reverse resuelve mucho antes y con mucha menos complejidad.

## 9. Seguridad y privacidad

- El daemon escucha por defecto solo en `127.0.0.1`; al teléfono se expone con
  `adb reverse`.
- El modo LAN es **opt-in explícito** y muestra aviso de riesgo al activarse.
- TLS autofirmado generado en el equipo; la huella del certificado va en el QR
  y la app la fija (pinning). El QR incluye un código efímero de un solo uso.
- Token aleatorio revocable por dispositivo; se guarda en Keystore en Android y
  hasheado en el PC. La identidad del equipo es estable entre reinicios.
- No registrar prompts completos, respuestas, tokens ni contenido de
  herramientas. La telemetría de estado no debe incluir secretos.
- Enviar a la UI solo los campos necesarios. Las preguntas y opciones se
  muestran cuando están pendientes; el contenido histórico se evita por
  defecto.
- Validar números y coordenadas antes de construir comandos ADB.
- El lector de transcripts trata el JSONL como dato no confiable y valida
  longitudes y tipos.
- El escáner QR y la UI de la app Android no dependen de servicios de Google.
- El bloqueo de aplicaciones del Huawei puede impedir abrir navegadores desde
  ADB; no intentar saltarlo. La app propia usa Compose/WebView y un mensaje
  claro.

## 10. Riesgos

| Riesgo | Impacto | Mitigación |
|---|---|---|
| El formato interno de transcripts cambia con VS Code | Medio | Aislar el adaptador, fixtures y usar hooks como fuente principal |
| Los hooks no se cargan en sesiones existentes | Alto para la sesión actual | Detección por transcript ya probada en el sistema de avisos |
| ADB Wi-Fi se cae tras reiniciar el teléfono o cambiar la IP | Medio | Comando de reconexión guiado y aviso en la UI |
| App lock o restricciones de batería de Huawei | Medio | WebView propia, foreground service y mensajes de diagnóstico |
| Espejo de pantalla con baja tasa de refresco | Medio | No prometer fluidez; Fase 1b con capturas y Fase 3 con scrcpy |
| Respuesta desde el móvil sin API estable | Alto | Spike de investigación; no incluir en el MVP |
| Exposición de contenido del chat | Alto | TLS con pinning, token revocable, minimización de datos y sin logs sensibles |
| Firewall de Windows o aislamiento de clientes en Wi-Fi | Medio | Diagnóstico claro, fallback `ADB reverse`, QR con varias IPs y guía de regla |
| Cambio de IP o reconexión fuera de casa | Medio | Re-emisión de QR; Radmin/Tailscale/WireGuard como transporte alternativo |

## 11. Verificación del producto

- Pruebas unitarias de SessionTracker y del parser de transcripts.
- Pruebas de integración del script de hooks contra un servidor falso.
- Prueba manual con el Huawei:
  - `adb devices`;
  - `adb reverse --list`;
  - abrir la UI móvil;
  - lanzar una tarea corta con una pregunta;
  - comprobar los estados;
  - desconectar y reconectar el WebSocket;
  - abrir `9040` mediante ADB reverse;
  - verificar que el sistema de avisos actual sigue funcionando.
- Revisar que el proceso de hooks no tarde más de 2 segundos cuando el servidor
  no está disponible.

## 12. Decisiones cerradas (2026-12-28)

1. **Motor**: daemon Rust por equipo + extensión TypeScript fina.
2. **Emparejamiento**: un QR único por equipo; varias ventanas de VS Code se
   registran en el mismo daemon.
3. **Seguridad**: LAN opt-in con TLS autofirmado, pinning y token revocable.
4. **MVP**: lectura, notificaciones y enfocar ventana/chat; responder o aprobar
   desde el móvil es Fase 4 de investigación.
5. **Sesiones**: fijar/seguir, agrupar por PC/proyecto y elegir notificaciones.
6. **App**: nueva, Kotlin/Compose + core Rust/UniFFI, sin servicios de Google
   para el escáner QR.
7. **Transporte**: intercambiable (LAN, ADB reverse, Radmin VPN, Tailscale,
   WireGuard u otro túnel del usuario).
8. **Licencia**: MIT.

## 13. Primeras tareas para Copilot

1. Crear el scaffold del monorepo con crates Rust, extensión TypeScript y
   scripts de verificación.
2. Implementar el daemon mínimo con `/health`, identidad, TLS y WSS.
3. Implementar el emparejamiento QR y las ventanas registradas.
4. Implementar el bridge de hooks y probar un `preToolUse` de pregunta.
5. Implementar el SessionTracker mínimo y conectar la extensión.
6. Añadir el lector de transcripts como respaldo y sus fixtures.
7. Crear la app Android mínima con escáner QR y conexión.
8. Verificar con el Huawei conectado y documentar los resultados.

No avanzar a Fase 1b, 2, 3 o 4 sin pedirlo.
