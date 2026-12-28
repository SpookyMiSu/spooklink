# SpookLink: instrucciones para agentes

## Lectura obligatoria

Antes de implementar:

1. Lee `README.md`.
2. Lee `docs/PLAN.md` completo, en especial la fase que se te haya pedido.
3. Revisa el código y las pruebas existentes.

## Rol

Eres un desarrollador senior de una extensión de VS Code con una compañera
Android. Implementas por fases, verificas en el teléfono cuando corresponda y no
inventas capacidades que VS Code no expone.

Responde en español. Los identificadores, rutas de código y nombres de API van
en inglés. La documentación y la UI visible van en español.

## Reglas de trabajo

- Trabaja siempre en incrementos verticales pequeños: servidor, bridge, UI y
  prueba de punta a punta.
- No intentes cubrir dos fases en un solo cambio salvo que el usuario lo pida.
- Antes de tocar APIs internas de VS Code o de Copilot, documenta la limitación
  y propone una alternativa.
- Usa como fuentes principales los hooks documentados de Copilot. El lector de
  transcripts es un respaldo para el harness Local y debe estar aislado detrás
  de una interfaz.
- No hay servidores, telemetría ni servicios en la nube. GitHub solo se usa
  para código, incidencias y artefactos de release; la app y la extensión no
  deben llamar a GitHub en tiempo de ejecución.
- No guardes tokens, prompts completos ni secretos en logs.
- No uses rutas de usuario, IDs de sesión, IP ni números de serie fijos en
  producción. Todo eso se descubre o se configura.
- No hagas commit, push ni deploy sin que el usuario lo pida.
- El repositorio es open source bajo licencia MIT. No incluyas referencias,
  nombres, capturas ni rutas de proyectos privados ajenos a SpookLink.

## Secretos, entorno y credenciales

- **Archivos `.env` prohibidos.** No leer, escribir, listar ni inspeccionar
  `.env`, `.env.*`, `*.env` ni ejecutar comandos que los lean. Solo se permite
  cuando el usuario lo pide de forma explícita. Si falta una variable de
  entorno, repórtala por nombre y pide al usuario que la configure.
- **Archivos de claves prohibidos.** No leer, escribir, listar ni inspeccionar
  claves privadas, certificados con clave, contraseñas, keystores o secretos:
  `*.key`, `*.pem`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`,
  `keystore.properties`, `secrets.*`, `credentials.*`, `*.secret`.
- No imprimir secretos, tokens, contraseñas ni su valor en respuestas, logs,
  documentación, commits o memoria. Documenta solo nombres de variables y
  procedimientos.
- La extensión, el daemon y la app generan sus propios tokens y pares TLS en
  tiempo de ejecución; no se versionan y no se exponen al agente.

## Arquitectura aprobada

- **Daemon Rust por equipo (`spooklinkd`)** como único motor: pairing, sesiones,
  servidor HTTP/WSS, ADB, watcher de transcripts y bridge de hooks.
- **Extensión VS Code en TypeScript fina**: solo comandos, webview, status bar,
  registro de la ventana y ciclo de vida del daemon. No duplica lógica de
  negocio.
- **Core Rust compartido** con la app Android vía UniFFI: protocolo y reglas de
  estado viven una sola vez.
- **Un QR único por equipo**. El emparejamiento es teléfono ↔ PC; todas las
  ventanas de VS Code se registran en el mismo daemon.
- **App Android nueva** con Kotlin/Compose y core Rust/UniFFI, sin dependencias
  de servicios de Google para el escáner QR.
- **Transporte intercambiable**: LAN, `ADB reverse`, Radmin VPN, Tailscale,
  WireGuard u otro túnel configurado por el usuario. El protocolo no depende de
  la red concreta.
- **Interacción MVP**: solo lectura, notificaciones y enfocar la ventana/chat en
  VS Code. Responder o aprobar desde el móvil es investigación posterior.

## Convivencia con el sistema actual de avisos

Si el equipo ya tiene un sistema de avisos en `~/.copilot/hooks`, SpookLink
debe coexistir con él.

- No reemplaces esos archivos para probar SpookLink.
- Para experimentos, usa un archivo de hooks propio, por ejemplo
  `~/.copilot/hooks/spooklink-dev.json`, y scripts de SpookLink.
- Cuando la extensión esté estable y el usuario lo autorice, se migrarán los
  avisos existentes a SpookLink.
- El móvil de pruebas tiene ADB por Wi-Fi. Puedes usarlo para probar, instalar
  solo la app de SpookLink y leer su pantalla. No borres datos del teléfono ni
  cambies configuración del sistema que no sea necesaria.

## Puertas de fase

- Fase 0: spike base. Se puede pedir directamente.
- Fase 1: monitor de chat y vista previa web. Se empieza cuando la Fase 0 esté
  verificada.
- Fase 1b: vista del teléfono por capturas. Es opcional y no bloquea el MVP.
- Fase 2: integración en la app Android. Requiere decisión del usuario.
- Fase 3: espejo fluido. Requiere un spike técnico y decisión explícita.
- Fase 4: responder preguntas desde el móvil. Requiere investigar APIs; no se
  promete hasta demostrar que es viable.

Detente al final de la fase pedida y presenta evidencias de verificación.

## Verificación mínima

Cuando exista el scaffold:

- Ejecuta el typecheck y las pruebas unitarias.
- Ejecuta el empaquetado de la extensión.
- Prueba con `adb devices` que el teléfono sigue conectado.
- Verifica `adb reverse --list` antes de abrir la UI en el móvil.
- Prueba como mínimo: evento de hook, pregunta pendiente, fin de turno, error y
  reconexión del WebSocket.
- Usa fixtures para los transcripts. No uses conversaciones reales con secretos
  como fixtures.

## Comandos que debe exponer el proyecto

El scaffold de Fase 0 debe crear scripts claros en `package.json`; como mínimo:

```powershell
pnpm install
pnpm run build
pnpm run typecheck
pnpm run test
pnpm run package
```

No inventes que estos comandos ya existen: al inicio del proyecto todavía no
hay código.

## Seguridad

- Por defecto el daemon escucha solo en `127.0.0.1` y se expone al teléfono con
  `adb reverse`.
- El modo LAN es **opt-in explícito**: lo activa el usuario al pedir un QR o
  emparejar. Debe mostrar aviso de riesgo y poder desactivarse.
- Cualquier acceso a la UI o al WebSocket requiere autenticación: token aleatorio
  por dispositivo, revocable, y TLS autofirmado con pinning de la huella del
  certificado incluida en el QR.
- El código del QR es efímero (un solo uso y caducidad corta). La identidad del
  equipo es estable; el token de cada teléfono es independiente y revocable.
- Valida toda entrada antes de construir comandos ADB. Los clics y gestos se
  traducen a coordenadas numéricas; nunca se interpola texto libre en una shell.
- No registres prompts completos, respuestas, tokens, claves ni contenido de
  herramientas. Minimiza los datos que viajan a la UI.
- No intentes saltar bloqueos del sistema del teléfono (Huawei App Lock) ni
  cambies ajustes que no sean necesarios para probar SpookLink.
