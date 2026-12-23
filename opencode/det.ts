import { spawn } from "node:child_process";
import { realpathSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const det = join(dirname(realpathSync(fileURLToPath(import.meta.url))), "..", "det");

function hook(name: string, event: object): Promise<{ blocked: boolean; reason: string }> {
  return new Promise((done) => {
    const child = spawn(det, [name], { stdio: ["pipe", "ignore", "pipe"] });
    let reason = "";
    child.stderr.on("data", (chunk) => (reason += chunk));
    child.on("close", (code) => done({ blocked: code === 2, reason: reason.trim() }));
    child.stdin.end(JSON.stringify(event));
  });
}

export default {
  id: "det",
  async setup(ctx: any) {
    const cwd = ctx.location.directory;
    const edits = (tool: string) => tool === "write" || tool === "edit";
    const toolInput = (input: any) => ({
      file_path: resolve(cwd, input.path),
      content: input.content,
      old_string: input.oldString,
      new_string: input.newString,
      replace_all: input.replaceAll,
    });
    let keptWorking = false;
    let ownPrompt = false;

    ctx.session.hook("prompt", async () => {
      if (ownPrompt) {
        ownPrompt = false;
        return;
      }
      keptWorking = false;
      await hook("prompt", { cwd });
    });

    ctx.tool.hook("execute.before", async (event: any) => {
      if (event.tool === "patch") {
        throw new Error("[det] the patch tool is not checked: use the edit or write tool");
      }
      if (!edits(event.tool)) return;
      const { blocked, reason } = await hook("guard", { cwd, tool_input: toolInput(event.input) });
      if (blocked) throw new Error(reason);
    });

    ctx.tool.hook("execute.after", async (event: any) => {
      if (edits(event.tool) && event.status !== "completed") return;
      const { blocked, reason } = await hook(edits(event.tool) ? "edited" : "shell", {
        cwd,
        tool_input: edits(event.tool) ? toolInput(event.input) : {},
      });
      if (blocked && event.result) {
        event.result.content = [...(event.result.content ?? []), { type: "text", text: reason }];
      }
    });

    (async () => {
      const finished = ctx.event.subscribe({ types: ["session.execution.succeeded"] });
      for await (const event of finished) {
        const { blocked, reason } = await hook("stop", { cwd, stop_hook_active: keptWorking });
        if (!blocked) continue;
        keptWorking = true;
        ownPrompt = true;
        await ctx.session.prompt({ sessionID: event.data.sessionID, text: reason });
      }
    })();
  },
};
