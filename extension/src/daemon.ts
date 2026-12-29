import * as cp from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { readRuntime, requestLocal, runtimePath, type RuntimeFile } from "./runtime";

export interface Health {
  status: string;
  equipmentId: string;
  protocol: number;
  lan: boolean;
  localPort: number;
  lanPort: number;
  lanHost?: string | null;
  firewallOk?: boolean | null;
}

export async function getHealth(): Promise<Health | undefined> {
  const runtime = readRuntime();
  if (!runtime) {
    return undefined;
  }
  try {
    return await requestLocal<Health>("GET", "/health");
  } catch {
    return undefined;
  }
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function resolveAdbBinary(): string {
  const configured = vscodeConfigPath("adbPath");
  if (configured) {
    return configured;
  }
  if (process.platform === "win32") {
    const local = process.env.LOCALAPPDATA;
    if (local) {
      const candidate = path.join(local, "Android", "Sdk", "platform-tools", "adb.exe");
      if (fs.existsSync(candidate)) {
        return candidate;
      }
    }
  }
  return "adb";
}

function binaryName(): string {
  return process.platform === "win32" ? "spooklinkd.exe" : "spooklinkd";
}

export async function ensureDaemon(
  extensionPath: string,
  options: { lan: boolean },
): Promise<RuntimeFile> {
  const runtime = readRuntime();
  if (runtime) {
    const health = await getHealth();
    if (health) {
      if (!options.lan || health.lan) {
        return runtime;
      }
      stopDaemonByRuntime(runtime);
      await wait(500);
    } else {
      try {
        fs.rmSync(runtimePath(), { force: true });
      } catch {
        // El archivo de ejecucion se regenera al arrancar el motor.
      }
    }
  }

  const binary = resolveDaemonBinary(extensionPath);
  if (!binary) {
    throw new Error(
      'No se encontro el binario "spooklinkd". Compila con "cargo build --workspace" o configura spooklink.daemonPath.',
    );
  }

  const args = options.lan ? ["--lan"] : [];
  args.push("--adb", resolveAdbBinary());
  const scrcpyPath = vscodeConfigPath("scrcpyPath");
  if (scrcpyPath) {
    args.push("--scrcpy", scrcpyPath);
  }
  const child = cp.spawn(binary, args, {
    detached: true,
    stdio: "ignore",
    windowsHide: true,
  });
  child.unref();

  for (let attempt = 0; attempt < 40; attempt += 1) {
    await wait(150);
    const next = readRuntime();
    if (next) {
      const health = await getHealth();
      if (health) {
        return next;
      }
    }
  }
  throw new Error("El motor de SpookLink no respondio a tiempo.");
}

export function stopDaemonByRuntime(runtime: RuntimeFile): void {
  try {
    process.kill(runtime.pid);
  } catch {
    // El proceso ya pudo haber terminado.
  }
  try {
    fs.rmSync(runtimePath(), { force: true });
  } catch {
    // Sin archivo de ejecucion el estado se limpia al siguiente arranque.
  }
}

function resolveDaemonBinary(extensionPath: string): string | undefined {
  return resolveBinary(extensionPath, "daemonPath", binaryName());
}

export function resolveHookBinary(extensionPath: string): string | undefined {
  const name = process.platform === "win32" ? "spooklink-hook.exe" : "spooklink-hook";
  return resolveBinary(extensionPath, "hookPath", name);
}

function resolveBinary(extensionPath: string, settingName: string, name: string): string | undefined {
  const configured = vscodeConfigPath(settingName);
  const candidates = [
    configured,
    path.join(extensionPath, "bin", name),
    path.resolve(extensionPath, "..", "target", "debug", name),
    path.resolve(extensionPath, "..", "target", "release", name),
    path.resolve(extensionPath, "target", "debug", name),
    path.resolve(__dirname, "..", "..", "target", "debug", name),
    path.resolve(__dirname, "..", "..", "target", "release", name),
  ].filter((item): item is string => Boolean(item));

  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return undefined;
}

function vscodeConfigPath(key: string): string | undefined {
  try {
    // Import diferido para que este modulo se pueda probar sin VS Code.
    const vscode = require("vscode") as typeof import("vscode");
    const value = vscode.workspace.getConfiguration("spooklink").get<string>(key, "").trim();
    return value.length > 0 ? value : undefined;
  } catch {
    return undefined;
  }
}
