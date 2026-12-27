<p align="center">
  <img src="src-tauri/icons/128x128.png" width="80" alt="">
</p>
<h1 align="center">Mirai</h1>
<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
<p align="center"><strong>See which coding agent needs your approval from the macOS menu bar.</strong></p>
<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#connect-your-agents">Connect your agents</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="#development">Development</a>
</p>

Running several OpenCode and Claude Code sessions at once? Press <kbd>⌃</kbd> + <kbd>⌘</kbd> + <kbd>M</kbd> to see each session’s project, Git branch, and status. The **Attention Queue** shows requests waiting for your decision.

<p align="center">
  <img src="docs/mirai-demo.png" width="372" alt="Mirai demo: mirai is waiting for permission to run cargo test, api-server is working, and docs has finished">
</p>

In this demo, `mirai` is waiting for permission to run `cargo test`. Click **Focus** to bring the terminal app forward, then review the command in the original session. **Mirai never approves requests for you.**

## Quick start

On macOS, install Node.js, pnpm, Rust, and the Xcode Command Line Tools. See [Tauri’s prerequisites](https://v2.tauri.app/start/prerequisites/) for setup instructions.

```sh
git clone https://github.com/zouyonghe/mirai.git
cd mirai
pnpm install --frozen-lockfile
pnpm tauri dev
```

Click the Mirai menu bar icon or press `⌃⌘M` to open the panel. Start a local agent session and look for it under **Live Sessions**.

**Want to preview the interface first?** After installing the frontend dependencies, run `pnpm dev` and open [localhost:1420](http://localhost:1420). The browser preview uses sample data, so you can try it without Rust or a running agent. Press `Ctrl+C` to free the port before starting the desktop app.

## Connect your agents

| Agent | Setup | What you’ll see |
| --- | --- | --- |
| OpenCode | Start the local service. Mirai reads `~/.local/state/opencode/service.json` and connects in read-only mode. | Session status, pending approvals, and connection health |
| Claude Code | Enable **Auto Watch** to discover processes. Install the hooks below for session events. | Process presence by default, plus tool calls and approval events with hooks installed |
| Pi | Enable Auto Watch. Optionally load the extension below. | Process presence; the extension reports running, idle, and exited sessions. |
| Codex CLI, Gemini CLI, GitHub Copilot CLI, Kiro CLI, Cursor Agent | Enable Auto Watch. | Process discovery only, not approval tracking. |
| [Herdr](https://github.com/herdrdev/herdr) / Herdr Core | Detected as a host, not another agent. | Bind Herdr.app manually when a detached Core cannot identify a window. |

### Optional Pi extension

Start Mirai, then run this from the repository root. From another project, pass the absolute path to the extension instead.

~~~sh
pi -e "$PWD/integrations/pi/mirai.js"
~~~

Restart Pi without `-e` to disable it. The extension reports local session metadata, not prompts, tool arguments or approvals. See [adapter coverage](docs/AGENT_ADAPTERS.md) (Chinese).

### Install Claude Code hooks

1. Open **Sync Hooks** and review the proposed changes to `~/.claude/settings.json`.
2. Select **Backup & Install**. Mirai backs up existing settings to `~/.mirai/backups/` and preserves other hooks.
3. Start a new Claude Code session and trigger a tool call. Watch the session status change in Mirai. You can remove Mirai’s hooks from the same panel.

Mirai stores preferences in `~/.mirai/settings.json`. Enable **Lock-Screen Privacy** in **Settings** to hide project names and tool details in system notifications.

## Troubleshooting

**Why can I see a session but no approval details?** Process discovery only confirms that an agent is running. If Claude Code shows **Process only**, check the hook installation. If OpenCode is offline, check that its local service is running and the service file exists. Keep the file private: it may contain connection credentials.

**Why do I still need to find the right tab after clicking Focus?** Mirai may only be able to activate the terminal app. Check the project and branch before responding, especially when several sessions share a window.

> [!IMPORTANT]
> If Mirai is reconnecting or an approval status is uncertain, check the original terminal. OpenCode recovery after sleep or service restarts, Claude Code session deduplication, and terminal focus still need testing on real devices. See the [implementation review](docs/IMPLEMENTATION_REVIEW.md) (Chinese).

## Development

The [probes](src-tauri/src/probes/) collect local process information, OpenCode events, and Claude Code hook events. The [Rust engine](src-tauri/src/engine/) combines them into session snapshots for the [React panel](src/App.tsx). See the [design notes](docs/DESIGN.md) (Chinese) for details.

```sh
# Type-check and build the frontend
pnpm build

# Prepare the hook helper before running Rust tests directly
bash scripts/build-ping.sh debug
cargo test --workspace --locked --manifest-path src-tauri/Cargo.toml

# Build a debug app for macOS
pnpm tauri build --debug --bundles app
```

To measure CPU, RSS, and file descriptors on macOS, run `python3 scripts/stability_probe.py --help`. See the [stability guide](docs/STABILITY.md) (Chinese) for the 8-hour run and WebView accounting.

When reporting a problem, include your macOS and agent versions, steps to reproduce it, and what you saw in Mirai and the terminal. Redact private project names, paths, and command arguments from screenshots.
