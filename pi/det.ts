import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const det = process.env.DET_BIN ?? "det";

function hook(name: string, event: object): Promise<{ blocked: boolean; reason: string }> {
  return new Promise((done) => {
    const child = spawn(det, [name], { stdio: ["pipe", "ignore", "pipe"] });
    let reason = "";
    child.stderr.on("data", (chunk) => (reason += chunk));
    child.on("close", (code) => done({ blocked: code === 2, reason: reason.trim() }));
    child.stdin.end(JSON.stringify(event));
  });
}

function proposed(path: string, input: any): string {
  if (typeof input.content === "string") return input.content;
  let text = existsSync(path) ? readFileSync(path, "utf8") : "";
  for (const edit of input.edits ?? []) text = text.replace(edit.oldText, () => edit.newText);
  return text;
}

export default function (pi: ExtensionAPI) {
  let keptWorking = false;

  pi.on("input", async (event, ctx) => {
    keptWorking = false;
    if (event.source !== "extension") await hook("prompt", { cwd: ctx.cwd });
  });

  pi.on("tool_call", async (event, ctx) => {
    if (event.toolName !== "write" && event.toolName !== "edit") return;
    const path = resolve(ctx.cwd, (event.input as any).path);
    const tool_input = { file_path: path, content: proposed(path, event.input) };
    const { blocked, reason } = await hook("guard", {
      cwd: ctx.cwd,
      tool_use_id: event.toolCallId,
      tool_input,
    });
    if (blocked) return { block: true, reason };
  });

  pi.on("tool_result", async (event, ctx) => {
    const edits = event.toolName === "write" || event.toolName === "edit";
    if (edits && event.isError) return;
    const file_path = edits ? resolve(ctx.cwd, (event.input as any).path) : undefined;
    const { blocked, reason } = await hook(edits ? "edited" : "shell", {
      cwd: ctx.cwd,
      tool_use_id: event.toolCallId,
      tool_input: { file_path },
    });
    if (blocked) {
      return { content: [...event.content, { type: "text", text: reason }], isError: true };
    }
  });

  pi.on("agent_before_settle", async (event, ctx) => {
    const { blocked, reason } = await hook("stop", { cwd: ctx.cwd, stop_hook_active: keptWorking });
    if (!blocked) return;
    keptWorking = true;
    return {
      entries: [
        ...event.entries,
        { type: "custom_message", customType: "det", content: reason, display: true },
      ],
      continue: true,
    };
  });
}
