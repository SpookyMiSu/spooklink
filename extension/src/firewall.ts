import * as cp from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

export const FIREWALL_RULE_NAME = "SpookLink LAN";
export const FIREWALL_PORTS = "17890-17891";

export interface FirewallState {
  supported: boolean;
  rulePresent: boolean;
}

export interface FirewallEnsureResult {
  ok: boolean;
  message: string;
}

/**
 * Lee si existe la regla de firewall de SpookLink. `netsh` devuelve codigo 0
 * solo cuando encuentra la regla, y se puede consultar sin privilegios.
 */
export function readFirewallState(): FirewallState {
  if (process.platform !== "win32") {
    return { supported: false, rulePresent: true };
  }
  try {
    cp.execFileSync(
      "netsh",
      ["advfirewall", "firewall", "show", "rule", `name=${FIREWALL_RULE_NAME}`],
      { stdio: "ignore", windowsHide: true, timeout: 8_000 },
    );
    return { supported: true, rulePresent: true };
  } catch {
    return { supported: true, rulePresent: false };
  }
}

/**
 * Crea la regla de firewall en Windows pidiendo elevacion por UAC. El usuario
 * debe aceptar el aviso de permisos de administrador.
 */
export function ensureFirewallRule(): Promise<FirewallEnsureResult> {
  if (process.platform !== "win32") {
    return Promise.resolve({
      ok: true,
      message: "No hace falta una regla de firewall en este sistema.",
    });
  }
  if (readFirewallState().rulePresent) {
    return Promise.resolve({
      ok: true,
      message: "La regla de firewall de SpookLink ya existe.",
    });
  }

  const script = [
    "$ErrorActionPreference = 'Stop'",
    "try {",
    "  $arguments = @(",
    "    'advfirewall', 'firewall', 'add', 'rule',",
    `    'name=${FIREWALL_RULE_NAME}',`,
    "    'dir=in', 'action=allow', 'protocol=TCP',",
    `    'localport=${FIREWALL_PORTS}',`,
    "    'profile=private,public'",
    "  )",
    "  $process = Start-Process -FilePath 'netsh.exe' -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList $arguments",
    "  exit $process.ExitCode",
    "} catch {",
    "  exit 2",
    "}",
    "",
  ].join("\r\n");
  const scriptPath = path.join(os.tmpdir(), `spooklink-firewall-${process.pid}-${Date.now()}.ps1`);
  try {
    fs.writeFileSync(scriptPath, script, "utf8");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return Promise.resolve({ ok: false, message: `No se pudo preparar el script: ${message}` });
  }

  return new Promise((resolve) => {
    cp.execFile(
      "powershell.exe",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", scriptPath],
      { windowsHide: true, timeout: 120_000 },
      (error) => {
        try {
          fs.rmSync(scriptPath, { force: true });
        } catch {
          // El archivo temporal se limpia en el siguiente intento o por el sistema.
        }
        if (readFirewallState().rulePresent) {
          resolve({
            ok: true,
            message:
              "Regla de firewall creada (puertos 17890-17891). Ya puedes generar el QR y emparejar por Wi-Fi.",
          });
          return;
        }
        if (error) {
          const code = (error as { code?: string | number }).code;
          if (code === 2 || code === "2") {
            resolve({
              ok: false,
              message:
                "Se cancelo el aviso de permisos de administrador (UAC); la regla no se creo.",
            });
            return;
          }
          const detail = error.message || String(error);
          resolve({
            ok: false,
            message: `No se pudo crear la regla de firewall: ${detail}. Ejecuta como administrador: New-NetFirewallRule -DisplayName "${FIREWALL_RULE_NAME}" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 17890,17891 -Profile Private,Public`,
          });
          return;
        }
        resolve({
          ok: false,
          message: `La regla no se creo. Ejecuta como administrador: New-NetFirewallRule -DisplayName "${FIREWALL_RULE_NAME}" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 17890,17891 -Profile Private,Public`,
        });
      },
    );
  });
}
