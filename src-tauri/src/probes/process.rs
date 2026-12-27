use crate::engine::model::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub struct ProcessProbe {
    sys: System,
    known_alive: HashSet<(u32, u64)>,
}

impl ProcessProbe {
    pub fn new() -> Self {
        Self {
            sys: System::new(),
            known_alive: HashSet::new(),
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

        // Build parent lookup map for host app resolution
        let parent_map: HashMap<u32, (Option<u32>, String, String, String)> = self
            .sys
            .processes()
            .iter()
            .map(|(pid, proc)| {
                let ppid = proc.parent().map(|p| p.as_u32());
                let name = proc.name().to_string_lossy().to_string();
                let exe = proc
                    .exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                let cmd = proc
                    .cmd()
                    .iter()
                    .map(|arg| arg.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ");
                (pid.as_u32(), (ppid, name, exe, cmd))
            })
            .collect();

        for (pid, proc) in self.sys.processes() {
            let Some((agent_type, role)) = classify_process(proc) else {
                continue;
            };
            let pid_u32 = pid.as_u32();
            let started_at = proc.start_time().saturating_mul(1000);
            current_alive.insert((pid_u32, started_at));

            let cwd = proc.cwd().map(|p| p.to_string_lossy().to_string());
            let git_branch = cwd.as_deref().and_then(read_git_branch);
            let window_ref = resolve_host_window(pid_u32, &parent_map);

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

        self.known_alive = current_alive;
        events
    }

    /// Look up process start_time by PID (used by hook server to bind Hook events to exact ProcessInstance)
    pub fn lookup_pid_info(&mut self, pid_u32: u32) -> Option<(u64, WindowRef)> {
        let pid = Pid::from_u32(pid_u32);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            false,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet),
        );
        let parent_map: HashMap<u32, (Option<u32>, String, String, String)> = self
            .sys
            .processes()
            .iter()
            .map(|(p, proc)| {
                (
                    p.as_u32(),
                    (
                        proc.parent().map(|pp| pp.as_u32()),
                        proc.name().to_string_lossy().to_string(),
                        proc.exe()
                            .map(|e| e.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        proc.cmd()
                            .iter()
                            .map(|arg| arg.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                )
            })
            .collect();

        let proc = self.sys.process(pid)?;
        let started_at = proc.start_time().saturating_mul(1000);
        let wref = resolve_host_window(pid_u32, &parent_map);
        Some((started_at, wref))
    }

    pub fn lookup_hook_pid_info(&mut self, ancestor_pids: &[u32]) -> Option<(u32, u64, WindowRef)> {
        let find = |sys: &System| {
            let parent_map: HashMap<u32, (Option<u32>, String, String, String)> = sys
                .processes()
                .iter()
                .map(|(pid, proc)| {
                    (
                        pid.as_u32(),
                        (
                            proc.parent().map(|parent| parent.as_u32()),
                            proc.name().to_string_lossy().to_string(),
                            proc.exe()
                                .map(|exe| exe.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            proc.cmd()
                                .iter()
                                .map(|arg| arg.to_string_lossy())
                                .collect::<Vec<_>>()
                                .join(" "),
                        ),
                    )
                })
                .collect();
            resolve_hook_process(ancestor_pids, &parent_map)
        };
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
        Some((pid, process.start_time().saturating_mul(1000), window_ref))
    }
}

/// P1-1: Strict process role classification to avoid false positives & duplicate placeholders
pub fn classify_process(proc: &Process) -> Option<(AgentType, ProcessRole)> {
    let name = proc.name().to_string_lossy().to_lowercase();
    let exe = proc
        .exe()
        .map(|p| p.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let cmd_str = proc
        .cmd()
        .iter()
        .map(|s| s.to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    // Ignore our own Mirai processes and helper apps
    if name.contains("mirai") || exe.contains("mirai") {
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
        && !cmd_str.contains("chrome-extension")
        && !cmd_str.contains("extension-host")
    {
        return Some((AgentType::CodexCli, ProcessRole::StandaloneAgent));
    }

    // Gemini CLI
    if name == "gemini" || exe.ends_with("/gemini") {
        return Some((AgentType::GeminiCli, ProcessRole::StandaloneAgent));
    }

    None
}

fn resolve_host_window(
    start_pid: u32,
    parent_map: &HashMap<u32, (Option<u32>, String, String, String)>,
) -> WindowRef {
    let mut cur = Some(start_pid);
    let mut depth = 0;

    while let Some(pid) = cur {
        if depth > 12 {
            break;
        }
        depth += 1;

        let Some((ppid, name, exe, _)) = parent_map.get(&pid) else {
            break;
        };

        let low_name = name.to_lowercase();
        let low_exe = exe.to_lowercase();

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

        cur = *ppid;
        if cur == Some(pid) || cur == Some(0) || cur == Some(1) {
            break;
        }
    }

    WindowRef::default()
}

fn resolve_hook_process(
    ancestor_pids: &[u32],
    parent_map: &HashMap<u32, (Option<u32>, String, String, String)>,
) -> Option<(u32, WindowRef)> {
    ancestor_pids.iter().find_map(|pid| {
        let (_, name, exe, cmd) = parent_map.get(pid)?;
        let name = name.to_lowercase();
        let exe = exe.to_lowercase();
        let cmd = cmd.to_lowercase();
        let is_claude = name == "claude"
            || exe.ends_with("/claude")
            || (name == "node" && cmd.contains("@anthropic-ai/claude-code"));
        is_claude.then(|| (*pid, resolve_host_window(*pid, parent_map)))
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

#[cfg(test)]
mod hook_process_tests {
    use super::*;

    #[test]
    fn resolves_claude_ancestor_and_host_instead_of_transient_shell() {
        let parents = HashMap::from([
            (
                500,
                (
                    Some(400),
                    "sh".into(),
                    "/bin/sh".into(),
                    "sh -c hook".into(),
                ),
            ),
            (
                400,
                (
                    Some(300),
                    "claude".into(),
                    "/usr/local/bin/claude".into(),
                    "claude".into(),
                ),
            ),
            (
                300,
                (
                    Some(200),
                    "iTerm2".into(),
                    "/Applications/iTerm.app/iTerm2".into(),
                    "".into(),
                ),
            ),
        ]);

        let found = resolve_hook_process(&[500, 400, 300], &parents).unwrap();
        assert_eq!(found.0, 400);
        assert_eq!(found.1.level, FocusLevel::L2);
        assert_eq!(found.1.app_name.as_deref(), Some("iTerm2"));
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
