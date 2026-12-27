use crate::engine::model::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub struct ProcessProbe {
    sys: System,
    known_alive: HashSet<(u32, u64)>,
    herdr_targets: HashMap<(u32, u64), String>,
}

impl ProcessProbe {
    pub fn new() -> Self {
        Self {
            sys: System::new(),
            known_alive: HashSet::new(),
            herdr_targets: HashMap::new(),
        }
    }

    pub fn scan(&mut self) -> Vec<NormalizedEvent> {
        let now_ms = now_millis();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet),
        );

        let mut events = Vec::new();
        let mut current_alive: HashSet<(u32, u64)> = HashSet::new();

        for (pid, proc) in self.sys.processes() {
            let pid_u32 = pid.as_u32();
            let started_at = proc.start_time().saturating_mul(1000);
            let Some((agent_type, role)) = classify_process(proc) else {
                // A classification miss is not evidence of a tracked process exiting.
                if self.known_alive.contains(&(pid_u32, started_at)) {
                    current_alive.insert((pid_u32, started_at));
                }
                continue;
            };
            current_alive.insert((pid_u32, started_at));

            let cwd = proc.cwd().map(|p| p.to_string_lossy().to_string());
            let git_branch = cwd.as_deref().and_then(read_git_branch);
            let window_ref = resolve_host_window(pid_u32, |pid| process_info(&self.sys, pid));

            events.push(NormalizedEvent::ProcessHeartbeat {
                agent_type,
                role,
                pid: pid_u32,
                started_at,
                cwd,
                git_branch,
                window_ref,
                seen_at: now_ms,
            });
        }

        // Emit ProcessExited for any previously tracked process that disappeared
        for &(pid_u32, started_at) in &self.known_alive {
            if !current_alive.contains(&(pid_u32, started_at)) {
                events.push(NormalizedEvent::ProcessExited {
                    pid: pid_u32,
                    started_at,
                    exited_at: now_ms,
                });
            }
        }

        self.herdr_targets
            .retain(|key, _| current_alive.contains(key));
        self.known_alive = current_alive;
        events
    }

    /// Look up process start_time by PID (used by hook server to bind Hook events to exact ProcessInstance)
    pub fn lookup_pid_info(&mut self, pid_u32: u32) -> Option<(u64, WindowRef)> {
        let pid = Pid::from_u32(pid_u32);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet),
        );
        let proc = self.sys.process(pid)?;
        let started_at = proc.start_time().saturating_mul(1000);
        let wref = resolve_host_window(pid_u32, |pid| process_info(&self.sys, pid));
        Some((started_at, wref))
    }

    pub fn register_herdr(&mut self, pid: u32, start: u64, id: Option<&str>) {
        if let Some(id) = id.filter(|id| super::herdr::valid_id(id)) {
            self.herdr_targets.insert((pid, start), id.to_owned());
        }
    }

    pub fn herdr_targets(&self) -> Vec<(u32, u64, String)> {
        self.herdr_targets
            .iter()
            .map(|(&(pid, start), id)| (pid, start, id.clone()))
            .collect()
    }

    /// Pi posts directly from the agent process. Never attach its session to an unrelated PID.
    pub fn lookup_pi(&mut self, pid: u32) -> Option<(u32, u64, WindowRef)> {
        let (started_at, host) = self.lookup_pid_info(pid)?;
        let process = self.sys.process(Pid::from_u32(pid))?;
        if classify_process(process) != Some((AgentType::Pi, ProcessRole::StandaloneAgent)) {
            return None;
        }
        self.known_alive.insert((pid, started_at));
        Some((pid, started_at, host))
    }

    pub fn lookup_hook_pid_info(&mut self, ancestor_pids: &[u32]) -> Option<(u32, u64, WindowRef)> {
        if ancestor_pids.is_empty() {
            return None;
        }
        let find = |sys: &System| resolve_hook_process(ancestor_pids, |pid| process_info(sys, pid));
        let mut found = find(&self.sys);
        if found.is_none() {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing()
                    .with_cmd(UpdateKind::OnlyIfNotSet)
                    .with_exe(UpdateKind::OnlyIfNotSet),
            );
            found = find(&self.sys);
        }
        let (pid, window_ref) = found?;
        let process = self.sys.process(Pid::from_u32(pid))?;
        let started_at = process.start_time().saturating_mul(1000);
        self.known_alive.insert((pid, started_at));
        Some((pid, started_at, window_ref))
    }
}

/// P1-1: Strict process role classification to avoid false positives & duplicate placeholders
pub fn classify_process(proc: &Process) -> Option<(AgentType, ProcessRole)> {
    let name = proc.name().to_string_lossy().to_lowercase();
    let exe = proc
        .exe()
        .map(|p| p.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    classify_command(&name, &exe, proc.cmd())
}

fn classify_command(
    name: &str,
    exe: &str,
    args: &[std::ffi::OsString],
) -> Option<(AgentType, ProcessRole)> {
    if exe.ends_with("/herdr.app/contents/macos/herdr") {
        return Some((AgentType::Herdr, ProcessRole::HostApp));
    }
    let first = args.get(1).and_then(|v| v.to_str()).unwrap_or_default();
    let is_node = matches!(name, "node" | "node.exe" | "bun");
    // Pi sets process.title = "pi". Otherwise match launchers, not prompt arguments.
    let title = args
        .first()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .trim();
    let entry = if is_node { first } else { "" };
    let launcher = if is_node { title } else { name };
    let cli = if launcher == "pi"
        || entry.ends_with("/bin/pi")
        || entry.ends_with("/@earendil-works/pi-coding-agent/dist/bundle/cli.js")
        || entry.ends_with("/@earendil-works/pi-coding-agent/dist/cli.js")
        || entry.ends_with("/@mariozechner/pi-coding-agent/dist/cli.js")
    {
        Some(AgentType::Pi)
    } else if name == "kiro-cli-chat" || (name == "kiro-cli" && matches!(first, "" | "chat")) {
        Some(AgentType::KiroCli)
    } else if launcher == "cursor-agent" || entry.ends_with("/bin/cursor-agent") {
        Some(AgentType::CursorAgent)
    } else if launcher == "copilot"
        || entry.ends_with("/@github/copilot/index.js")
        || entry.ends_with("/bin/copilot")
    {
        Some(AgentType::CopilotCli)
    } else if launcher == "gemini"
        || entry.ends_with("/@google/gemini-cli/bundle/gemini.js")
        || entry.ends_with("/@google/gemini-cli/dist/index.js")
        || entry.ends_with("/bin/gemini")
    {
        Some(AgentType::GeminiCli)
    } else {
        None
    };
    if let Some(agent) = cli {
        let command = if is_node && entry.starts_with('/') {
            args.get(2).and_then(|v| v.to_str()).unwrap_or_default()
        } else {
            first
        };
        if matches!(command, "mcp-server" | "--help" | "--version" | "-V") {
            return None;
        }
        return Some((agent, ProcessRole::StandaloneAgent));
    }
    let cmd_str = args
        .iter()
        .map(|s| s.to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    // A real agent may live under a directory named "mirai".
    if matches!(
        name,
        "mirai" | "mirai-ping" | "mirai.exe" | "mirai-ping.exe"
    ) {
        return None;
    }
    if exe.contains("antigravity") || cmd_str.contains("antigravity") {
        return None;
    }

    // OpenCode classification (verified against opencode v2.6.7 on macOS)
    if name.contains("opencode") || exe.contains("opencode") || cmd_str.contains("/opencode/") {
        if cmd_str.contains("opencode-pty") || name.contains("opencode-pty") {
            return Some((AgentType::OpenCode, ProcessRole::Helper));
        }
        if cmd_str.contains("/mcp/") || cmd_str.contains("mcp-server") {
            return Some((AgentType::OpenCode, ProcessRole::McpChild));
        }
        if cmd_str.contains("serve") && cmd_str.contains("--service") {
            return Some((AgentType::OpenCode, ProcessRole::ServerDaemon));
        }
        if name == "opencode" || name == "opencode.exe" || exe.ends_with("/opencode") {
            return Some((AgentType::OpenCode, ProcessRole::TuiClient));
        }
        return None;
    }

    // Claude Code classification (verified against claude 2.1.330)
    if name == "claude"
        || exe.ends_with("/claude")
        || (name == "node" && cmd_str.contains("@anthropic-ai/claude-code"))
    {
        if cmd_str.contains("mcp") {
            return Some((AgentType::ClaudeCode, ProcessRole::McpChild));
        }
        return Some((AgentType::ClaudeCode, ProcessRole::StandaloneAgent));
    }

    // Codex CLI (exclude Chrome extension host)
    if (name == "codex" || exe.ends_with("/codex"))
        && !matches!(first, "app-server" | "mcp-server" | "--version" | "--help")
        && !exe.contains("/chatgpt.app/contents/")
        && !cmd_str.contains("chrome-extension")
        && !cmd_str.contains("extension-host")
    {
        return Some((AgentType::CodexCli, ProcessRole::StandaloneAgent));
    }

    if exe.ends_with("/gemini") {
        return Some((AgentType::GeminiCli, ProcessRole::StandaloneAgent));
    }

    None
}

// Read only the requested PID from the shared process snapshot, not every command line.
struct ProcessInfo {
    parent: Option<u32>,
    name: String,
    exe: String,
    claude_node: bool,
}

fn process_info(sys: &System, pid: u32) -> Option<ProcessInfo> {
    let process = sys.process(Pid::from_u32(pid))?;
    let name = process.name().to_string_lossy().to_lowercase();
    let claude_node = name == "node"
        && process.cmd().iter().any(|arg| {
            arg.to_string_lossy()
                .to_lowercase()
                .contains("@anthropic-ai/claude-code")
        });
    Some(ProcessInfo {
        parent: process.parent().map(|pid| pid.as_u32()),
        name,
        exe: process
            .exe()
            .map(|exe| exe.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        claude_node,
    })
}

fn resolve_host_window(start_pid: u32, lookup: impl Fn(u32) -> Option<ProcessInfo>) -> WindowRef {
    let mut cur = Some(start_pid);
    let mut depth = 0;
    let mut detached_host = None;

    while let Some(pid) = cur {
        if depth > 12 {
            break;
        }
        depth += 1;

        let Some(info) = lookup(pid) else {
            break;
        };
        let low_name = info.name;
        let low_exe = info.exe;

        // Above a persistent server, a terminal may only have started the server.
        let herdr_app = low_exe.ends_with("/herdr.app/contents/macos/herdr");
        if detached_host.is_some()
            && !herdr_app
            && !matches!(low_name.as_str(), "herdr-core" | "herdr")
        {
            break;
        }
        let desktop = if herdr_app {
            Some(("Herdr", "dev.herdr.app"))
        } else if low_exe.ends_with("/kiro.app/contents/macos/electron") {
            Some(("Kiro", "dev.kiro.desktop"))
        } else {
            None
        };
        if let Some((app, bundle)) = desktop {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some(app.into()),
                bundle_or_exe: Some(bundle.into()),
                ..WindowRef::default()
            };
        }
        if matches!(low_name.as_str(), "herdr-core" | "herdr") {
            // A detached server can have many clients. Don't guess a terminal window.
            detached_host = Some(if low_name == "herdr-core" {
                "Herdr Core"
            } else {
                "Herdr"
            });
        }
        if low_exe.contains("warp.app") || low_name == "warp" {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some("Warp".to_string()),
                bundle_or_exe: Some("dev.warp.Warp-Stable".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("iterm.app") || low_name.contains("iterm2") {
            return WindowRef {
                level: FocusLevel::L2,
                app_name: Some("iTerm2".to_string()),
                bundle_or_exe: Some("com.googlecode.iterm2".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("/terminal.app/") || low_name == "terminal" {
            return WindowRef {
                level: FocusLevel::L2,
                app_name: Some("Terminal".to_string()),
                bundle_or_exe: Some("com.apple.Terminal".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("ghostty.app") || low_name == "ghostty" {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some("Ghostty".to_string()),
                bundle_or_exe: Some("com.mitchellh.ghostty".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("cursor.app") {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some("Cursor".to_string()),
                bundle_or_exe: Some("com.todesktop.230313mzl4w4u92".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("visual studio code.app") || low_name == "code" {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some("VS Code".to_string()),
                bundle_or_exe: Some("com.microsoft.VSCode".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }
        if low_exe.contains("wezterm.app") || low_name.contains("wezterm") {
            return WindowRef {
                level: FocusLevel::L1,
                app_name: Some("WezTerm".to_string()),
                bundle_or_exe: Some("com.github.wez.wezterm".to_string()),
                window_id: None,
                tab_hint: None,
                ambiguous: false,
            };
        }

        cur = info.parent;
        if cur == Some(pid) || cur == Some(0) || cur == Some(1) {
            break;
        }
    }

    WindowRef {
        app_name: detached_host.map(str::to_owned),
        ..WindowRef::default()
    }
}

fn resolve_hook_process(
    ancestor_pids: &[u32],
    lookup: impl Fn(u32) -> Option<ProcessInfo>,
) -> Option<(u32, WindowRef)> {
    ancestor_pids.iter().find_map(|&pid| {
        let info = lookup(pid)?;
        let is_claude = info.name == "claude" || info.exe.ends_with("/claude") || info.claude_node;
        is_claude.then(|| (pid, resolve_host_window(pid, &lookup)))
    })
}

/// Read current git branch directly from .git/HEAD (supports git worktrees too!)
pub fn read_git_branch(cwd: &str) -> Option<String> {
    let mut dir = Path::new(cwd);
    for _ in 0..8 {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            return parse_head_file(&dot_git.join("HEAD"));
        } else if dot_git.is_file() {
            // Worktree `.git` file contains `gitdir: /path/to/worktree/gitdir`
            if let Ok(content) = fs::read_to_string(&dot_git) {
                if let Some(rest) = content.trim().strip_prefix("gitdir:") {
                    let git_dir = Path::new(rest.trim());
                    let head_path = if git_dir.is_absolute() {
                        git_dir.join("HEAD")
                    } else {
                        dir.join(git_dir).join("HEAD")
                    };
                    return parse_head_file(&head_path);
                }
            }
        }
        dir = dir.parent()?;
    }
    None
}

fn parse_head_file(head_path: &Path) -> Option<String> {
    let content = fs::read_to_string(head_path).ok()?;
    let trimmed = content.trim();
    if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(branch.to_string())
    } else if trimmed.len() >= 7 {
        Some(trimmed[..7].to_string())
    } else {
        None
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod hook_process_tests {
    use super::*;

    #[test]
    fn detects_agent_entrypoints_but_not_mentions_in_prompts() {
        let cases = [
            ("node", "pi", "", "pi"),
            ("node", "node", "/usr/local/bin/pi", "pi"),
            (
                "node",
                "node",
                "/lib/@earendil-works/pi-coding-agent/dist/bundle/cli.js",
                "pi",
            ),
            (
                "node",
                "node",
                "/lib/@mariozechner/pi-coding-agent/dist/cli.js",
                "pi",
            ),
            (
                "node",
                "node",
                "/lib/@google/gemini-cli/bundle/gemini.js",
                "gemini_cli",
            ),
            (
                "node",
                "node",
                "/lib/@github/copilot/index.js",
                "copilot_cli",
            ),
            ("copilot", "copilot", "", "copilot_cli"),
            ("kiro-cli-chat", "kiro-cli-chat", "", "kiro_cli"),
            ("cursor-agent", "cursor-agent", "", "cursor_agent"),
            ("codex", "codex", "", "codex_cli"),
            ("gemini", "gemini", "", "gemini_cli"),
            ("claude", "claude", "", "claude_code"),
            ("node", "node", "./pi.js", ""),
            ("node", "node", "--eval", ""),
            ("node", "gemini", "", "gemini_cli"),
            ("node", "copilot", "", "copilot_cli"),
            ("node", "cursor-agent", "", "cursor_agent"),
            ("node", "node", "--print", ""),
            ("kiro-cli", "kiro-cli", "doctor", ""),
            ("node", "node", "--require", ""),
            ("node", "node", "-e", ""),
            ("node", "node", "/tmp/pi", ""),
            ("bash", "bash", "/usr/local/bin/pi", ""),
            ("copilot-language-server", "copilot-language-server", "", ""),
            ("codex", "codex", "app-server", ""),
            ("codex", "codex", "mcp-server", ""),
            ("herdr-core", "herdr-core", "", ""),
            ("herdr", "herdr", "agent", ""),
        ];
        for (name, argv0, entry, expected) in cases {
            let args = [
                argv0.into(),
                entry.into(),
                "/lib/@google/gemini-cli/bundle/gemini.js".into(),
            ];
            let actual = classify_command(name, name, &args);
            assert_eq!(
                actual.map(|(agent, _)| agent.as_str()).unwrap_or(""),
                expected,
                "{name}: {entry}"
            );
        }
    }

    #[test]
    fn herdr_server_launcher_is_not_the_active_client() {
        for (launcher, expected) in [("warp", FocusLevel::None), ("herdr", FocusLevel::L1)] {
            let host = resolve_host_window(10, |pid| {
                let (name, parent, exe) = match pid {
                    10 => ("node", Some(9), "/bin/node"),
                    9 => ("herdr-core", Some(8), "/bin/herdr-core"),
                    8 if launcher == "herdr" => (
                        launcher,
                        None,
                        "/applications/herdr.app/contents/macos/herdr",
                    ),
                    8 => (launcher, None, "/applications/warp.app/contents/macos/warp"),
                    _ => return None,
                };
                Some(ProcessInfo {
                    parent,
                    name: name.into(),
                    exe: exe.into(),
                    claude_node: false,
                })
            });
            assert_eq!(host.level, expected);
            assert_eq!(
                host.app_name.as_deref(),
                Some(if launcher == "herdr" {
                    "Herdr"
                } else {
                    "Herdr Core"
                })
            );
        }
    }

    #[test]
    fn detached_herdr_core_is_not_proof_of_a_gui_window() {
        for (exe, level, app) in [
            (
                "/applications/herdr.app/contents/macos/herdr",
                FocusLevel::L1,
                "Herdr",
            ),
            (
                "/applications/kiro.app/contents/macos/electron",
                FocusLevel::L1,
                "Kiro",
            ),
            ("/home/bin/herdr-core", FocusLevel::None, "Herdr Core"),
            ("/home/bin/herdr", FocusLevel::None, "Herdr"),
        ] {
            let host = resolve_host_window(10, |pid| {
                Some(ProcessInfo {
                    parent: (pid == 10).then_some(9),
                    name: if pid == 10 {
                        "node".into()
                    } else {
                        exe.rsplit('/').next().unwrap().into()
                    },
                    exe: if pid == 10 {
                        "/bin/node".into()
                    } else {
                        exe.into()
                    },
                    claude_node: false,
                })
            });
            assert_eq!(host.level, level);
            assert_eq!(host.app_name.as_deref(), Some(app));
        }
    }

    #[test]
    fn missing_hook_ancestors_do_not_trigger_a_full_scan() {
        let mut probe = ProcessProbe::new();
        assert!(probe.lookup_hook_pid_info(&[]).is_none());
        assert!(probe.sys.processes().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hook_only_process_exits_before_first_scan() {
        let dir = std::env::temp_dir().join(format!(
            "mirai-probe-{}-{}",
            std::process::id(),
            now_millis()
        ));
        fs::create_dir(&dir).unwrap();
        let fixture = dir.join("claude");
        fs::copy("/bin/sleep", &fixture).unwrap();
        let mut child = std::process::Command::new(fixture)
            .arg("10")
            .spawn()
            .unwrap();
        let pid = child.id();
        let mut probe = ProcessProbe::new();
        let found = probe.lookup_hook_pid_info(&[pid]);
        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
        let (_, start, _) = found.expect("fixture not identified");
        assert!(probe.scan().iter().any(|event| matches!(event,
            NormalizedEvent::ProcessExited { pid: exited, started_at, .. }
                if *exited == pid && *started_at == start
        )));
    }

    #[test]
    fn resolves_claude_ancestor_and_host_instead_of_transient_shell() {
        let found = resolve_hook_process(&[500, 400, 300], |pid| {
            let (parent, name) = match pid {
                500 => (400, "sh"),
                400 => (300, "claude"),
                300 => (200, "iterm2"),
                _ => panic!("unexpected lookup for pid {pid}"),
            };
            Some(ProcessInfo {
                parent: Some(parent),
                name: name.into(),
                exe: String::new(),
                claude_node: false,
            })
        })
        .unwrap();
        assert_eq!(found.0, 400);
        assert_eq!(found.1.level, FocusLevel::L2);
        assert_eq!(found.1.app_name.as_deref(), Some("iTerm2"));
    }
}
