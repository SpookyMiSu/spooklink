import * as fs from "node:fs";
import * as http from "node:http";
import * as os from "node:os";
import * as path from "node:path";

export interface RuntimeFile {
  localPort: number;
  lanPort: number;
  localToken: string;
  equipmentId: string;
  pid: number;
}

export function dataDir(): string {
  if (process.platform === "win32") {
    const base = process.env.LOCALAPPDATA ?? path.join(os.homedir(), "AppData", "Local");
    return path.join(base, "SpookLink");
  }
  const xdg = process.env.XDG_DATA_HOME;
  const base = xdg ? xdg : path.join(os.homedir(), ".local", "share");
  return path.join(base, "SpookLink");
}

export function runtimePath(): string {
  return path.join(dataDir(), "runtime.json");
}

export function readRuntime(): RuntimeFile | undefined {
  try {
    const raw = fs.readFileSync(runtimePath(), "utf8");
    return JSON.parse(raw) as RuntimeFile;
  } catch {
    return undefined;
  }
}

export interface WindowAction {
  kind: "focus" | "answer" | "approval" | string;
  sessionId: string;
  requestId?: string;
  answers?: unknown;
  approve?: boolean;
}

export function pollAction(
  windowId: string,
  token: string,
  timeoutMs = 20000,
): Promise<WindowAction | undefined> {
  const runtime = readRuntime();
  if (!runtime) {
    return Promise.reject(new Error("El motor de SpookLink no esta iniciado."));
  }
  const route = `/v1/windows/${encodeURIComponent(windowId)}/actions`;
  return new Promise<WindowAction | undefined>((resolve, reject) => {
    const request = http.request(
      {
        host: "127.0.0.1",
        port: runtime.localPort,
        path: route,
        method: "GET",
        headers: { "X-SpookLink-Token": token },
        timeout: timeoutMs,
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer) => chunks.push(chunk));
        response.on("end", () => {
          const status = response.statusCode ?? 0;
          if (status === 204) {
            resolve(undefined);
            return;
          }
          if (status < 200 || status >= 300) {
            reject(new Error(`HTTP ${status}`));
            return;
          }
          try {
            const raw = Buffer.concat(chunks).toString("utf8");
            const parsed = JSON.parse(raw) as WindowAction;
            if (!parsed || typeof parsed.sessionId !== "string") {
              reject(new Error("Respuesta invalida del motor."));
              return;
            }
            resolve(parsed);
          } catch {
            reject(new Error("Respuesta invalida del motor."));
          }
        });
      },
    );
    request.on("timeout", () => request.destroy(new Error("Tiempo de espera agotado.")));
    request.on("error", reject);
    request.end();
  });
}

export function requestLocalBuffer(
  method: string,
  route: string,
  token?: string,
  timeoutMs = 8000,
): Promise<Buffer> {
  const runtime = readRuntime();
  if (!runtime) {
    return Promise.reject(new Error("El motor de SpookLink no esta iniciado."));
  }
  const headers: Record<string, string> = {};
  if (token !== undefined) {
    headers["X-SpookLink-Token"] = token;
  }
  return new Promise<Buffer>((resolve, reject) => {
    const request = http.request(
      {
        host: "127.0.0.1",
        port: runtime.localPort,
        path: route,
        method,
        headers,
        timeout: timeoutMs,
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer) => chunks.push(chunk));
        response.on("end", () => {
          const status = response.statusCode ?? 0;
          const raw = Buffer.concat(chunks);
          if (status < 200 || status >= 300) {
            reject(new Error(`HTTP ${status}: ${raw.toString("utf8")}`));
            return;
          }
          resolve(raw);
        });
      },
    );
    request.on("timeout", () => request.destroy(new Error("Tiempo de espera agotado.")));
    request.on("error", reject);
    request.end();
  });
}

export function requestLocal<T>(
  method: string,
  route: string,
  body?: unknown,
  token?: string,
): Promise<T> {
  const runtime = readRuntime();
  if (!runtime) {
    return Promise.reject(new Error("El motor de SpookLink no esta iniciado."));
  }

  const payload = body === undefined ? undefined : JSON.stringify(body);
  const headers: Record<string, string> = {};
  if (payload !== undefined) {
    headers["Content-Type"] = "application/json";
    headers["Content-Length"] = Buffer.byteLength(payload).toString();
  }
  if (token !== undefined) {
    headers["X-SpookLink-Token"] = token;
  }

  return new Promise<T>((resolve, reject) => {
    const request = http.request(
      {
        host: "127.0.0.1",
        port: runtime.localPort,
        path: route,
        method,
        headers,
        timeout: 4000,
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer) => chunks.push(chunk));
        response.on("end", () => {
          const raw = Buffer.concat(chunks).toString("utf8");
          const status = response.statusCode ?? 0;
          if (status < 200 || status >= 300) {
            reject(new Error(`HTTP ${status}: ${raw}`));
            return;
          }
          try {
            resolve((raw ? JSON.parse(raw) : {}) as T);
          } catch {
            reject(new Error("Respuesta invalida del motor."));
          }
        });
      },
    );
    request.on("timeout", () => {
      request.destroy(new Error("Tiempo de espera agotado."));
    });
    request.on("error", reject);
    if (payload !== undefined) {
      request.write(payload);
    }
    request.end();
  });
}
