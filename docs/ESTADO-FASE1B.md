# Estado de la Fase 1b (2026-12-28)

## Entregado

### Motor ADB en el daemon

- `spooklink-daemon::adb`:
  - descubre dispositivos con `adb devices -l` y normaliza serial, estado,
    modelo y producto;
  - captura pantalla con `adb -s <serial> exec-out screencap -p` y valida la
    cabecera PNG;
  - envía gestos con `adb shell input` (tap, swipe, keyevent HOME y BACK).
- Validación estricta antes de construir cualquier comando:
  - serial con caracteres seguros y máximo 128;
  - coordenadas enteras entre 0 y 10000;
  - duración de deslizamiento entre 50 y 5000 ms;
  - el dispositivo debe existir y estar en estado `device`.
- Argumento opcional `--adb <ruta>` para el binario de ADB; la extensión pasa su
  configuración `spooklink.adbPath` al arrancar el daemon.

### Endpoints locales autenticados

- `GET /v1/adb/devices`
- `GET /v1/adb/screencap?serial=<serial>` (imagen PNG, `Cache-Control: no-store`)
- `POST /v1/adb/input`

Todos requieren el token local de la extensión y escuchan en loopback.

### Extensión VS Code

- Comando `SpookLink: Ver telefono` que abre un Webview propio.
- Selector de dispositivo si hay varios conectados.
- Capturas cada ~650 ms con control de solapamiento y latencia visible.
- Clic sobre la imagen traducido a coordenadas del dispositivo.
- Modo «Deslizar» para arrastrar sobre la pantalla.
- Botones «Actualizar», «Inicio» y «Atrás».
- CSP estricta con nonce; los datos de dispositivos se pintan con
  `textContent` y las coordenadas se sanean antes de enviarlas al daemon.

## Verificación realizada

- `cargo test --workspace` verde: 8 pruebas en el daemon (incluye parseo de
  `adb devices` y validación de tap, swipe, Inicio, Atrás, serial y
  coordenadas).
- `pnpm run typecheck`, `pnpm run build` y `pnpm run package` verdes.
- Prueba real con el Huawei:
  - `/v1/adb/devices` devolvió los dos transportes ADB conectados
    (`NAM_LX9`);
  - `/v1/adb/screencap` devolvió un PNG válido (~235 KB) en ~466 ms;
  - `/v1/adb/input` con serial malicioso devolvió 400;
  - `home` por el endpoint devolvió `{"ok":true}` y dejó el teléfono en el
    lanzador;
  - el panel de VS Code mostró la pantalla real, con latencia visible entre
    ~379 y ~824 ms.

## Límites conocidos

- El panel es un visor de estados por capturas (1 a 2 fps), no un espejo de
  video fluido; el acuse de las capturas depende de la latencia de ADB.
- El panel sigue abierto mientras VS Code esté abierto; si no hay dispositivos
  ADB muestra un aviso y permite actualizar.
- No se implementa zoom ni teclado de texto todavía; solo tap, swipe, Inicio y
  Atrás.
- La interacción del Webview se verificó con capturas reales y la lógica de
  mensajes; la automatización de clics de ratón sobre la UI de VS Code no fue
  fiable en este escritorio por la superposición de ventanas. Los gestos y
  botones comparten la misma ruta de endpoints ADB ya validada.
