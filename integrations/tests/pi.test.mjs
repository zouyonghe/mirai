import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import mirai from "../pi/mirai.js";

test("Pi sends only lifecycle metadata and ignores intermediate agent_end", async (t) => {
  const previous = process.env.HOME;
  const previousTerminal = process.env.HC_TERMINAL_ID;
  const previousSocket = process.env.HC_TERMINAL_SOCKET;
  delete process.env.HC_TERMINAL_ID;
  delete process.env.HC_TERMINAL_SOCKET;
  const home = await mkdtemp(join(tmpdir(), "mirai-pi-"));
  process.env.HOME = home;
  const requests = [];
  const server = createServer(async (req, res) => {
    let raw = "";
    for await (const chunk of req) raw += chunk;
    requests.push([req.url, req.headers["x-mirai-token"], JSON.parse(raw)]);
    res.writeHead(200).end();
  });
  t.after(async () => {
    server.close();
    if (previousTerminal === undefined) delete process.env.HC_TERMINAL_ID;
    else process.env.HC_TERMINAL_ID = previousTerminal;
    if (previousSocket === undefined) delete process.env.HC_TERMINAL_SOCKET;
    else process.env.HC_TERMINAL_SOCKET = previousSocket;
    if (previous === undefined) delete process.env.HOME;
    else process.env.HOME = previous;
    await rm(home, { recursive: true, force: true });
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const handlers = new Map();
  mirai({ on: (event, handler) => handlers.set(event, handler) });
  const ctx = { cwd: "/fixture", sessionManager: { getSessionId: () => "test-session" } };
  const emit = (event) => handlers.get(event)({ prompt: "private", messages: ["secret"] }, ctx);
  assert.equal(handlers.has("agent_end"), false);
  await emit("session_start"); // No runtime file must not interrupt Pi.
  await mkdir(join(home, ".mirai"));
  const events = ["session_start", "agent_start", "agent_settled", "session_shutdown"];
  process.env.HC_TERMINAL_SOCKET = join(home, ".local/state/herdr-core/default/default.sock");
  for (const event of events) {
    process.env.HC_TERMINAL_ID = event === "agent_start" ? "t7" : "remote/t7";
    await writeFile(join(home, ".mirai/runtime.json"), JSON.stringify({ port: server.address().port, token: event }));
    await emit(event);
  }
  await writeFile(join(home, ".mirai/runtime.json"), "invalid JSON");
  await emit("agent_start");
  await writeFile(join(home, ".mirai/runtime.json"), JSON.stringify({ port: 65536, token: "bad" }));
  await emit("agent_settled");
  assert.equal(requests.length, events.length);
  for (const [index, [url, token, body]] of requests.entries()) {
    assert.equal(url, "/hook");
    assert.equal(token, events[index]);
    assert.ok(Number.isSafeInteger(body.timestamp_ms));
    assert.deepEqual(body, {
      agent: "pi", event: events[index], ppid: process.pid, cwd: "/fixture",
      timestamp_ms: body.timestamp_ms, payload: { session_id: "test-session" },
      ...(events[index] === "agent_start" ? { herdr_terminal: "t7" } : {}),
    });
  }
});
