// Optional Pi extension: pi -e /absolute/path/to/mirai.js
import { readFile } from "node:fs/promises";
import { request } from "node:http";
import { homedir } from "node:os";
import { join } from "node:path";

export default function mirai(pi) {
  // agent_end is not final: a retry, compaction or queued follow-up can still run.
  for (const event of ["session_start", "agent_start", "agent_settled", "session_shutdown"]) {
    pi.on(event, async (_event, ctx) => {
      try {
        const signal = AbortSignal.timeout(100);
        const session_id = ctx.sessionManager.getSessionId();
        if (!session_id) return;
        // Re-read on every transition: Mirai rotates its port and token on restart.
        const file = join(homedir(), ".mirai", "runtime.json");
        const { port, token } = JSON.parse(await readFile(file, { encoding: "utf8", signal }));
        if (!Number.isInteger(port) || port < 1 || port > 65535 || !token) return;
        const terminal = process.env.HC_TERMINAL_ID;
        const localCore = join(homedir(), ".local/state/herdr-core/default/default.sock");
        const body = JSON.stringify({
          agent: "pi", event, ppid: process.pid, cwd: ctx.cwd,
          herdr_terminal: process.env.HC_TERMINAL_SOCKET === localCore && /^t[a-z0-9]{1,16}$/.test(terminal)
            ? terminal : undefined,
          timestamp_ms: Date.now(), payload: { session_id },
        });
        await new Promise((resolve, reject) => {
          const req = request({
            hostname: "127.0.0.1", port, path: "/hook", method: "POST", agent: false, signal,
            headers: { "Content-Type": "application/json", "X-Mirai-Token": token },
          }, (res) => {
            res.on("error", reject).resume();
            resolve();
          });
          req.on("error", reject).end(body);
        });
      } catch {
        // Reporting is best-effort. Never block a turn on an unavailable Mirai instance.
      }
    });
  }
}
