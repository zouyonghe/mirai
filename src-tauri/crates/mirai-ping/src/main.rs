use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(not(target_os = "macos"))]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    herdr_terminal: Option<String>,
    cwd: Option<String>,
    timestamp_ms: u64,
    payload: serde_json::Value,
}

#[cfg(target_os = "macos")]
const REPORT_TIMEOUT: Duration = Duration::from_millis(40);
#[cfg(not(target_os = "macos"))]
const REPORT_TIMEOUT: Duration = Duration::from_millis(80);

fn main() {
    if env::args().any(|arg| arg == "--warmup") {
        return;
    }
    // Bound the entire hook, including stdin and ancestor lookup. Never join a stalled worker.
    let (done, finished) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = run();
        let _ = done.send(());
    });
    let _ = finished.recv_timeout(REPORT_TIMEOUT);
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
    let local_core = home.join(".local/state/herdr-core/default/default.sock");
    let runtime_str = fs::read_to_string(runtime_path)?;
    let runtime: RuntimeConfig = serde_json::from_str(&runtime_str)?;

    let stdin = io::stdin();
    let raw_payload = read_hook_stdin(stdin.lock(), stdin.is_terminal())?;

    // Privacy-first sanitization: keep ONLY low-sensitivity metadata (session_id, cwd, tool_name, hook_event_name)
    let sanitized = sanitize_payload(&raw_payload);

    let cwd = raw_payload
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            env::current_dir()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
        });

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
        herdr_terminal: env::var("HC_TERMINAL_ID").ok().filter(|id| {
            env::var_os("HC_TERMINAL_SOCKET").as_deref() == Some(local_core.as_os_str())
                && (2..=17).contains(&id.len())
                && id.starts_with('t')
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }),
        cwd,
        timestamp_ms,
        payload: sanitized,
    };

    let body = serde_json::to_string(&envelope)?;
    let addr: SocketAddr = format!("127.0.0.1:{}", runtime.port).parse()?;
    let mut stream = TcpStream::connect_timeout(&addr, REPORT_TIMEOUT)?;
    stream.set_write_timeout(Some(REPORT_TIMEOUT))?;
    stream.set_read_timeout(Some(REPORT_TIMEOUT))?;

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

fn read_hook_stdin<R: Read>(reader: R, is_terminal: bool) -> io::Result<serde_json::Value> {
    if is_terminal {
        return Err(io::ErrorKind::NotConnected.into());
    }
    const LIMIT: usize = 256 * 1024;
    let mut input = Vec::new();
    reader.take((LIMIT + 1) as u64).read_to_end(&mut input)?;
    if input.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let payload: serde_json::Value = serde_json::from_slice(&input)?;
    if !payload.is_object() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(payload)
}

#[cfg(target_os = "macos")]
fn parent_pid(pid: u32) -> Option<u32> {
    let pid = libc::pid_t::try_from(pid).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdshortinfo>::uninit();
    let size = std::mem::size_of_val(&info) as libc::c_int;
    // SAFETY: the flavor matches the writable buffer. Only read a complete record.
    let info = unsafe {
        let bytes = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        if bytes != size {
            return None;
        }
        info.assume_init()
    };
    (info.pbsi_pid == pid as u32).then_some(info.pbsi_ppid)
}

#[cfg(target_os = "macos")]
fn process_ancestors(pid: u32) -> Vec<u32> {
    walk_ancestors(pid, parent_pid)
}

#[cfg(not(target_os = "macos"))]
fn process_ancestors(pid: u32) -> Vec<u32> {
    let Ok(output) = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid="])
        .output()
    else {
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
    walk_ancestors(pid, |pid| parents.get(&pid).copied())
}

fn walk_ancestors(mut pid: u32, mut parent: impl FnMut(u32) -> Option<u32>) -> Vec<u32> {
    let mut ancestors = Vec::with_capacity(12);
    while pid > 1 && !ancestors.contains(&pid) {
        ancestors.push(pid);
        if ancestors.len() == 12 {
            break;
        }
        let Some(next) = parent(pid) else { break };
        pid = next;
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
        if let Some(val) = v.get(key).filter(|val| val.is_string() || val.is_boolean()) {
            out.insert(key.to_string(), val.clone());
        }
    }
    serde_json::Value::Object(out)
}

#[cfg(unix)]
fn get_ppid() -> u32 {
    // SAFETY: getppid takes no arguments and has no caller preconditions.
    unsafe { libc::getppid() as u32 }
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
            "tool_use_id": { "prompt": "not a valid ID" },
            "stop_hook_active": false,
            "prompt": "super secret company prompt",
            "cwd": "/Users/dev/mirai"
        });
        let clean = sanitize_payload(&raw);
        assert_eq!(clean["session_id"], "ses_123");
        assert_eq!(clean["tool_name"], "Bash");
        assert_eq!(clean["hook_event_name"], "PermissionRequest");
        assert_eq!(clean["cwd"], "/Users/dev/mirai");
        assert!(clean.get("tool_input").is_none());
        assert!(clean.get("tool_use_id").is_none());
        assert_eq!(clean["stop_hook_active"], false);
        assert!(clean.get("prompt").is_none());
    }

    #[test]
    fn does_not_read_stdin_when_attached_to_a_terminal() {
        let err = read_hook_stdin(&b"{}"[..], true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotConnected);
    }

    #[test]
    fn never_treats_truncated_input_as_a_complete_event() {
        for invalid in ["", "{", "null", "[]"] {
            assert!(read_hook_stdin(invalid.as_bytes(), false).is_err());
        }
        let mut input = vec![b' '; 256 * 1024];
        input[..2].copy_from_slice(b"{}");
        assert!(read_hook_stdin(&input[..], false).is_ok());
        input.push(b'!');
        assert!(read_hook_stdin(&input[..], false).is_err());
    }

    #[test]
    fn ancestor_lookup_stops_on_cycles_missing_parents_and_depth_limit() {
        assert!(walk_ancestors(1, |_| panic!("queried init")).is_empty());
        assert_eq!(walk_ancestors(9, |_| None), vec![9]);
        assert_eq!(walk_ancestors(9, |pid| Some(17 - pid)), vec![9, 8]);
        assert_eq!(walk_ancestors(3, |pid| Some(pid - 1)), vec![3, 2]);
        let mut calls = 0;
        let chain = walk_ancestors(100, |pid| {
            calls += 1;
            Some(pid - 1)
        });
        assert_eq!(chain.len(), 12);
        assert_eq!(calls, 11);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_parent_lookup_matches_getppid() {
        assert_eq!(parent_pid(std::process::id()), Some(get_ppid()));
        assert_eq!(parent_pid(u32::MAX), None);
    }

    #[test]
    fn captures_parent_chain_and_stops_before_init() {
        let ancestors = process_ancestors(get_ppid());
        assert!(ancestors.first().is_some_and(|pid| *pid == get_ppid()));
        assert!(!ancestors.contains(&1));
    }
}
