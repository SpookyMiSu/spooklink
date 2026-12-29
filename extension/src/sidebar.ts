import { randomBytes } from "node:crypto";
import * as vscode from "vscode";
import QRCode from "qrcode";
import { answerQuestion, approvalDecision, focusChat, reportAction } from "./actions";
import { ensureDaemon, getHealth, stopDaemonByRuntime } from "./daemon";
import { ensureFirewallRule } from "./firewall";
import { readRuntime, requestLocal } from "./runtime";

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

interface PendingQuestion {
  id: string;
  header: string;
  question: string;
  options: string[];
  multiSelect: boolean;
  allowFreeformInput: boolean;
}

interface PendingAction {
  kind: string;
  tool: string;
  title: string;
  questions: PendingQuestion[];
  requestId?: string | null;
  answerable?: boolean;
}

interface SessionView {
  sessionId: string;
  project: string;
  title?: string | null;
  windowId?: string | null;
  status: string;
  tool?: string | null;
  startedAt: string;
  lastActivityAt: string;
  pendingAction?: PendingAction | null;
}

interface ScrcpyStatus {
  available: boolean;
  running: boolean;
  serial?: string | null;
}

interface SettingsValues {
  autostart: boolean;
  lanAutoStart: boolean;
  daemonPath: string;
  adbPath: string;
  hookPath: string;
  scrcpyPath: string;
}

const POLL_INTERVAL_MS = 2_000;

function asRecord(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
}

function asString(value: unknown): string | undefined {
  return typeof value === "string" && value.trim().length > 0 ? value : undefined;
}

function readSettings(): SettingsValues {
  const config = vscode.workspace.getConfiguration("spooklink");
  return {
    autostart: config.get<boolean>("autostart", true),
    lanAutoStart: config.get<boolean>("lanAutoStart", false),
    daemonPath: config.get<string>("daemonPath", ""),
    adbPath: config.get<string>("adbPath", ""),
    hookPath: config.get<string>("hookPath", ""),
    scrcpyPath: config.get<string>("scrcpyPath", ""),
  };
}

async function writeSettings(values: unknown): Promise<SettingsValues> {
  const source = asRecord(values);
  const config = vscode.workspace.getConfiguration("spooklink");
  const target = vscode.ConfigurationTarget.Global;
  if (typeof source.autostart === "boolean") {
    await config.update("autostart", source.autostart, target);
  }
  if (typeof source.lanAutoStart === "boolean") {
    await config.update("lanAutoStart", source.lanAutoStart, target);
  }
  for (const key of ["daemonPath", "adbPath", "hookPath", "scrcpyPath"] as const) {
    if (typeof source[key] === "string") {
      await config.update(key, (source[key] as string).trim(), target);
    }
  }
  return readSettings();
}

export class SpookLinkSidebarProvider implements vscode.WebviewViewProvider {
  private view: vscode.WebviewView | undefined;
  private timer: NodeJS.Timeout | undefined;
  private lastQr:
    | { svg: string; uri: string; hosts: string[]; port: number; expiresAt: number; fingerprint: string }
    | undefined;

  constructor(private readonly context: vscode.ExtensionContext) {}

  resolveWebviewView(view: vscode.WebviewView): void {
    this.view = view;
    view.webview.options = { enableScripts: true };
    view.webview.html = this.renderHtml(view.webview);

    view.webview.onDidReceiveMessage((raw: unknown) => {
      void this.handleMessage(asRecord(raw));
    });
    view.onDidChangeVisibility(() => {
      if (view.visible) {
        this.startPolling();
        void this.pushState();
      } else {
        this.stopPolling();
      }
    });
    view.onDidDispose(() => {
      this.stopPolling();
      this.view = undefined;
    });
    this.startPolling();
  }

  private post(payload: unknown): void {
    if (this.view) {
      void this.view.webview.postMessage(payload);
    }
  }

  private startPolling(): void {
    if (this.timer) {
      return;
    }
    this.timer = setInterval(() => {
      if (this.view?.visible) {
        void this.pushState();
      }
    }, POLL_INTERVAL_MS);
  }

  private stopPolling(): void {
    if (this.timer) {
      clearInterval(this.timer);
      this.timer = undefined;
    }
  }

  private async handleMessage(message: Record<string, unknown>): Promise<void> {
    const type = asString(message.type);
    switch (type) {
      case "ready":
      case "refresh":
        this.post({ type: "settings", values: readSettings() });
        await this.pushState();
        return;
      case "pair":
        await this.generateQr();
        return;
      case "allowFirewall": {
        const result = await ensureFirewallRule();
        this.post({ type: "notice", ok: result.ok, text: result.message });
        await this.pushState();
        return;
      }
      case "focus": {
        const sessionId = asString(message.sessionId);
        if (sessionId) {
          await focusChat(sessionId);
        }
        return;
      }
      case "answer": {
        const sessionId = asString(message.sessionId);
        const requestId = asString(message.requestId);
        if (sessionId && requestId) {
          const result = await answerQuestion(sessionId, requestId, message.answers ?? {});
          await reportAction("answer", sessionId, result);
          this.post({ type: "notice", ok: result.ok, text: result.message ?? "Respuesta enviada." });
        }
        return;
      }
      case "approval": {
        const sessionId = asString(message.sessionId);
        const approve = typeof message.approve === "boolean" ? message.approve : undefined;
        if (sessionId && approve !== undefined) {
          const result = await approvalDecision(sessionId, approve);
          await reportAction("approval", sessionId, result);
          this.post({ type: "notice", ok: result.ok, text: result.message ?? (approve ? "Permitido." : "Denegado.") });
        }
        return;
      }
      case "revoke": {
        const deviceId = asString(message.deviceId);
        if (deviceId) {
          await this.revokeDevice(deviceId);
        }
        return;
      }
      case "mirror": {
        const serial = asString(message.serial);
        if (serial) {
          await this.startMirror(serial);
        }
        return;
      }
      case "stopMirror":
        await this.runCommand("spooklink.stopMirror");
        return;
      case "showPhone":
        await this.runCommand("spooklink.showPhone");
        return;
      case "installHooks":
        await this.runCommand("spooklink.installHooks");
        return;
      case "stopDaemon":
        await this.stopDaemon();
        return;
      case "saveSettings": {
        const values = await writeSettings(message.values);
        this.post({ type: "settings", values });
        const runtime = readRuntime();
        const health = runtime ? await getHealth() : undefined;
        if (runtime && health) {
          if (!values.lanAutoStart && health.lan) {
            stopDaemonByRuntime(runtime);
            this.post({
              type: "notice",
              ok: true,
              text: "Ajustes guardados. Modo LAN desactivado y motor detenido.",
            });
            await this.pushState();
            return;
          }
          if (values.lanAutoStart && !health.lan) {
            try {
              await ensureDaemon(this.context.extensionPath, { lan: true });
              this.post({
                type: "notice",
                ok: true,
                text: "Ajustes guardados. Modo LAN activado (expone el motor en la red local).",
              });
            } catch (error) {
              const text = error instanceof Error ? error.message : String(error);
              this.post({ type: "notice", ok: false, text: `No se pudo activar la LAN: ${text}` });
            }
            await this.pushState();
            return;
          }
        }
        this.post({
          type: "notice",
          ok: true,
          text: "Ajustes guardados. Reinicia el motor para aplicar cambios de rutas.",
        });
        return;
      }
      default:
        return;
    }
  }

  private async runCommand(command: string): Promise<void> {
    try {
      await vscode.commands.executeCommand(command);
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      this.post({ type: "notice", ok: false, text: `No se pudo ejecutar ${command}: ${text}` });
    }
  }

  private async generateQr(): Promise<void> {
    try {
      const runtime = await ensureDaemon(this.context.extensionPath, { lan: true });
      await vscode.workspace
        .getConfiguration("spooklink")
        .update("lanAutoStart", true, vscode.ConfigurationTarget.Global);
      this.post({ type: "settings", values: readSettings() });
      const pairing = await requestLocal<PairingStartResponse>(
        "POST",
        "/v1/pairing/start",
        {},
        runtime.localToken,
      );
      const svg = await QRCode.toString(pairing.uri, { type: "svg", margin: 1, width: 190 });
      this.lastQr = {
        svg,
        uri: pairing.uri,
        hosts: pairing.hosts,
        port: pairing.port,
        expiresAt: pairing.expiresAt,
        fingerprint: pairing.fingerprint,
      };
      this.post({ type: "qr", value: this.lastQr });
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      this.post({ type: "notice", ok: false, text: `No se pudo generar el QR: ${text}` });
    }
  }

  private async revokeDevice(deviceId: string): Promise<void> {
    const runtime = readRuntime();
    if (!runtime) {
      this.post({ type: "notice", ok: false, text: "El motor no esta iniciado." });
      return;
    }
    try {
      await requestLocal("POST", "/v1/devices/revoke", { deviceId }, runtime.localToken);
      this.post({ type: "notice", ok: true, text: "Dispositivo revocado." });
      await this.pushState();
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      this.post({ type: "notice", ok: false, text: `No se pudo revocar: ${text}` });
    }
  }

  private async startMirror(serial: string): Promise<void> {
    const runtime = readRuntime();
    if (!runtime) {
      this.post({ type: "notice", ok: false, text: "El motor no esta iniciado." });
      return;
    }
    try {
      await requestLocal("POST", "/v1/scrcpy/start", { serial, maxSize: 1024 }, runtime.localToken);
      this.post({ type: "notice", ok: true, text: `Espejo iniciado para ${serial}.` });
      await this.pushState();
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      this.post({ type: "notice", ok: false, text: text.replace(/^HTTP \d+: /, "") });
    }
  }

  private async stopDaemon(): Promise<void> {
    const runtime = readRuntime();
    if (!runtime) {
      this.post({ type: "notice", ok: true, text: "El motor ya esta detenido." });
      return;
    }
    stopDaemonByRuntime(runtime);
    this.lastQr = undefined;
    this.post({ type: "notice", ok: true, text: "Motor detenido." });
    await this.pushState();
  }

  private async pushState(): Promise<void> {
    const runtime = readRuntime();
    const health = runtime ? await getHealth() : undefined;
    if (!runtime || !health) {
      this.post({
        type: "state",
        health: undefined,
        sessions: [],
        devices: [],
        adb: [],
        scrcpy: { available: false, running: false },
      });
      return;
    }
    const token = runtime.localToken;
    const safe = async <T>(promise: Promise<T>, fallback: T): Promise<T> => {
      try {
        return await promise;
      } catch {
        return fallback;
      }
    };
    const [sessions, devices, adb, scrcpy] = await Promise.all([
      safe(requestLocal<SessionView[]>("GET", "/v1/sessions", undefined, token), []),
      safe(requestLocal<DeviceSummary[]>("GET", "/v1/devices", undefined, token), []),
      safe(requestLocal<AdbDevice[]>("GET", "/v1/adb/devices", undefined, token), []),
      safe(
        requestLocal<ScrcpyStatus>("GET", "/v1/scrcpy/status", undefined, token),
        { available: false, running: false } as ScrcpyStatus,
      ),
    ]);
    this.post({
      type: "state",
      health,
      sessions,
      devices,
      adb: adb.filter((device) => device.state === "device"),
      scrcpy,
    });
  }

  private renderHtml(webview: vscode.Webview): string {
    const nonce = randomBytes(16).toString("base64");
    const csp = [
      "default-src 'none'",
      "img-src data:",
      "style-src 'unsafe-inline'",
      `script-src 'nonce-${nonce}'`,
    ].join("; ");
    void webview;
    return `<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>SpookLink</title>
<style>
  :root { color-scheme: light dark; }
  * { box-sizing: border-box; }
  body { margin: 0; padding: 10px 12px 16px; font-family: var(--vscode-font-family, system-ui, sans-serif); color: var(--vscode-foreground); background: transparent; font-size: 12px; }
  h1 { font-size: 13px; margin: 0; font-weight: 600; }
  h2 { font-size: 11px; text-transform: uppercase; letter-spacing: .04em; margin: 0 0 6px; opacity: .7; }
  section { border: 1px solid var(--vscode-panel-border, rgba(128,128,128,.35)); border-radius: 8px; padding: 10px; margin-top: 10px; background: var(--vscode-sideBar-background, transparent); }
  .row { display: flex; align-items: center; gap: 6px; }
  .between { justify-content: space-between; }
  .dot { width: 8px; height: 8px; border-radius: 50%; flex: none; background: #64748b; }
  .dot.ok { background: #16a34a; }
  .dot.warn { background: #d97706; }
  .dot.err { background: #dc2626; }
  .muted { opacity: .7; }
  .small { font-size: 11px; }
  .mono { font-family: var(--vscode-editor-font-family, monospace); font-size: 11px; word-break: break-all; }
  button { font: inherit; font-size: 11px; cursor: pointer; border: none; border-radius: 4px; padding: 4px 9px; color: var(--vscode-button-foreground, #fff); background: var(--vscode-button-background, #4f46e5); }
  button.secondary { color: var(--vscode-button-secondaryForeground, var(--vscode-foreground)); background: var(--vscode-button-secondaryBackground, rgba(128,128,128,.25)); }
  button.danger { background: rgba(220,38,38,.85); color: #fff; }
  button:disabled { opacity: .5; cursor: default; }
  .actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
  .session { border: 1px solid var(--vscode-panel-border, rgba(128,128,128,.25)); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
  .pill { border-radius: 50px; padding: 1px 7px; font-size: 10px; font-weight: 600; color: #fff; white-space: nowrap; }
  .pill.working { background: #2563eb; }
  .pill.needs_input { background: #d97706; }
  .pill.done { background: #16a34a; }
  .pill.error { background: #dc2626; }
  .pill.unknown { background: #64748b; }
  .pending { margin-top: 8px; padding: 8px; border-radius: 6px; background: rgba(217,119,6,.12); border: 1px solid rgba(217,119,6,.35); }
  .question { margin-top: 6px; }
  .question .qtitle { font-weight: 600; }
  .options { display: flex; flex-direction: column; gap: 4px; margin-top: 4px; }
  .option { display: flex; align-items: flex-start; gap: 5px; cursor: pointer; }
  .option input { margin: 1px 0 0; }
  input[type=text] { width: 100%; margin-top: 4px; font: inherit; font-size: 11px; padding: 4px 6px; color: var(--vscode-input-foreground, inherit); background: var(--vscode-input-background, transparent); border: 1px solid var(--vscode-input-border, rgba(128,128,128,.4)); border-radius: 4px; }
  .qr { background: #fff; padding: 8px; border-radius: 8px; display: flex; justify-content: center; margin: 8px 0; }
  .qr svg { width: 170px; height: 170px; }
  .field { margin-top: 6px; }
  .field label { display: block; margin-bottom: 2px; opacity: .8; font-size: 11px; }
  .empty { opacity: .65; font-size: 11px; }
  #notice { margin-top: 8px; font-size: 11px; }
  #notice.err { color: var(--vscode-errorForeground, #f87171); }
  .item { display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 4px 0; }
</style>
</head>
<body>
  <div class="row between">
    <div class="row"><span id="dot" class="dot"></span><h1 id="title">SpookLink</h1></div>
    <button class="secondary" id="refresh">Actualizar</button>
  </div>
  <div class="small muted" id="status">Iniciando...</div>

  <section>
    <h2>Emparejar telefono (QR)</h2>
    <button id="pair">Generar QR</button>
    <div class="small muted" style="margin-top:6px">Activa el modo LAN con aviso de riesgo; el codigo es de un solo uso.</div>
    <div id="firewallBox" class="pending" hidden>
      <div class="small">El firewall de Windows puede estar bloqueando la conexion por Wi-Fi (la red esta en perfil Publico).</div>
      <div class="actions"><button id="allowFirewall">Permitir en firewall</button></div>
    </div>
    <div id="qrBox" hidden>
      <div class="qr" id="qrImage"></div>
      <div class="small muted" id="qrInfo"></div>
      <div class="mono" id="qrUri"></div>
    </div>
  </section>

  <section>
    <h2>Sesiones de Copilot</h2>
    <div id="sessions" class="empty">Sin sesiones.</div>
  </section>

  <section>
    <h2>Dispositivos</h2>
    <div id="devices" class="small muted">Sin dispositivos emparejados.</div>
    <div style="height:8px"></div>
    <h2>ADB conectados</h2>
    <div id="adb" class="small muted">Sin dispositivos ADB.</div>
    <div class="actions">
      <button id="showPhone" class="secondary">Ver telefono</button>
      <button id="stopMirror" class="secondary">Detener espejo</button>
    </div>
  </section>

  <section>
    <h2>Motor</h2>
    <div class="actions" style="margin-top:0">
      <button id="installHooks" class="secondary">Configurar hooks</button>
      <button id="stopDaemon" class="danger">Detener motor</button>
    </div>
  </section>

  <section>
    <h2>Ajustes</h2>
    <label class="option"><input type="checkbox" id="autostart"> Arrancar motor al abrir VS Code</label>
    <label class="option"><input type="checkbox" id="lanAutoStart"> Mantener LAN activa al abrir VS Code (expone el motor en la red local)</label>
    <div class="field"><label for="daemonPath">Ruta de spooklinkd</label><input type="text" id="daemonPath" placeholder="Automatica"></div>
    <div class="field"><label for="adbPath">Ruta de adb</label><input type="text" id="adbPath" placeholder="PATH"></div>
    <div class="field"><label for="hookPath">Ruta de spooklink-hook</label><input type="text" id="hookPath" placeholder="Automatica"></div>
    <div class="field"><label for="scrcpyPath">Ruta de scrcpy</label><input type="text" id="scrcpyPath" placeholder="PATH"></div>
    <div class="actions"><button id="saveSettings">Guardar ajustes</button></div>
  </section>

  <div id="notice"></div>

<script nonce="${nonce}">
  const vscode = acquireVsCodeApi();
  const $ = (id) => document.getElementById(id);
  let sessions = [];
  let answerDrafts = {};
  let settingsLoaded = false;
  let lastSessionsJson = '';

  function post(message) { vscode.postMessage(message); }

  $('refresh').addEventListener('click', () => post({ type: 'refresh' }));
  $('pair').addEventListener('click', () => post({ type: 'pair' }));
  $('allowFirewall').addEventListener('click', () => post({ type: 'allowFirewall' }));
  $('showPhone').addEventListener('click', () => post({ type: 'showPhone' }));
  $('stopMirror').addEventListener('click', () => post({ type: 'stopMirror' }));
  $('installHooks').addEventListener('click', () => post({ type: 'installHooks' }));
  $('stopDaemon').addEventListener('click', () => post({ type: 'stopDaemon' }));
  $('saveSettings').addEventListener('click', () => {
    post({
      type: 'saveSettings',
      values: {
        autostart: $('autostart').checked,
        lanAutoStart: $('lanAutoStart').checked,
        daemonPath: $('daemonPath').value,
        adbPath: $('adbPath').value,
        hookPath: $('hookPath').value,
        scrcpyPath: $('scrcpyPath').value,
      },
    });
  });

  function notice(text, ok) {
    const el = $('notice');
    el.textContent = text || '';
    el.className = ok ? '' : 'err';
  }

  function escapeHtml(text) {
    return String(text ?? '')
      .replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;').replaceAll("'", '&#39;');
  }

  function statusLabel(status) {
    return { working: 'Trabajando', needs_input: 'Espera respuesta', done: 'Terminado', error: 'Error' }[status] || 'Sin datos';
  }

  function elapsedLabel(iso) {
    const start = Date.parse(iso);
    if (!Number.isFinite(start)) return '';
    const seconds = Math.max(0, Math.floor((Date.now() - start) / 1000));
    const h = Math.floor(seconds / 3600);
    const m = Math.floor((seconds % 3600) / 60);
    const s = seconds % 60;
    return h > 0 ? h + 'h ' + String(m).padStart(2, '0') + 'm' : m + 'm ' + String(s).padStart(2, '0') + 's';
  }

  function questionHtml(session, question, index) {
    const draft = answerDrafts[question.id] || { selected: [], text: '' };
    const selected = new Set(draft.selected || []);
    const type = question.multiSelect ? 'checkbox' : 'radio';
    const name = 'q_' + session.sessionId + '_' + index;
    let options = '';
    if (question.options && question.options.length > 0) {
      options = '<div class="options">' + question.options.map((opt) => {
        const checked = selected.has(opt) ? ' checked' : '';
        return '<label class="option"><input type="' + type + '" name="' + escapeHtml(name) + '" data-qid="' + escapeHtml(question.id) + '" value="' + escapeHtml(opt) + '"' + checked + '><span>' + escapeHtml(opt) + '</span></label>';
      }).join('') + '</div>';
    }
    const free = question.allowFreeformInput !== false
      ? '<input type="text" data-qtext="' + escapeHtml(question.id) + '" placeholder="Respuesta libre" value="' + escapeHtml(draft.text || '') + '">'
      : '';
    return '<div class="question" data-question="' + escapeHtml(question.id) + '">' +
      '<div class="qtitle">' + escapeHtml(question.header || 'Pregunta') + '</div>' +
      '<div>' + escapeHtml(question.question) + '</div>' + options + free + '</div>';
  }

  function sessionHtml(session) {
    const pending = session.pendingAction;
    let pendingHtml = '';
    if (pending) {
      if (pending.kind === 'question' && pending.questions && pending.questions.length > 0) {
        const questionsHtml = pending.questions.map((q, index) => questionHtml(session, q, index)).join('');
        const answerBlock = pending.answerable === false
          ? '<div class="small muted" style="margin-top:6px">Pregunta del chat CLI: responde en VS Code.</div>'
          : '<div class="actions"><button data-action="answer" data-session="' + escapeHtml(session.sessionId) + '">Enviar respuesta</button></div>';
        pendingHtml = '<div class="pending">' +
          '<div class="small" style="font-weight:600">' + escapeHtml(pending.title || 'Pregunta pendiente') + '</div>' +
          questionsHtml +
          answerBlock +
          '</div>';
      } else {
        pendingHtml = '<div class="pending">' +
          '<div class="small" style="font-weight:600">' + escapeHtml(pending.title || 'Aprobacion pendiente') + '</div>' +
          '<div class="small muted">' + escapeHtml(pending.tool || 'herramienta') + '</div>' +
          '<div class="actions">' +
            '<button data-action="approve" data-session="' + escapeHtml(session.sessionId) + '">Permitir</button>' +
            '<button class="secondary" data-action="deny" data-session="' + escapeHtml(session.sessionId) + '">Denegar</button>' +
          '</div></div>';
      }
    }
    const tool = session.tool ? '<div class="small muted">Herramienta: ' + escapeHtml(session.tool) + '</div>' : '';
    const heading = session.title && session.title.trim() ? session.title : (session.project || 'Sesion');
    const projectLine = session.title && session.title.trim() && session.project && session.project !== session.title
      ? '<div class="small muted">' + escapeHtml(session.project) + '</div>'
      : '';
    return '<div class="session" data-session="' + escapeHtml(session.sessionId) + '">' +
      '<div class="row between"><strong>' + escapeHtml(heading) + '</strong>' +
      '<span class="pill ' + escapeHtml(session.status) + '">' + statusLabel(session.status) + '</span></div>' +
      projectLine +
      tool +
      '<div class="small muted" data-elapsed>Tiempo: ' + elapsedLabel(session.startedAt) + '</div>' +
      pendingHtml +
      '<div class="actions"><button class="secondary" data-action="focus" data-session="' + escapeHtml(session.sessionId) + '">Enfocar</button></div>' +
      '</div>';
  }

  function renderSessions() {
    const host = $('sessions');
    if (!sessions || sessions.length === 0) {
      lastSessionsJson = '[]';
      host.className = 'empty';
      host.textContent = 'Sin sesiones activas.';
      return;
    }
    const signature = JSON.stringify(sessions);
    if (signature === lastSessionsJson) return;
    lastSessionsJson = signature;
    const active = document.activeElement;
    let focusKey = null;
    let selectionStart = null;
    let selectionEnd = null;
    if (active instanceof HTMLInputElement && host.contains(active) && active.type === 'text') {
      const qtext = active.getAttribute('data-qtext');
      const qid = active.getAttribute('data-qid');
      if (qtext) focusKey = 'qtext:' + qtext;
      else if (qid) focusKey = 'qid:' + qid;
      selectionStart = active.selectionStart;
      selectionEnd = active.selectionEnd;
    }
    host.className = '';
    host.innerHTML = sessions.map(sessionHtml).join('');
    if (focusKey) {
      const attr = focusKey.startsWith('qtext:') ? 'data-qtext' : 'data-qid';
      const value = focusKey.slice(focusKey.indexOf(':') + 1);
      const input = host.querySelector('input[' + attr + '="' + CSS.escape(value) + '"]');
      if (input instanceof HTMLInputElement) {
        input.focus();
        if (selectionStart !== null && selectionEnd !== null) {
          try {
            input.setSelectionRange(selectionStart, selectionEnd);
          } catch {
            // Seleccion no aplicable a este tipo de input.
          }
        }
      }
    }
  }

  document.addEventListener('change', (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    const qid = target.getAttribute('data-qid');
    if (!qid) return;
    const draft = answerDrafts[qid] || { selected: [], text: '' };
    const input = target;
    if (input instanceof HTMLInputElement) {
      if (input.type === 'radio') {
        draft.selected = [input.value];
      } else if (input.type === 'checkbox') {
        const set = new Set(draft.selected || []);
        if (input.checked) set.add(input.value); else set.delete(input.value);
        draft.selected = [...set];
      }
      answerDrafts[qid] = draft;
    }
  });

  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    const qid = target.getAttribute('data-qtext');
    if (!qid) return;
    const draft = answerDrafts[qid] || { selected: [], text: '' };
    draft.text = target.value;
    answerDrafts[qid] = draft;
  });

  document.addEventListener('click', (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    const action = target.getAttribute('data-action');
    if (!action) return;
    const sessionId = target.getAttribute('data-session');
    const session = (sessions || []).find((item) => item.sessionId === sessionId);
    if (!session) return;
    if (action === 'focus') {
      post({ type: 'focus', sessionId });
      return;
    }
    if (action === 'approve' || action === 'deny') {
      post({ type: 'approval', sessionId, approve: action === 'approve' });
      return;
    }
    if (action === 'answer') {
      const pending = session.pendingAction;
      if (!pending || !pending.requestId) {
        notice('Esta pregunta no tiene identificador para responderse desde aqui.', false);
        return;
      }
      const answers = {};
      for (const question of pending.questions || []) {
        const draft = answerDrafts[question.id] || { selected: [], text: '' };
        const selected = draft.selected || [];
        const text = (draft.text || '').trim();
        if (question.multiSelect) {
          if (selected.length > 0) {
            const value = { selectedValues: selected };
            if (text) value.freeformValue = text;
            answers[question.id] = value;
          } else if (text) {
            answers[question.id] = text;
          }
        } else if (question.options && question.options.length > 0) {
          if (selected.length > 0) {
            const value = { selectedValue: selected[0] };
            if (text) value.freeformValue = text;
            answers[question.id] = value;
          } else if (text) {
            answers[question.id] = { freeformValue: text };
          }
        } else if (text) {
          answers[question.id] = text;
        }
      }
      if (Object.keys(answers).length === 0) {
        notice('Selecciona una opcion o escribe una respuesta.', false);
        return;
      }
      post({ type: 'answer', sessionId, requestId: pending.requestId, answers });
      return;
    }
  });

  function renderDevices(devices) {
    const host = $('devices');
    if (!devices || devices.length === 0) {
      host.innerHTML = '<span class="small muted">Sin dispositivos emparejados.</span>';
      return;
    }
    host.innerHTML = devices.map((device) =>
      '<div class="item"><span>' + escapeHtml(device.name || 'Telefono') + '</span>' +
      '<button class="danger" data-revoke="' + escapeHtml(device.deviceId) + '">Revocar</button></div>'
    ).join('');
    host.querySelectorAll('[data-revoke]').forEach((button) => {
      button.addEventListener('click', () => post({ type: 'revoke', deviceId: button.getAttribute('data-revoke') }));
    });
  }

  function renderAdb(adb, scrcpy) {
    const host = $('adb');
    if (!adb || adb.length === 0) {
      host.innerHTML = '<span class="small muted">Sin dispositivos ADB.</span>';
      return;
    }
    host.innerHTML = adb.map((device) =>
      '<div class="item"><span>' + escapeHtml(device.model || device.product || device.serial) + '</span>' +
      '<button class="secondary" data-mirror="' + escapeHtml(device.serial) + '">Espejo</button></div>'
    ).join('');
    host.querySelectorAll('[data-mirror]').forEach((button) => {
      button.addEventListener('click', () => post({ type: 'mirror', serial: button.getAttribute('data-mirror') }));
    });
    if (scrcpy && scrcpy.running) {
      host.insertAdjacentHTML('beforeend', '<div class="small muted" style="margin-top:4px">Espejo activo: ' + escapeHtml(scrcpy.serial || '') + '</div>');
    }
  }

  window.addEventListener('message', (event) => {
    const message = event.data;
    if (!message || typeof message.type !== 'string') return;
    if (message.type === 'state') {
      const health = message.health;
      const dot = $('dot');
      if (health) {
        dot.className = 'dot ok';
        $('title').textContent = 'SpookLink · ' + (health.equipmentId ? health.equipmentId.slice(0, 8) : '');
        const lanHost = health.lanHost || 'IP local';
        $('status').textContent = 'Motor activo · local ' + health.localPort + ' · LAN ' + (health.lan ? 'en ' + lanHost + ':' + health.lanPort : 'desactivado');
        $('firewallBox').hidden = !(health.lan && health.firewallOk === false);
      } else {
        dot.className = 'dot err';
        $('title').textContent = 'SpookLink';
        $('status').textContent = 'Motor detenido. Genera el QR o abre una ventana con la extension.';
        $('firewallBox').hidden = true;
      }
      sessions = message.sessions || [];
      renderSessions();
      renderDevices(message.devices || []);
      renderAdb(message.adb || [], message.scrcpy);
      return;
    }
    if (message.type === 'settings') {
      const values = message.values || {};
      $('autostart').checked = !!values.autostart;
      $('lanAutoStart').checked = !!values.lanAutoStart;
      $('daemonPath').value = values.daemonPath || '';
      $('adbPath').value = values.adbPath || '';
      $('hookPath').value = values.hookPath || '';
      $('scrcpyPath').value = values.scrcpyPath || '';
      return;
    }
    if (message.type === 'qr') {
      const value = message.value;
      $('qrBox').hidden = false;
      $('qrImage').innerHTML = value.svg;
      const hosts = (value.hosts || []).join(', ');
      const expires = new Date(value.expiresAt * 1000).toLocaleTimeString();
      $('qrInfo').textContent = 'Hosts: ' + hosts + ' · puerto ' + value.port + ' · vence ' + expires;
      $('qrUri').textContent = value.uri;
      return;
    }
    if (message.type === 'notice') {
      notice(message.text || '', message.ok !== false);
    }
  });

  setInterval(() => {
    const rows = document.querySelectorAll('.session');
    for (const row of rows) {
      const id = row.getAttribute('data-session');
      const session = (sessions || []).find((item) => item.sessionId === id);
      if (!session) continue;
      const label = row.querySelector('[data-elapsed]');
      if (label) label.textContent = 'Tiempo: ' + elapsedLabel(session.startedAt);
    }
  }, 1000);

  post({ type: 'ready' });
</script>
</body>
</html>`;
  }
}
