# SpookLink — extensión de VS Code

Extensión fina en TypeScript que:

- arranca el daemon Rust local (`spooklinkd`) si está compilado;
- registra esta ventana y sus workspaces en el daemon;
- muestra el QR de emparejamiento único del equipo;
- publica el puerto 9040 con `adb reverse` y abre una web local en el teléfono;
- mantiene un long-poll autenticado para enfocar el panel de chat, responder
  preguntas del carrusel y aprobar o denegar herramientas cuando la app o el
  panel lateral lo piden;
- muestra un panel lateral (`SpookLink` en la barra de actividad) con el estado
  del motor, QR de emparejamiento, sesiones de Copilot, dispositivos, ADB y
  ajustes.

Comandos:

- `SpookLink: Abrir panel lateral`
- `SpookLink: Mostrar QR de emparejamiento`
- `SpookLink: Mostrar estado del motor`
- `SpookLink: Permitir en el firewall (LAN)`
- `SpookLink: Desactivar modo LAN`
- `SpookLink: Abrir 9040 en el movil`
- `SpookLink: Detener motor local`
- `SpookLink: Configurar hooks de Copilot`
- `SpookLink: Ver telefono`
- `SpookLink: Gestionar dispositivos`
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
binario) y registra la ventana. El comando de hooks copia `spooklink-hook` a
`~/.spooklink/bin` y escribe `~/.copilot/hooks/spooklink-dev.json` con el bridge
`spooklink-hook --event ...` sin tocar los hooks existentes del usuario; la
copia en `~/.spooklink/bin` mantiene la configuración válida tras actualizar la
extensión.

El modo LAN es opt-in: se activa al generar un QR y queda persistente mientras
`spooklink.lanAutoStart` esté en `true` (se desactiva con
`SpookLink: Desactivar modo LAN` o desde el panel). Con la LAN activa el daemon
mantiene `adb reverse tcp:17891` en los dispositivos ADB conectados y el QR
anuncia `127.0.0.1` primero si falta la regla de firewall de Windows
(`SpookLink LAN`), de modo que el emparejamiento funciona por Wi-Fi incluso con
la red en perfil Público. Para emparejar por Wi-Fi sin ADB, ejecuta
`SpookLink: Permitir en el firewall (LAN)` (pide UAC).

La extensión no contiene lógica de negocio: el motor vive en `crates/spooklink-daemon`.
