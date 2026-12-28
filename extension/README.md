# SpookLink — extensión de VS Code

Extensión fina en TypeScript que:

- arranca el daemon Rust local (`spooklinkd`) si está compilado;
- registra esta ventana y sus workspaces en el daemon;
- muestra el QR de emparejamiento único del equipo;
- publica el puerto 9040 con `adb reverse` y abre una web local en el teléfono.

Comandos:

- `SpookLink: Mostrar QR de emparejamiento`
- `SpookLink: Mostrar estado del motor`
- `SpookLink: Abrir 9040 en el movil`
- `SpookLink: Detener motor local`

La extensión no contiene lógica de negocio: el motor vive en `crates/spooklink-daemon`.
