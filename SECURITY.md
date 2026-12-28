# Seguridad de SpookLink

SpookLink conecta VS Code con un teléfono Android en una red controlada por el
usuario. No usa nube, telemetría ni servicios de SpookLink.

## Modelo de seguridad

- El daemon escucha en `127.0.0.1` por defecto. El modo LAN es opt-in explícito
  y se activa desde la extensión con aviso de riesgo.
- El emparejamiento usa un QR único por equipo con:
  - identidad estable del equipo;
  - una o varias direcciones alcanzables (LAN, Radmin VPN, Tailscale, etc.);
  - puerto;
  - huella SHA-256 del certificado TLS autofirmado;
  - código efímero de un solo uso y caducidad corta.
- La app valida la huella del certificado (pinning) antes de enviar el token.
- Cada teléfono recibe un token aleatorio revocable. El daemon guarda solo su
  hash. El teléfono lo guarda en Keystore.
- Las conexiones WebSocket y HTTP de la API requieren autenticación.
- Los logs no deben contener prompts completos, respuestas, tokens, claves ni
  contenido de herramientas.

## Transportes

El protocolo es independiente de la red. Funcionan LAN, `adb reverse`, Radmin
VPN, Tailscale, WireGuard u otro túnel configurado por el usuario. La seguridad
la aportan TLS con pinning y los tokens, no la red concreta.

## Reportar una vulnerabilidad

No publiques detalles explotables en una incidencia pública. Usa el canal
privado de seguridad del repositorio en GitHub (Security Advisories) e incluye
pasos de reproducción, versión y alcance.

## Archivos sensibles

- Nunca se versionan `.env`, `.env.*`, `*.env`, claves privadas, certificados
  con clave, keystores ni secretos.
- Los pares TLS, tokens y archivos de ejecución los genera el daemon en tiempo
  de ejecución y quedan fuera del repositorio.
