# Estado de la Fase 3 (2026-12-28)

## Decisión del spike

Después de probar el espejo con `scrcpy` como ventana externa, la decisión es:

- **Espejo fluido oficial**: ventana externa de `scrcpy` lanzada por el daemon
  con el serial validado, `--no-audio`, `--stay-awake`, tamaño máximo
  configurable y título propio (`SpookLink - <serial>`).
- **Vista interna de VS Code**: se conserva `SpookLink: Ver telefono` (capturas
  a ~1,5 fps, clic y gestos) como visor ligero integrado para consultas rápidas.
- **Embebido de video en Webview**: queda aparcado. Alternativas evaluadas:
  - `ws-scrcpy`: requiere embarcar el servidor Java de scrcpy y reimplementar o
    adaptar su protocolo WebSocket; añade superficie de mantenimiento y un
    runtime Java dentro de la extensión.
  - `scrcpy --record`/`screenrecord` + WebCodecs: menor tasa de refresco y
    latencia que el espejo nativo; innecesario teniendo la ventana `scrcpy` con
    control completo de ratón y teclado.
  - V4L2: no existe en Windows.
- El espejo externo funciona sobre USB y ADB Wi-Fi y no depende de la nube.

## Entregado

### Daemon

- Módulo `spooklink-daemon::scrcpy`:
  - resuelve `scrcpy` desde `--scrcpy <ruta>` o el `PATH`;
  - valida el serial con las mismas reglas que el motor ADB y exige que el
    dispositivo exista en estado `device`;
  - lanza `scrcpy` desacoplado (`CREATE_NO_WINDOW` en Windows) con título
    `SpookLink - <serial>`;
  - mantiene la sesión activa y termina el proceso al detener o al apagar el
    daemon.
- Endpoints locales autenticados:
  - `GET /v1/scrcpy/status` → disponibilidad, ruta, ejecución, serial, título y
    PID.
  - `POST /v1/scrcpy/start` → `{ serial, maxSize?, stayAwake? }`; si ya había un
    espejo abierto, lo cierra antes de abrir el nuevo.
  - `POST /v1/scrcpy/stop` → detiene la ventana activa.
- `maxSize` se limita a 320–4096 (por defecto 1024).

### Extensión VS Code

- Nueva configuración `spooklink.scrcpyPath`.
- Comandos:
  - `SpookLink: Espejo fluido (scrcpy)`: comprueba disponibilidad, lista
    dispositivos ADB en estado `device`, pide cuál usar si hay varios y lanza la
    ventana externa. Si `scrcpy` no está instalado, sugiere
    `winget install Genymobile.scrcpy` y ofrece abrir los ajustes.
  - `SpookLink: Detener espejo fluido`: cierra la ventana activa.
- La extensión pasa `spooklink.scrcpyPath` al daemon al arrancarlo.

## Verificación realizada

- `cargo test --workspace` verde: 10 pruebas del daemon (incluidas PRUEBAS de
  validación de serial, tope de `maxSize` y rechazo de seriales inválidos).
- `pnpm run typecheck`, `pnpm run build` y `pnpm run package` verdes; VSIX
  reinstalado en VS Code.
- Prueba real con el Huawei (`2ASVB22118003492`, USB):
  - `GET /v1/scrcpy/status` inicial: `available: true`, `running: false`;
  - `POST /v1/scrcpy/start` con `maxSize: 1024` devolvió
    `{ "serial": "...", "title": "SpookLink - 2ASVB22118003492", "pid": 11420,
    "maxSize": 1024 }`;
  - la ventana `SpookLink - 2ASVB22118003492` apareció con la pantalla real del
    teléfono en vivo (app de SpookLink visible en la captura de escritorio);
  - `GET /v1/scrcpy/status` pasó a `running: true` con serial, título y PID;
  - `POST /v1/scrcpy/stop` devolvió `{"ok":true}`, el estado volvió a
    `running: false` y no quedó proceso `scrcpy` vivo.

## Límites conocidos

- El espejo fluido es una ventana externa de `scrcpy`; no está embebido dentro
  de VS Code.
- Requiere `scrcpy` instalado en el PC (documentado en README).
- La ventana de `scrcpy` no se controla desde la app Android; el control es
  ratón/teclado en el PC.
- No se añadió todavía grabación de video ni selección de encuadre/radio de
  audio.
