import * as cp from "node:child_process";
import { randomUUID } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { promisify } from "node:util";
import * as vscode from "vscode";
import QRCode from "qrcode";
import {
  ensureDaemon,
  getHealth,
  resolveAdbBinary,
  resolveHookBinary,
  stopDaemonByRuntime,
} from "./daemon";
import { executeAction, reportAction } from "./actions";
import { ensureFirewallRule } from "./firewall";
import { showPhone } from "./phone";
import { pollAction, readRuntime, requestLocal } from "./runtime";
import { SpookLinkSidebarProvider } from "./sidebar";

const execFile = promisify(cp.execFile);

interface PairingStartResponse {
  uri: string;
  hosts: string[];
  port: number;
  fingerprint: string;
  expiresAt: number;
}

interface DeviceSummary {
  deviceId: string;
  name: string;
}

interface AdbDevice {
  serial: string;
  state: string;
  model?: string | null;
  product?: string | null;
}

interface ScrcpyStatus {
  available: boolean;
  path?: string | null;
  running: boolean;
  serial?: string | null;
  title?: string | null;
  pid?: number | null;
}

interface ScrcpyStartResponse {
  serial: string;
  title: string;
  pid: number;
  maxSize: number;
}

const instanceId = randomUUID();

export function activate(context: vscode.ExtensionContext): void {
  const statusBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 100);
  statusBar.text = "$(plug) SpookLink";
  statusBar.tooltip = "Mostrar estado del motor SpookLink";
  statusBar.command = "spooklink.showStatus";
  statusBar.show();
  context.subscriptions.push(statusBar);

  context.subscriptions.push(
    vscode.commands.registerCommand("spooklink.showQr", () => showQr(context)),
    vscode.commands.registerCommand("spooklink.showStatus", () => showStatus()),
    vscode.commands.registerCommand("spooklink.openWeb9040", () => openWeb9040()),
    vscode.commands.registerCommand("spooklink.stopDaemon", () => stopDaemon()),
    vscode.commands.registerCommand("spooklink.installHooks", () => installHooks(context)),
    vscode.commands.registerCommand("spooklink.showPhone", () => showPhone(context)),
    vscode.commands.registerCommand("spooklink.manageDevices", () => manageDevices()),
    vscode.commands.registerCommand("spooklink.showMirror", () => showMirror()),
    vscode.commands.registerCommand("spooklink.stopMirror", () => stopMirror()),
    vscode.commands.registerCommand("spooklink.openSidebar", () =>
      vscode.commands.executeCommand("workbench.view.extension.spooklink"),
    ),
    vscode.commands.registerCommand("spooklink.allowFirewall", () => allowFirewall()),
    vscode.commands.registerCommand("spooklink.disableLan", () => disableLan()),
  );

  context.subscriptions.push(
    vscode.window.registerWebviewViewProvider(
      "spooklink.sidebar",
      new SpookLinkSidebarProvider(context),
      { webviewOptions: { retainContextWhenHidden: true } },
    ),
  );

  void activateEngine(context);
  const timer = setInterval(() => {
    void sendHeartbeatIfRunning();
  }, 5_000);
  context.subscriptions.push({ dispose: () => clearInterval(timer) });
  context.subscriptions.push(
    vscode.window.onDidChangeWindowState((state) => {
      if (state.focused) {
        void sendHeartbeatIfRunning();
      }
    }),
  );
  const actionState = { active: true };
  void actionLoop(actionState);
  context.subscriptions.push({
    dispose: () => {
      actionState.active = false;
    },
  });
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function actionLoop(state: { active: boolean }): Promise<void> {
  while (state.active) {
    const runtime = readRuntime();
    if (!runtime) {
      await wait(2_000);
      continue;
    }
    const health = await getHealth();
    if (!health) {
      await wait(2_000);
      continue;
    }
    try {
      const action = await pollAction(instanceId, runtime.localToken);
      if (action) {
        const result = await executeAction(action);
        await reportAction(action.kind, action.sessionId, result);
      }
    } catch {
      await wait(2_000);
    }
  }
}

async function activateEngine(context: vscode.ExtensionContext): Promise<void> {
  const config = vscode.workspace.getConfiguration("spooklink");
  const autostart = config.get<boolean>("autostart", true);
  const lanAutoStart = config.get<boolean>("lanAutoStart", false);
  if (autostart) {
    try {
      await ensureDaemon(context.extensionPath, { lan: lanAutoStart });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      console.warn(`SpookLink: no se pudo arrancar el motor: ${message}`);
    }
  }
  await registerWindowIfRunning();
}

/// Copia el hook a `~/.spooklink/bin` para que la configuracion de hooks no
/// dependa de la carpeta versionada de la extension (que cambia al actualizar).
function stableHookBinary(source: string): string {
  const name = process.platform === "win32" ? "spooklink-hook.exe" : "spooklink-hook";
  const targetDir = path.join(os.homedir(), ".spooklink", "bin");
  const target = path.join(targetDir, name);
  try {
    const sourceSize = fs.statSync(source).size;
    const currentSize = fs.existsSync(target) ? fs.statSync(target).size : -1;
    if (currentSize !== sourceSize) {
      fs.mkdirSync(targetDir, { recursive: true });
      fs.copyFileSync(source, target);
    }
    return target;
  } catch {
    return source;
  }
}

async function allowFirewall(): Promise<void> {
  const result = await ensureFirewallRule();
  if (result.ok) {
    void vscode.window.showInformationMessage(`SpookLink: ${result.message}`);
  } else {
    void vscode.window.showErrorMessage(`SpookLink: ${result.message}`);
  }
}

async function disableLan(): Promise<void> {
  await vscode.workspace
    .getConfiguration("spooklink")
    .update("lanAutoStart", false, vscode.ConfigurationTarget.Global);
  const runtime = readRuntime();
  const health = runtime ? await getHealth() : undefined;
  if (runtime && health?.lan) {
    stopDaemonByRuntime(runtime);
    void vscode.window.showInformationMessage(
      "SpookLink: modo LAN desactivado y motor detenido. Genera un QR para volver a activarlo.",
    );
    return;
  }
  void vscode.window.showInformationMessage("SpookLink: modo LAN desactivado.");
}

async function installHooks(context: vscode.ExtensionContext): Promise<void> {
  const resolved = resolveHookBinary(context.extensionPath);
  if (!resolved) {
    void vscode.window.showErrorMessage(
      'SpookLink: no se encontro "spooklink-hook". Compila con "cargo build --workspace" o configura spooklink.hookPath.',
    );
    return;
  }
  const hookBinary = stableHookBinary(resolved);

  const hooksDir = path.join(os.homedir(), ".copilot", "hooks");
  const hookFile = path.join(hooksDir, "spooklink-dev.json");
  const executable = hookBinary.includes(" ") ? `"${hookBinary}"` : hookBinary;
  const hookEntry = (eventName: string) => [
    {
      type: "command",
      command: `${executable} --event ${eventName}`,
      timeoutSec: 10,
    },
  ];
  const config = {
    version: 1,
    hooks: {
      sessionStart: hookEntry("sessionStart"),
      userPromptSubmitted: hookEntry("userPromptSubmitted"),
      preToolUse: hookEntry("preToolUse"),
      postToolUse: hookEntry("postToolUse"),
      agentStop: hookEntry("agentStop"),
      errorOccurred: hookEntry("errorOccurred"),
      notification: hookEntry("notification"),
    },
  };

  try {
    fs.mkdirSync(hooksDir, { recursive: true });
    fs.writeFileSync(hookFile, `${JSON.stringify(config, null, 2)}\n`, "utf8");
    void vscode.window.showInformationMessage(
      `SpookLink: hooks configurados en ${hookFile}. Las sesiones nuevas de Copilot enviaran eventos al motor.`,
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudieron escribir los hooks: ${message}`);
  }
}

export async function deactivate(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    return;
  }
  try {
    await requestLocal(
      "POST",
      "/v1/windows/unregister",
      windowRegistration(),
      runtime.localToken,
    );
  } catch {
    // La ventana puede cerrarse sin motor disponible.
  }
}

async function showQr(context: vscode.ExtensionContext): Promise<void> {
  const confirmation = await vscode.window.showWarningMessage(
    "Activar el modo LAN expone el motor de SpookLink en la red local con TLS y token de emparejamiento. Continuar?",
    { modal: true },
    "Continuar",
  );
  if (confirmation !== "Continuar") {
    return;
  }

  try {
    const runtime = await ensureDaemon(context.extensionPath, { lan: true });
    await vscode.workspace
      .getConfiguration("spooklink")
      .update("lanAutoStart", true, vscode.ConfigurationTarget.Global);
    const pairing = await requestLocal<PairingStartResponse>(
      "POST",
      "/v1/pairing/start",
      {},
      runtime.localToken,
    );
    const svg = await QRCode.toString(pairing.uri, {
      type: "svg",
      margin: 1,
      width: 360,
    });

    const panel = vscode.window.createWebviewPanel(
      "spooklinkPairing",
      "SpookLink - Emparejar telefono",
      vscode.ViewColumn.Active,
      { enableScripts: false },
    );
    const expires = new Date(pairing.expiresAt * 1000).toLocaleTimeString();
    panel.webview.html = pairingHtml(pairing, svg, expires);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: ${message}`);
  }
}

async function showStatus(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    void vscode.window.showInformationMessage("SpookLink: motor detenido.");
    return;
  }
  const health = await getHealth();
  if (!health) {
    void vscode.window.showWarningMessage(
      "SpookLink: archivo de ejecucion presente, pero el motor no responde.",
    );
    return;
  }
  void vscode.window.showInformationMessage(
    `SpookLink: equipo ${health.equipmentId.slice(0, 8)}, protocolo v${health.protocol}, local ${health.localPort}, LAN ${health.lan ? `activo (${health.lanPort})` : "desactivado"}.`,
  );
}

async function openWeb9040(): Promise<void> {
  const adb = adbBinary();
  try {
    await execFile(adb, ["reverse", "tcp:9040", "tcp:9040"], { windowsHide: true });
    await execFile(
      adb,
      [
        "shell",
        "am",
        "start",
        "-a",
        "android.intent.action.VIEW",
        "-d",
        "http://127.0.0.1:9040",
      ],
      { windowsHide: true },
    );
    void vscode.window.showInformationMessage(
      "SpookLink: 9040 publicado con adb reverse. Si el telefono bloquea el navegador, desbloquearlo o usar la app de SpookLink.",
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudo abrir 9040: ${message}`);
  }
}

async function showMirror(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    void vscode.window.showInformationMessage("SpookLink: el motor no esta iniciado.");
    return;
  }

  let status: ScrcpyStatus;
  try {
    status = await requestLocal<ScrcpyStatus>(
      "GET",
      "/v1/scrcpy/status",
      undefined,
      runtime.localToken,
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudo consultar scrcpy: ${message}`);
    return;
  }

  if (!status.available) {
    const action = await vscode.window.showWarningMessage(
      'SpookLink: no se encontro "scrcpy". Instalalo con "winget install Genymobile.scrcpy" o configura spooklink.scrcpyPath.',
      "Abrir ajustes",
    );
    if (action === "Abrir ajustes") {
      void vscode.commands.executeCommand("workbench.action.openSettings", "spooklink.scrcpyPath");
    }
    return;
  }

  let devices: AdbDevice[] = [];
  try {
    const all = await requestLocal<AdbDevice[]>(
      "GET",
      "/v1/adb/devices",
      undefined,
      runtime.localToken,
    );
    devices = all.filter((device) => device.state === "device");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudieron listar dispositivos: ${message}`);
    return;
  }

  if (devices.length === 0) {
    void vscode.window.showWarningMessage(
      "SpookLink: no hay dispositivos Android conectados por ADB.",
    );
    return;
  }

  let serial = devices[0].serial;
  if (devices.length > 1) {
    const picked = await vscode.window.showQuickPick(
      devices.map((device) => ({
        label: device.model || device.product || device.serial,
        description: device.serial,
        serial: device.serial,
      })),
      { placeHolder: "Elige el dispositivo para el espejo fluido" },
    );
    if (!picked) {
      return;
    }
    serial = picked.serial;
  }

  try {
    const started = await requestLocal<ScrcpyStartResponse>(
      "POST",
      "/v1/scrcpy/start",
      { serial, maxSize: 1024 },
      runtime.localToken,
    );
    void vscode.window.showInformationMessage(
      `SpookLink: espejo fluido iniciado en ventana externa "${started.title}" (PID ${started.pid}).`,
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudo iniciar el espejo: ${message}`);
  }
}

async function stopMirror(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    void vscode.window.showInformationMessage("SpookLink: el motor no esta iniciado.");
    return;
  }
  try {
    await requestLocal("POST", "/v1/scrcpy/stop", {}, runtime.localToken);
    void vscode.window.showInformationMessage("SpookLink: espejo fluido detenido.");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudo detener el espejo: ${message}`);
  }
}

async function manageDevices(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    void vscode.window.showInformationMessage("SpookLink: el motor no esta iniciado.");
    return;
  }
  let devices: DeviceSummary[] = [];
  try {
    devices = await requestLocal<DeviceSummary[]>(
      "GET",
      "/v1/devices",
      undefined,
      runtime.localToken,
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudieron listar los dispositivos: ${message}`);
    return;
  }

  if (devices.length === 0) {
    void vscode.window.showInformationMessage("SpookLink: no hay dispositivos emparejados.");
    return;
  }

  const picked = await vscode.window.showQuickPick(
    devices.map((device) => ({
      label: device.name || "Telefono",
      description: device.deviceId,
      deviceId: device.deviceId,
    })),
    { placeHolder: "Elige un dispositivo para revocar su acceso" },
  );
  if (!picked) {
    return;
  }
  const confirm = await vscode.window.showWarningMessage(
    `Revocar el acceso de "${picked.label}"? Dejara de poder conectarse hasta emparejarlo de nuevo.`,
    { modal: true },
    "Revocar",
  );
  if (confirm !== "Revocar") {
    return;
  }
  try {
    await requestLocal(
      "POST",
      "/v1/devices/revoke",
      { deviceId: picked.deviceId },
      runtime.localToken,
    );
    void vscode.window.showInformationMessage(
      `SpookLink: acceso revocado para ${picked.label}.`,
    );
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: no se pudo revocar: ${message}`);
  }
}

async function stopDaemon(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    void vscode.window.showInformationMessage("SpookLink: el motor ya esta detenido.");
    return;
  }
  stopDaemonByRuntime(runtime);
  void vscode.window.showInformationMessage("SpookLink: motor detenido.");
}

async function registerWindowIfRunning(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    return;
  }
  try {
    const health = await getHealth();
    if (!health) {
      return;
    }
    await requestLocal(
      "POST",
      "/v1/windows/register",
      windowRegistration(),
      runtime.localToken,
    );
  } catch {
    // El motor puede no estar listo al abrir la ventana.
  }
}

async function sendHeartbeatIfRunning(): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    return;
  }
  try {
    await requestLocal(
      "POST",
      "/v1/windows/heartbeat",
      windowRegistration(),
      runtime.localToken,
    );
  } catch {
    // Latido optimista; no molesta al usuario.
  }
}

function windowRegistration(): {
  windowId: string;
  workspaceName: string;
  workspaces: string[];
  pid: number;
  focused: boolean;
} {
  const workspaces = (vscode.workspace.workspaceFolders ?? []).map((folder) => folder.uri.fsPath);
  const workspaceFile = vscode.workspace.workspaceFile;
  const workspaceName = workspaceFile
    ? path.basename(workspaceFile.fsPath).replace(/\.code-workspace$/i, "")
    : (vscode.workspace.workspaceFolders?.[0]?.name ?? vscode.workspace.name ?? "Sin proyecto");
  return {
    windowId: instanceId,
    workspaceName,
    workspaces,
    pid: process.pid,
    focused: vscode.window.state.focused,
  };
}

function adbBinary(): string {
  return resolveAdbBinary();
}

function pairingHtml(pairing: PairingStartResponse, svg: string, expires: string): string {
  const hosts = pairing.hosts.join(", ");
  return `<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline';">
<title>SpookLink</title>
<style>
  body { font-family: system-ui, sans-serif; padding: 24px; color: var(--vscode-foreground); }
  .card { max-width: 520px; margin: 0 auto; border: 1px solid var(--vscode-panel-border); border-radius: 12px; padding: 24px; background: var(--vscode-editor-background); }
  h1 { font-size: 20px; margin: 0 0 8px; }
  p { line-height: 1.5; margin: 8px 0; }
  .qr { display: flex; justify-content: center; padding: 16px; background: #ffffff; border-radius: 10px; margin: 16px 0; }
  code { word-break: break-all; font-size: 12px; }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 6px 12px; font-size: 13px; }
  dt { color: var(--vscode-descriptionForeground); }
</style>
</head>
<body>
  <div class="card">
    <h1>Emparejar telefono</h1>
    <p>Escanea este codigo desde la app de SpookLink. El codigo es de un solo uso y vence a las ${expires}.</p>
    <div class="qr">${svg}</div>
    <dl>
      <dt>Equipo</dt><dd><code>${escapeHtml(pairing.uri.split("pc=")[1]?.split("&")[0] ?? "")}</code></dd>
      <dt>Hosts</dt><dd><code>${escapeHtml(hosts)}</code></dd>
      <dt>Puerto</dt><dd><code>${pairing.port}</code></dd>
      <dt>Huella TLS</dt><dd><code>${escapeHtml(pairing.fingerprint)}</code></dd>
    </dl>
    <p><code>${escapeHtml(pairing.uri)}</code></p>
  </div>
</body>
</html>`;
}

function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}
