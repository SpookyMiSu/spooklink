import { randomBytes } from "node:crypto";
import * as vscode from "vscode";
import { ensureDaemon } from "./daemon";
import { readRuntime, requestLocal, requestLocalBuffer } from "./runtime";

interface AdbDevice {
  serial: string;
  state: string;
  model?: string | null;
  product?: string | null;
}

interface PhoneMessage {
  type: string;
  serial?: string;
  x?: number;
  y?: number;
  x2?: number;
  y2?: number;
  durationMs?: number;
}

interface InputPayload {
  serial: string;
  action: "tap" | "swipe" | "home" | "back";
  x?: number;
  y?: number;
  x2?: number;
  y2?: number;
  durationMs?: number;
}

const FRAME_INTERVAL_MS = 650;

let activePanel: vscode.WebviewPanel | undefined;

export async function showPhone(context: vscode.ExtensionContext): Promise<void> {
  if (activePanel) {
    activePanel.reveal(vscode.ViewColumn.Active);
    return;
  }

  try {
    await ensureDaemon(context.extensionPath, { lan: false });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    void vscode.window.showErrorMessage(`SpookLink: ${message}`);
    return;
  }

  const panel = vscode.window.createWebviewPanel(
    "spooklinkPhone",
    "SpookLink - Ver telefono",
    vscode.ViewColumn.Active,
    {
      enableScripts: true,
      retainContextWhenHidden: true,
    },
  );
  activePanel = panel;

  const nonce = randomBytes(16).toString("base64");
  panel.webview.html = phoneHtml(nonce);

  let selectedSerial: string | undefined;
  let frameTimer: NodeJS.Timeout | undefined;
  let inFlight = false;
  let capturing = false;

  const post = (payload: unknown) => {
    if (!panel.webview.postMessage(payload)) {
      return;
    }
  };

  async function loadDevices(): Promise<AdbDevice[]> {
    const runtime = readRuntime();
    if (!runtime) {
      throw new Error("El motor de SpookLink no esta iniciado.");
    }
    const devices = await requestLocal<AdbDevice[]>("GET", "/v1/adb/devices", undefined, runtime.localToken);
    const usable = devices.filter((device) => device.state === "device");
    if (!selectedSerial || !usable.some((device) => device.serial === selectedSerial)) {
      selectedSerial = usable[0]?.serial;
    }
    post({ type: "devices", devices: usable, selected: selectedSerial });
    return usable;
  }

  async function captureFrame(): Promise<void> {
    if (capturing || !selectedSerial) {
      return;
    }
    const runtime = readRuntime();
    if (!runtime) {
      return;
    }
    capturing = true;
    const started = Date.now();
    try {
      const buffer = await requestLocalBuffer(
        "GET",
        `/v1/adb/screencap?serial=${encodeURIComponent(selectedSerial)}`,
        runtime.localToken,
      );
      post({
        type: "frame",
        image: `data:image/png;base64,${buffer.toString("base64")}`,
        latencyMs: Date.now() - started,
      });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      post({ type: "error", message });
      if (message.includes("no hay dispositivos") || message.includes("invalido")) {
        await loadDevices().catch(() => undefined);
      }
    } finally {
      capturing = false;
    }
  }

  async function refresh(): Promise<void> {
    try {
      await loadDevices();
      post({ type: "error", message: "" });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      post({ type: "error", message });
    }
  }

  async function sendInput(payload: InputPayload): Promise<void> {
    const runtime = readRuntime();
    if (!runtime) {
      post({ type: "error", message: "El motor de SpookLink no esta iniciado." });
      return;
    }
    try {
      await requestLocal<{ ok: boolean }>(
        "POST",
        "/v1/adb/input",
        payload,
        runtime.localToken,
      );
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      post({ type: "error", message });
    }
  }

  function sanitizeNumber(value: unknown): number | undefined {
    if (typeof value !== "number" || !Number.isFinite(value)) {
      return undefined;
    }
    return Math.round(value);
  }

  panel.webview.onDidReceiveMessage((raw: PhoneMessage) => {
    if (!raw || typeof raw.type !== "string") {
      return;
    }
    if (raw.type === "ready") {
      void refresh();
      return;
    }
    if (raw.type === "refresh") {
      void refresh();
      return;
    }
    if (raw.type === "select" && typeof raw.serial === "string") {
      selectedSerial = raw.serial;
      void captureFrame();
      return;
    }
    if (!selectedSerial) {
      return;
    }
    if (raw.type === "home") {
      void sendInput({ serial: selectedSerial, action: "home" });
      return;
    }
    if (raw.type === "back") {
      void sendInput({ serial: selectedSerial, action: "back" });
      return;
    }
    if (raw.type === "tap") {
      const x = sanitizeNumber(raw.x);
      const y = sanitizeNumber(raw.y);
      if (x === undefined || y === undefined) {
        return;
      }
      void sendInput({ serial: selectedSerial, action: "tap", x, y });
      return;
    }
    if (raw.type === "swipe") {
      const x = sanitizeNumber(raw.x);
      const y = sanitizeNumber(raw.y);
      const x2 = sanitizeNumber(raw.x2);
      const y2 = sanitizeNumber(raw.y2);
      const durationMs = sanitizeNumber(raw.durationMs) ?? 250;
      if (x === undefined || y === undefined || x2 === undefined || y2 === undefined) {
        return;
      }
      void sendInput({ serial: selectedSerial, action: "swipe", x, y, x2, y2, durationMs });
    }
  });

  panel.onDidDispose(() => {
    if (frameTimer) {
      clearInterval(frameTimer);
      frameTimer = undefined;
    }
    activePanel = undefined;
  });

  frameTimer = setInterval(() => {
    if (inFlight) {
      return;
    }
    inFlight = true;
    void captureFrame().finally(() => {
      inFlight = false;
    });
  }, FRAME_INTERVAL_MS);
}

function phoneHtml(nonce: string): string {
  return `<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'nonce-${nonce}';">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>SpookLink - Ver telefono</title>
<style>
  :root { color-scheme: light dark; }
  * { box-sizing: border-box; }
  body { margin: 0; padding: 12px; font-family: var(--vscode-font-family, system-ui, sans-serif); color: var(--vscode-foreground); background: var(--vscode-editor-background); }
  .toolbar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 10px; }
  select, button { font: inherit; color: var(--vscode-button-foreground, white); background: var(--vscode-button-background, #4f46e5); border: none; border-radius: 6px; padding: 6px 12px; cursor: pointer; }
  select { color: var(--vscode-dropdown-foreground, var(--vscode-foreground)); background: var(--vscode-dropdown-background, transparent); border: 1px solid var(--vscode-dropdown-border, #64748b); max-width: 45%; }
  button.secondary { background: var(--vscode-button-secondaryBackground, #334155); color: var(--vscode-button-secondaryForeground, white); }
  button.toggle-on { outline: 2px solid var(--vscode-focusBorder, #818cf8); }
  .status { font-size: 12px; opacity: .8; margin-bottom: 8px; min-height: 18px; }
  .stage { display: flex; justify-content: center; align-items: flex-start; }
  .frame-wrap { position: relative; display: inline-block; max-height: calc(100vh - 130px); }
  img { max-height: calc(100vh - 130px); max-width: 100%; border-radius: 10px; background: #000; cursor: pointer; user-select: none; touch-action: none; }
  .empty { opacity: .75; padding: 40px 12px; text-align: center; }
</style>
</head>
<body>
  <div class="toolbar">
    <select id="devices" title="Dispositivo"></select>
    <button id="refresh" class="secondary">Actualizar</button>
    <button id="home" class="secondary">Inicio</button>
    <button id="back" class="secondary">Atras</button>
    <button id="swipe" class="secondary">Deslizar</button>
  </div>
  <div class="status" id="status">Buscando dispositivos...</div>
  <div class="stage" id="stage">
    <div class="empty" id="empty">Abre esta vista con un telefono Android conectado por ADB.</div>
    <div class="frame-wrap" id="wrap" hidden>
      <img id="screen" alt="Pantalla del telefono" draggable="false">
    </div>
  </div>
  <script nonce="${nonce}">
    const vscode = acquireVsCodeApi();
    const select = document.getElementById('devices');
    const statusEl = document.getElementById('status');
    const img = document.getElementById('screen');
    const wrap = document.getElementById('wrap');
    const empty = document.getElementById('empty');
    const swipeBtn = document.getElementById('swipe');
    let swipeMode = false;
    let dragStart = null;
    let selected = '';

    function post(message) { vscode.postMessage(message); }

    document.getElementById('refresh').addEventListener('click', () => post({ type: 'refresh' }));
    document.getElementById('home').addEventListener('click', () => post({ type: 'home' }));
    document.getElementById('back').addEventListener('click', () => post({ type: 'back' }));
    select.addEventListener('change', () => {
      selected = select.value;
      post({ type: 'select', serial: selected });
      setStatus('Cambiando a ' + selected + '...');
    });
    swipeBtn.addEventListener('click', () => {
      swipeMode = !swipeMode;
      swipeBtn.classList.toggle('toggle-on', swipeMode);
      swipeBtn.textContent = swipeMode ? 'Deslizar: activo' : 'Deslizar';
    });

    function toDevice(event) {
      const rect = img.getBoundingClientRect();
      const width = img.naturalWidth || rect.width;
      const height = img.naturalHeight || rect.height;
      return {
        x: Math.round(((event.clientX - rect.left) / rect.width) * width),
        y: Math.round(((event.clientY - rect.top) / rect.height) * height),
      };
    }

    img.addEventListener('pointerdown', (event) => {
      if (!selected) return;
      img.setPointerCapture(event.pointerId);
      const point = toDevice(event);
      if (swipeMode) {
        dragStart = point;
      } else {
        post({ type: 'tap', x: point.x, y: point.y });
      }
    });
    img.addEventListener('pointerup', (event) => {
      if (!swipeMode || !dragStart) return;
      const end = toDevice(event);
      post({ type: 'swipe', x: dragStart.x, y: dragStart.y, x2: end.x, y2: end.y, durationMs: 250 });
      dragStart = null;
    });
    img.addEventListener('pointercancel', () => { dragStart = null; });

    function setStatus(text) { statusEl.textContent = text; }

    window.addEventListener('message', (event) => {
      const message = event.data;
      if (!message || typeof message.type !== 'string') return;
      if (message.type === 'devices') {
        const devices = message.devices || [];
        select.innerHTML = '';
        for (const device of devices) {
          const option = document.createElement('option');
          option.value = device.serial;
          option.textContent = (device.model || device.product || device.serial) + ' (' + device.serial + ')';
          select.appendChild(option);
        }
        if (message.selected) {
          selected = message.selected;
          select.value = selected;
        }
        if (devices.length === 0) {
          wrap.hidden = true;
          empty.hidden = false;
          empty.textContent = 'No hay dispositivos Android conectados por ADB.';
          setStatus('Sin dispositivos');
        } else {
          setStatus('Dispositivo: ' + selected);
        }
        return;
      }
      if (message.type === 'frame') {
        img.src = message.image;
        wrap.hidden = false;
        empty.hidden = true;
        setStatus('Captura ' + message.latencyMs + ' ms · ' + selected);
        return;
      }
      if (message.type === 'error') {
        if (message.message) setStatus(message.message);
      }
    });

    post({ type: 'ready' });
  </script>
</body>
</html>`;
}
