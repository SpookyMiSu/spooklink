import * as vscode from "vscode";
import { readRuntime, requestLocal, type WindowAction } from "./runtime";

export interface ActionResult {
  ok: boolean;
  message?: string;
}

const QUESTION_ANSWER_COMMAND = "_chat.notifyQuestionCarouselAnswer";
const ACCEPT_TOOL_COMMAND = "workbench.action.chat.acceptTool";
const SKIP_TOOL_COMMAND = "workbench.action.chat.skipTool";

export async function focusChat(sessionId: string): Promise<void> {
  const candidates = [
    "workbench.action.chat.open",
    "workbench.action.chat.focus",
    "workbench.panel.chat.view.copilot.focus",
  ];
  try {
    const commands = await vscode.commands.getCommands(true);
    for (const command of candidates) {
      if (!commands.includes(command)) {
        continue;
      }
      try {
        await vscode.commands.executeCommand(command);
        vscode.window.setStatusBarMessage(
          `SpookLink: chat enfocado (${sessionId.slice(0, 8)})`,
          2_500,
        );
        return;
      } catch {
        // Probar el siguiente comando disponible.
      }
    }
  } catch {
    // Sin API de comandos disponible; solo se registra el intento.
  }
  vscode.window.setStatusBarMessage("SpookLink: solicitud de foco recibida", 2_500);
}

export async function answerQuestion(
  sessionId: string,
  requestId: string,
  answers: unknown,
): Promise<ActionResult> {
  if (!requestId) {
    return { ok: false, message: "La pregunta no tiene identificador." };
  }
  await focusChat(sessionId);
  try {
    await vscode.commands.executeCommand(QUESTION_ANSWER_COMMAND, requestId, answers);
    vscode.window.setStatusBarMessage("SpookLink: respuesta enviada", 2_500);
    return { ok: true };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return {
      ok: false,
      message: `No se pudo responder la pregunta (comando interno no disponible): ${message}`,
    };
  }
}

export async function approvalDecision(sessionId: string, approve: boolean): Promise<ActionResult> {
  await focusChat(sessionId);
  const command = approve ? ACCEPT_TOOL_COMMAND : SKIP_TOOL_COMMAND;
  try {
    await vscode.commands.executeCommand(command);
    vscode.window.setStatusBarMessage(
      approve ? "SpookLink: herramienta permitida" : "SpookLink: herramienta denegada",
      2_500,
    );
    return { ok: true };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { ok: false, message: `No se pudo resolver la aprobacion: ${message}` };
  }
}

export async function executeAction(action: WindowAction): Promise<ActionResult> {
  switch (action.kind) {
    case "focus":
      await focusChat(action.sessionId);
      return { ok: true };
    case "answer": {
      if (!action.requestId) {
        return { ok: false, message: "Falta el identificador de la pregunta." };
      }
      return answerQuestion(action.sessionId, action.requestId, action.answers ?? {});
    }
    case "approval": {
      if (typeof action.approve !== "boolean") {
        return { ok: false, message: "Falta la decision de aprobacion." };
      }
      return approvalDecision(action.sessionId, action.approve);
    }
    default:
      return { ok: false, message: `Accion desconocida: ${action.kind}` };
  }
}

export async function reportAction(
  kind: string,
  sessionId: string,
  result: ActionResult,
): Promise<void> {
  const runtime = readRuntime();
  if (!runtime) {
    return;
  }
  try {
    await requestLocal(
      "POST",
      "/v1/actions/result",
      {
        kind,
        sessionId,
        ok: result.ok,
        message: result.message,
      },
      runtime.localToken,
    );
  } catch {
    // El reporte es informativo; no interrumpe la accion.
  }
}
