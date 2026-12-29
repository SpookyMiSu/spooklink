# SpookLink — extensión de VS Code

Extensión fina en TypeScript que:

- arranca el daemon Rust local (`spooklinkd`) si está compilado;
- registra esta ventana y sus workspaces en el daemon;
- muestra el QR de emparejamiento único del equipo;
- publica el puerto 9040 con `adb reverse` y abre una web local en el teléfono;
- mantiene un long-poll autenticado para enfocar el panel de chat cuando la app
  lo pide.

Comandos:

- `SpookLink: Mostrar QR de emparejamiento`
- `SpookLink: Mostrar estado del motor`
- `SpookLink: Abrir 9040 en el movil`
- `SpookLink: Detener motor local`
- `SpookLink: Configurar hooks de Copilot`
- `SpookLink: Ver telefono`
- `SpookLink: Espejo fluido (scrcpy)`
- `SpookLink: Detener espejo fluido`

La vista del teléfono muestra capturas cada ~650 ms (1,5 fps), permite elegir
entre varios dispositivos ADB, tocar la pantalla, deslizar en modo «Deslizar» y
volver con los botones Inicio y Atrás. No es un espejo de video fluido.

Para el espejo fluido real, la extensión lanza `scrcpy` (ventana externa) a
través del daemon. Requiere `scrcpy` en el `PATH` o configurado en
`spooklink.scrcpyPath`; en Windows se instala con
`winget install Genymobile.scrcpy`.

Al abrir VS Code la extensión arranca `spooklinkd` en loopback (si existe el
binario) y registra la ventana. El comando de hooks escribe
`~/.copilot/hooks/spooklink-dev.json` con el bridge `spooklink-hook --event ...`
sin tocar los hooks existentes del usuario.

La extensión no contiene lógica de negocio: el motor vive en `crates/spooklink-daemon`.
