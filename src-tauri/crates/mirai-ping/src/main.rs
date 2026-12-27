use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct RuntimeConfig {
    port: u16,
    token: String,
}

#[derive(Serialize)]
struct HookEnvelope {
    agent: String,
    event: String,
    ppid: u32,
    ancestor_pids: Vec<u32>,
    cwd: Option<String>,
    timestamp_ms: u64,
    payload: serde_json::Value,
}

fn main() {
    // Fail-open strictly: ANY error must exit 0 so we never block or break any AI Agent.
    let _ = run();
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let mut agent = String::from("claude_code");
    let mut event = String::from("unknown");

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--agent" if i + 1 < args.len() => {
                agent = args[i + 1].clone();
                i += 2;
            }
            "--event" if i + 1 < args.len() => {
                event = args[i + 1].clone();
                i += 2;
            }
            _ => i += 1,
        }
    }

    let home = dirs::home_dir().ok_or("no home dir")?;
    let runtime_path = home.join(".mirai").join("runtime.json");
    let runtime_str = fs::read_to_string(runtime_path)?;
    let runtime: RuntimeConfig = serde_json::from_str(&runtime_str)?;

    let stdin = io::stdin();
    let stdin_buf = read_hook_stdin(stdin.lock(), stdin.is_terminal())?;

    let raw_payload: serde_json::Value = if stdin_buf.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&stdin_buf).unwrap_or_else(|_| serde_json::json!({}))
    };

    // Privacy-first sanitization: keep ONLY low-sensitivity metadata (session_id, cwd, tool_name, hook_event_name)
    let sanitized = sanitize_payload(&raw_payload);

    let cwd = raw_payload
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| env::current_dir().ok().map(|p| p.to_string_lossy().to_string()));

    let ppid = get_ppid();
    let ancestor_pids = process_ancestors(ppid);
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let envelope = HookEnvelope {
        agent,
        event,
        ppid,
        ancestor_pids,
        cwd,
        timestamp_ms,
        payload: sanitized,
    };

    let body = serde_json::to_string(&envelope)?;
    let addr: SocketAddr = format!("127.0.0.1:{}", runtime.port).parse()?;
    let timeout = Duration::from_millis(80);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_read_timeout(Some(timeout))?;

    let req = format!(
        "POST /hook HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Mirai-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        runtime.port,
        runtime.token,
        body.len(),
        body
    );
    stream.write_all(req.as_bytes())?;
    let mut resp = [0u8; 64];
    let _ = stream.read(&mut resp);
    Ok(())
}

fn read_hook_stdin<R: Read>(reader: R, is_terminal: bool) -> io::Result<String> {
    let mut input = String::new();
    if !is_terminal {
        reader.take(256 * 1024).read_to_string(&mut input)?;
    }
    Ok(input)
}

fn process_ancestors(mut pid: u32) -> Vec<u32> {
    let Ok(output) = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output() else {
        return Vec::new();
    };
    let Ok(table) = String::from_utf8(output.stdout) else {
        return Vec::new();
    };
    let parents: std::collections::HashMap<u32, u32> = table
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect();
    let mut ancestors = Vec::new();
    for _ in 0..12 {
        if pid <= 1 || ancestors.contains(&pid) {
            break;
        }
        ancestors.push(pid);
        let Some(parent_pid) = parents.get(&pid) else { break };
        pid = *parent_pid;
    }
    ancestors
}

fn sanitize_payload(v: &serde_json::Value) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for key in [
        "session_id",
        "sessionId",
        "hook_event_name",
        "tool_name",
        "tool_use_id",
        "notification_type",
        "stop_hook_active",
        "permission_mode",
        "request_id",
        "cwd",
    ] {
        if let Some(val) = v.get(key) {
            out.insert(key.to_string(), val.clone());
        }
    }
    serde_json::Value::Object(out)
}

#[cfg(unix)]
fn get_ppid() -> u32 {
    unsafe { libc_getppid() as u32 }
}

#[cfg(unix)]
extern "C" {
    #[link_name = "getppid"]
    fn libc_getppid() -> i32;
}

#[cfg(not(unix))]
fn get_ppid() -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sanitize_strips_sensitive_fields_and_preserves_metadata() {
        let raw = json!({
            "session_id": "ses_123",
            "tool_name": "Bash",
            "hook_event_name": "PermissionRequest",
            "tool_input": { "command": "export SECRET_KEY=abc123 && rm -rf /tmp/x" },
            "prompt": "super secret company prompt",
            "cwd": "/Users/dev/mirai"
        });
        let clean = sanitize_payload(&raw);
        assert_eq!(clean["session_id"], "ses_123");
        assert_eq!(clean["tool_name"], "Bash");
        assert_eq!(clean["hook_event_name"], "PermissionRequest");
        assert_eq!(clean["cwd"], "/Users/dev/mirai");
        assert!(clean.get("tool_input").is_none());
        assert!(clean.get("prompt").is_none());
    }

    #[test]
    fn does_not_read_stdin_when_attached_to_a_terminal() {
        let input = read_hook_stdin(&b"must not read"[..], true).unwrap();
        assert!(input.is_empty());
    }

    #[test]
    fn captures_parent_chain_and_stops_before_init() {
        let ancestors = process_ancestors(get_ppid());
        assert!(ancestors.first().is_some_and(|pid| *pid == get_ppid()));
        assert!(!ancestors.contains(&1));
    }
}
