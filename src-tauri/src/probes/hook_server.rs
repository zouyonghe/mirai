use crate::engine::model::*;
use crate::probes::process::{now_millis, read_git_branch, ProcessProbe};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Serialize)]
struct RuntimeFile {
    port: u16,
    token: String,
}

#[derive(Debug, Deserialize)]
pub struct HookEnvelope {
    pub agent: String,
    pub event: String,
    pub ppid: u32,
    #[serde(default)]
    pub ancestor_pids: Vec<u32>,
    #[serde(default)]
    pub herdr_terminal: Option<String>,
    pub cwd: Option<String>,
    pub timestamp_ms: u64,
    #[serde(default)]
    pub payload: serde_json::Value,
}

#[derive(Clone)]
struct HookServerState {
    token: String,
    tx: mpsc::UnboundedSender<NormalizedEvent>,
    proc_lookup: Arc<Mutex<ProcessProbe>>,
}

pub async fn start_hook_server(
    tx: mpsc::UnboundedSender<NormalizedEvent>,
    proc_lookup: Arc<Mutex<ProcessProbe>>,
) -> Result<u16, Box<dyn std::error::Error + Send + Sync>> {
    let token = generate_token();
    let state = HookServerState {
        token: token.clone(),
        tx,
        proc_lookup,
    };

    let app = Router::new()
        .route("/hook", post(handle_hook))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
    let port = listener.local_addr()?.port();

    write_runtime_file(port, &token)?;

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(port)
}

async fn handle_hook(
    State(state): State<HookServerState>,
    headers: HeaderMap,
    Json(env): Json<HookEnvelope>,
) -> StatusCode {
    let provided = headers
        .get("X-Mirai-Token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided != state.token {
        return StatusCode::UNAUTHORIZED;
    }

    let now = now_millis();
    if env.agent == "pi" {
        return handle_pi(&state, env, now);
    }
    let agent_type = match env.agent.as_str() {
        "claude_code" | "claude" => AgentType::ClaudeCode,
        "opencode" => AgentType::OpenCode,
        "codex_cli" | "codex" => AgentType::CodexCli,
        "gemini_cli" | "gemini" => AgentType::GeminiCli,
        _ => AgentType::Custom,
    };

    let (pid_opt, started_at_opt, window_ref_opt) = if let Ok(mut guard) = state.proc_lookup.lock()
    {
        let found = if agent_type == AgentType::ClaudeCode {
            let found = guard.lookup_hook_pid_info(&env.ancestor_pids);
            if let Some((pid, start, _)) = &found {
                guard.register_herdr(*pid, *start, env.herdr_terminal.as_deref());
            }
            found
        } else if env.ppid > 1 {
            guard
                .lookup_pid_info(env.ppid)
                .map(|(started_at, window_ref)| (env.ppid, started_at, window_ref))
        } else {
            None
        };
        found
            .map(|(pid, started_at, window_ref)| (Some(pid), Some(started_at), Some(window_ref)))
            .unwrap_or((None, None, None))
    } else {
        (None, None, None)
    };

    let session_id = env
        .payload
        .get("session_id")
        .or_else(|| env.payload.get("sessionId"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("ppid-{}", pid_opt.unwrap_or(env.ppid)));

    let tool_name = env
        .payload
        .get("tool_name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let request_id = env
        .payload
        .get("request_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let cwd = env.cwd.clone().or_else(|| {
        env.payload
            .get("cwd")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });
    let git_branch = cwd.as_deref().and_then(read_git_branch);

    let event_name = env
        .payload
        .get("hook_event_name")
        .and_then(|v| v.as_str())
        .unwrap_or(env.event.as_str());

    let notif_type = env
        .payload
        .get("notification_type")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let normalized = match event_name {
        "PermissionRequest" => Some(NormalizedEvent::ApprovalAsked {
            agent_type,
            session_id,
            request_id,
            action: tool_name.clone().unwrap_or_else(|| "Approval".to_string()),
            summary: tool_name.map(|t| format!("Tool: {}", t)),
            is_supplemental: false,
            source: SignalSource::Hook,
            event_id: None,
            conn_gen: None,
            source_seq: None,
            event_at: env.timestamp_ms,
            received_at: now,
            cwd,
            git_branch,
            pid: pid_opt,
            started_at: started_at_opt,
            server_id: None,
        }),
        "Notification" if notif_type == "permission_prompt" => {
            // P1-3: Mark as supplemental reminder so it won't double-count with PermissionRequest!
            Some(NormalizedEvent::ApprovalAsked {
                agent_type,
                session_id,
                request_id,
                action: "Permission".to_string(),
                summary: Some("Waiting for approval".to_string()),
                is_supplemental: true,
                source: SignalSource::Hook,
                event_id: None,
                conn_gen: None,
                source_seq: None,
                event_at: env.timestamp_ms,
                received_at: now,
                cwd,
                git_branch,
                pid: pid_opt,
                started_at: started_at_opt,
                server_id: None,
            })
        }
        "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "UserPromptSubmit" => {
            Some(NormalizedEvent::SessionStateChanged {
                agent_type,
                session_id,
                status: ExecutionStatus::Running,
                source: SignalSource::Hook,
                confidence: Confidence::High,
                event_id: None,
                conn_gen: None,
                source_seq: None,
                event_at: env.timestamp_ms,
                received_at: now,
                title: tool_name.as_ref().map(|t| format!("Running {}", t)),
                tool_name,
                cwd,
                git_branch,
                pid: pid_opt,
                started_at: started_at_opt,
                server_id: None,
                window_ref: window_ref_opt,
                hook_connected: true,
            })
        }
        "Stop" => Some(NormalizedEvent::SessionStateChanged {
            agent_type,
            session_id,
            status: ExecutionStatus::Completed,
            source: SignalSource::Hook,
            confidence: Confidence::High,
            event_id: None,
            conn_gen: None,
            source_seq: None,
            event_at: env.timestamp_ms,
            received_at: now,
            title: None,
            tool_name: None,
            cwd,
            git_branch,
            pid: pid_opt,
            started_at: started_at_opt,
            server_id: None,
            window_ref: window_ref_opt,
            hook_connected: true,
        }),
        "SessionEnd" => Some(NormalizedEvent::SessionStateChanged {
            agent_type,
            session_id,
            status: ExecutionStatus::Exited,
            source: SignalSource::Hook,
            confidence: Confidence::High,
            event_id: None,
            conn_gen: None,
            source_seq: None,
            event_at: env.timestamp_ms,
            received_at: now,
            title: None,
            tool_name: None,
            cwd,
            git_branch,
            pid: pid_opt,
            started_at: started_at_opt,
            server_id: None,
            window_ref: window_ref_opt,
            hook_connected: true,
        }),
        "SessionStart" => Some(NormalizedEvent::SessionStateChanged {
            agent_type,
            session_id,
            status: ExecutionStatus::Idle,
            source: SignalSource::Hook,
            confidence: Confidence::High,
            event_id: None,
            conn_gen: None,
            source_seq: None,
            event_at: env.timestamp_ms,
            received_at: now,
            title: None,
            tool_name: None,
            cwd,
            git_branch,
            pid: pid_opt,
            started_at: started_at_opt,
            server_id: None,
            window_ref: window_ref_opt,
            hook_connected: true,
        }),
        _ => None,
    };

    if let Some(ev) = normalized {
        let _ = state.tx.send(ev);
    }

    StatusCode::OK
}

// Pi's final settlement includes aborted turns. It means idle, not necessarily success.
fn handle_pi(state: &HookServerState, env: HookEnvelope, now: u64) -> StatusCode {
    let status = match env.event.as_str() {
        "session_start" | "agent_settled" => ExecutionStatus::Idle,
        "agent_start" => ExecutionStatus::Running,
        "session_shutdown" => ExecutionStatus::Exited,
        _ => return StatusCode::BAD_REQUEST,
    };
    let Some(id) = env
        .payload
        .get("session_id")
        .and_then(|v| v.as_str())
        .filter(|id| !id.trim().is_empty() && id.len() <= 256)
    else {
        return StatusCode::BAD_REQUEST;
    };
    let process = if env.ppid > 1 {
        state.proc_lookup.lock().ok().and_then(|mut probe| {
            let found = probe.lookup_pi(env.ppid)?;
            probe.register_herdr(found.0, found.1, env.herdr_terminal.as_deref());
            Some(found)
        })
    } else {
        None
    };
    let (pid, started_at, window_ref) = match process {
        Some((pid, start, host)) => (Some(pid), Some(start), Some(host)),
        None => (None, None, None),
    };
    let _ = state.tx.send(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::Pi,
        session_id: id.to_owned(),
        status,
        source: SignalSource::Plugin,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: env.timestamp_ms,
        received_at: now,
        title: None,
        tool_name: None,
        git_branch: env.cwd.as_deref().and_then(read_git_branch),
        cwd: env.cwd,
        pid,
        started_at,
        server_id: None,
        window_ref,
        hook_connected: true,
    });
    StatusCode::OK
}

fn generate_token() -> String {
    let mut bytes = [0u8; 24];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn write_runtime_file(
    port: u16,
    token: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let home = dirs::home_dir().ok_or("no home dir")?;
    let mirai_dir = home.join(".mirai");
    fs::create_dir_all(&mirai_dir)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&mirai_dir, fs::Permissions::from_mode(0o700));
    }

    let path = mirai_dir.join("runtime.json");
    let tmp = mirai_dir.join("runtime.json.tmp");
    let content = serde_json::to_string_pretty(&RuntimeFile {
        port,
        token: token.to_string(),
    })?;
    fs::write(&tmp, content)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }

    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pi_lifecycle_is_not_claude_approval_traffic() {
        use crate::engine::state::StateEngine;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let state = HookServerState {
            token: "test".into(),
            tx,
            proc_lookup: Arc::new(Mutex::new(ProcessProbe::new())),
        };
        let mut headers = HeaderMap::new();
        headers.insert("X-Mirai-Token", "test".parse().unwrap());
        let mut engine = StateEngine::new();
        for (i, (event, status)) in [
            ("session_start", ExecutionStatus::Idle),
            ("agent_start", ExecutionStatus::Running),
            ("agent_settled", ExecutionStatus::Idle),
            ("session_shutdown", ExecutionStatus::Exited),
            ("PermissionRequest", ExecutionStatus::Unknown),
        ]
        .into_iter()
        .enumerate()
        {
            let env = HookEnvelope {
                agent: "pi".into(),
                event: event.into(),
                ppid: 1,
                ancestor_pids: vec![],
                herdr_terminal: None,
                cwd: None,
                timestamp_ms: i as u64 + 1,
                payload: serde_json::json!({"session_id":"pi-session"}),
            };
            let response = handle_hook(State(state.clone()), headers.clone(), Json(env)).await;
            if event == "PermissionRequest" {
                assert_eq!(response, StatusCode::BAD_REQUEST);
                assert!(rx.try_recv().is_err());
                continue;
            }
            assert_eq!(response, StatusCode::OK);
            assert!(engine.apply(rx.try_recv().unwrap()).is_empty());
            let snap = engine.snapshot(10);
            assert_eq!(snap.total_sessions, 1);
            assert_eq!(snap.sessions[0].key, "pi:pi-session");
            assert_eq!(snap.sessions[0].execution_status, status);
        }
    }

    #[tokio::test]
    async fn session_end_hook_emits_exited_state() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let state = HookServerState {
            token: "test-token".into(),
            tx,
            proc_lookup: Arc::new(Mutex::new(ProcessProbe::new())),
        };
        let mut headers = HeaderMap::new();
        headers.insert("X-Mirai-Token", "test-token".parse().unwrap());
        let envelope = HookEnvelope {
            agent: "claude_code".into(),
            event: "SessionEnd".into(),
            ppid: 1,
            ancestor_pids: vec![],
            herdr_terminal: None,
            cwd: Some("/tmp/mirai".into()),
            timestamp_ms: 10,
            payload: serde_json::json!({
                "hook_event_name": "SessionEnd",
                "session_id": "claude-session"
            }),
        };

        assert_eq!(
            handle_hook(State(state), headers, Json(envelope)).await,
            StatusCode::OK
        );
        assert!(matches!(
            rx.try_recv().unwrap(),
            NormalizedEvent::SessionStateChanged {
                status: ExecutionStatus::Exited,
                session_id,
                ..
            } if session_id == "claude-session"
        ));
    }

    #[tokio::test]
    async fn post_tool_use_failure_emits_running_tool_state() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let state = HookServerState {
            token: "test-token".into(),
            tx,
            proc_lookup: Arc::new(Mutex::new(ProcessProbe::new())),
        };
        let mut headers = HeaderMap::new();
        headers.insert("X-Mirai-Token", "test-token".parse().unwrap());
        let envelope = HookEnvelope {
            agent: "claude_code".into(),
            event: "PostToolUseFailure".into(),
            ppid: 1,
            ancestor_pids: vec![],
            herdr_terminal: None,
            cwd: Some("/tmp/mirai".into()),
            timestamp_ms: 10,
            payload: serde_json::json!({
                "hook_event_name": "PostToolUseFailure",
                "session_id": "claude-session",
                "tool_name": "Bash"
            }),
        };

        assert_eq!(
            handle_hook(State(state), headers, Json(envelope)).await,
            StatusCode::OK
        );
        assert!(matches!(
            rx.try_recv().unwrap(),
            NormalizedEvent::SessionStateChanged {
                status: ExecutionStatus::Running,
                tool_name: Some(tool_name),
                ..
            } if tool_name == "Bash"
        ));
    }
}
