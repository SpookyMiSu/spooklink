import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import http from "node:http";
import https from "node:https";
import os from "node:os";
import path from "node:path";

function dataDir() {
  if (process.platform === "win32") {
    const base = process.env.LOCALAPPDATA ?? path.join(os.homedir(), "AppData", "Local");
    return path.join(base, "SpookLink");
  }
  const base = process.env.XDG_DATA_HOME ?? path.join(os.homedir(), ".local", "share");
  return path.join(base, "SpookLink");
}

function readRuntime() {
  const raw = readFileSync(path.join(dataDir(), "runtime.json"), "utf8");
  return JSON.parse(raw);
}

function request(url, { method = "GET", body, headers = {}, insecure = false } = {}) {
  const client = url.startsWith("https:") ? https : http;
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const finalHeaders = { ...headers };
  if (payload !== undefined) {
    finalHeaders["Content-Type"] = "application/json";
    finalHeaders["Content-Length"] = Buffer.byteLength(payload).toString();
  }
  return new Promise((resolve, reject) => {
    const req = client.request(
      url,
      {
        method,
        headers: finalHeaders,
        rejectUnauthorized: !insecure,
        timeout: 5000,
      },
      (res) => {
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          if ((res.statusCode ?? 0) < 200 || (res.statusCode ?? 0) >= 300) {
            reject(new Error(`HTTP ${res.statusCode}: ${text}`));
            return;
          }
          resolve(text ? JSON.parse(text) : {});
        });
      },
    );
    req.on("timeout", () => req.destroy(new Error("timeout")));
    req.on("error", reject);
    if (payload !== undefined) {
      req.write(payload);
    }
    req.end();
  });
}

function runHook(event) {
  const name = process.platform === "win32" ? "spooklink-hook.exe" : "spooklink-hook";
  const binary = path.resolve(process.cwd(), "target", "debug", name);
  return new Promise((resolve, reject) => {
    const child = spawn(binary, [], { windowsHide: true });
    child.on("error", reject);
    child.on("close", (code) => {
      if (code === 0) {
        resolve();
      } else {
        reject(new Error(`spooklink-hook salio con ${code}`));
      }
    });
    child.stdin.write(JSON.stringify(event));
    child.stdin.end();
  });
}

function waitForMessage(socket, predicate, timeoutMs = 5000) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("timeout esperando mensaje WS")), timeoutMs);
    const onMessage = (event) => {
      const message = JSON.parse(event.data);
      if (predicate(message)) {
        clearTimeout(timer);
        socket.removeEventListener("message", onMessage);
        resolve(message);
      }
    };
    socket.addEventListener("message", onMessage);
  });
}

async function main() {
  const runtime = readRuntime();
  const localBase = `http://127.0.0.1:${runtime.localPort}`;
  const localHeaders = { "X-SpookLink-Token": runtime.localToken };

  const health = await request(`${localBase}/health`);
  if (health.status !== "ok" || !health.lan) {
    throw new Error("el daemon no esta sano o no tiene LAN activa");
  }

  const sessionId = `smoke-${Date.now()}`;
  await runHook({
    hook_event_name: "PreToolUse",
    sessionId,
    cwd: process.cwd(),
    tool_name: "vscode_askQuestions",
    tool_input: {
      questions: [
        {
          header: "Prueba",
          question: "Pregunta de humo?",
          options: ["Si"],
        },
      ],
    },
  });

  const sessions = await request(`${localBase}/v1/sessions`, { headers: localHeaders });
  const waiting = sessions.find((item) => item.sessionId === sessionId);
  if (!waiting || waiting.status !== "needs_input") {
    throw new Error("la sesion de pregunta no llego como needs_input");
  }

  const pairing = await request(`${localBase}/v1/pairing/start`, {
    method: "POST",
    body: {},
    headers: localHeaders,
  });
  const code = new URL(pairing.uri).searchParams.get("code");
  const claim = await request(`https://127.0.0.1:${runtime.lanPort}/v1/pair/claim`, {
    method: "POST",
    insecure: true,
    body: {
      pcId: health.equipmentId,
      code,
      deviceId: `smoke-device-${Date.now()}`,
      deviceName: "Smoke",
    },
  });
  if (!claim.token) {
    throw new Error("el emparejamiento no devolvio token");
  }

  process.env.NODE_TLS_REJECT_UNAUTHORIZED = "0";
  const socket = new WebSocket(`wss://127.0.0.1:${runtime.lanPort}/v1/ws`);
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("timeout conectando WS")), 5000);
    socket.addEventListener("open", () => {
      clearTimeout(timer);
      resolve();
    });
    socket.addEventListener("error", () => {
      clearTimeout(timer);
      reject(new Error("error abriendo WS"));
    });
  });

  socket.send(JSON.stringify({ type: "auth", token: claim.token, deviceId: claim.deviceId }));
  const snapshot = await waitForMessage(socket, (message) => message.type === "snapshot");
  if (!snapshot.sessions.some((item) => item.sessionId === sessionId)) {
    throw new Error("el snapshot no contiene la sesion de prueba");
  }

  socket.send(JSON.stringify({ type: "ping" }));
  await waitForMessage(socket, (message) => message.type === "pong");
  socket.close();

  await runHook({
    hook_event_name: "agentStop",
    sessionId,
    cwd: process.cwd(),
  });
  const after = await request(`${localBase}/v1/sessions`, { headers: localHeaders });
  const done = after.find((item) => item.sessionId === sessionId);
  if (!done || done.status !== "done") {
    throw new Error("agentStop no dejo la sesion en done");
  }

  console.log(
    JSON.stringify({
      ok: true,
      health: health.status,
      lan: health.lan,
      sessionStatusBefore: waiting.status,
      sessionStatusAfter: done.status,
      devices: "claim-ok",
      ws: "snapshot+pong-ok",
    }),
  );
}

main().catch((error) => {
  console.error(`SMOKE FAILED: ${error.message}`);
  process.exitCode = 1;
});
