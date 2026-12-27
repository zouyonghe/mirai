//! Read one local Herdr Core terminal, never the multi-machine terminal.list or screen.
#[cfg(unix)]
use crate::engine::model::HerdrState;
use crate::engine::model::HerdrTerminal;
#[cfg(unix)]
use serde::Deserialize;
#[cfg(unix)]
use std::{path::Path, time::Duration};
#[cfg(unix)]
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

pub fn valid_id(id: &str) -> bool {
    (2..=17).contains(&id.len())
        && id.starts_with('t')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

#[cfg(unix)]
fn parse(line: &[u8], id: &str, pid: u32) -> Option<HerdrTerminal> {
    // Deserialize only the fields we need. Never retain titles, argv, cwd or messages.
    #[derive(Deserialize)]
    struct Reply {
        jsonrpc: String,
        id: u64,
        result: Terminal,
    }
    #[derive(Deserialize)]
    struct Terminal {
        address: String,
        state: String,
        foreground: Foreground,
        status: Option<Status>,
    }
    #[derive(Deserialize)]
    struct Foreground {
        pid: u32,
    }
    #[derive(Deserialize)]
    struct Status {
        state: String,
    }
    let reply: Reply = serde_json::from_slice(line).ok()?;
    let t = reply.result;
    if reply.jsonrpc != "2.0"
        || reply.id != 1
        || t.address != id
        || t.state != "live"
        || t.foreground.pid != pid
    {
        return None;
    }
    let state = t.status.and_then(|s| match s.state.as_str() {
        "working" => Some(HerdrState::Working),
        "idle" => Some(HerdrState::Idle),
        "done" => Some(HerdrState::Done),
        "blocked" => Some(HerdrState::Blocked),
        "error" => Some(HerdrState::Error),
        _ => None,
    });
    Some(HerdrTerminal {
        address: t.address,
        state,
    })
}

#[cfg(unix)]
async fn query(path: &Path, id: &str, pid: u32) -> Option<HerdrTerminal> {
    if !valid_id(id) || pid <= 1 {
        return None;
    }
    tokio::time::timeout(Duration::from_millis(200), async {
        let mut stream = tokio::net::UnixStream::connect(path).await.ok()?;
        let request = serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"terminal.get", "params":{"terminal":id}});
        stream.write_all(format!("{request}\n").as_bytes()).await.ok()?;
        let mut line = Vec::new();
        BufReader::new(stream.take(256 * 1024)).read_until(b'\n', &mut line).await.ok()?;
        if !line.ends_with(b"\n") { return None; }
        parse(&line, id, pid)
    }).await.ok().flatten()
}

#[cfg(unix)]
pub async fn snapshot(targets: Vec<(u32, u64, String)>) -> Vec<(u32, u64, HerdrTerminal)> {
    use futures_util::{stream, StreamExt};
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    let socket = home.join(".local/state/herdr-core/default/default.sock");
    let path = socket.as_path();
    stream::iter(targets)
        .map(|(pid, start, id)| async move { query(path, &id, pid).await.map(|t| (pid, start, t)) })
        .buffer_unordered(8)
        .filter_map(std::future::ready)
        .collect()
        .await
}

#[cfg(not(unix))]
pub async fn snapshot(_: Vec<(u32, u64, String)>) -> Vec<(u32, u64, HerdrTerminal)> {
    vec![]
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tokio::net::UnixListener;

    #[test]
    fn accepts_only_local_terminal_ids() {
        for id in ["t1", "t1b", "tabc"] {
            assert!(valid_id(id));
        }
        for id in [
            "",
            "t",
            "remote/t1",
            "t1\n",
            "t/path",
            "t1\"",
            "t12345678901234567890",
        ] {
            assert!(!valid_id(id), "{id}");
        }
    }

    #[test]
    fn terminal_is_bound_only_to_the_live_foreground_process() {
        let raw = r#"{"jsonrpc":"2.0","id":1,"result":{"address":"t1","state":"live","pid":22,"foreground":{"pid":42,"argv":["private"]},"status":{"state":"blocked","kind":"permission","msg":"private"},"title":"private"}}"#;
        let terminal = parse(raw.as_bytes(), "t1", 42).unwrap();
        assert_eq!(
            serde_json::to_value(terminal).unwrap(),
            serde_json::json!({"address":"t1", "state":"blocked"})
        );
        assert!(parse(raw.as_bytes(), "t1", 22).is_none());
        assert!(parse(raw.as_bytes(), "t2", 42).is_none());
        for bad in [
            raw.replace("live", "finished"),
            raw.replace("t1", "host/t1"),
            raw.replace("\"id\":1", "\"id\":2"),
        ] {
            assert!(parse(bad.as_bytes(), "t1", 42).is_none());
        }
        let unknown = raw.replace("blocked", "private");
        assert_eq!(parse(unknown.as_bytes(), "t1", 42).unwrap().state, None);
    }

    #[tokio::test]
    async fn local_socket_issues_only_terminal_get_and_bounds_wait() {
        let dir = std::env::temp_dir().join(format!("mh-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("test.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&line).unwrap(),
                serde_json::json!({"jsonrpc":"2.0","id":1,"method":"terminal.get","params":{"terminal":"t7"}})
            );
            stream.get_mut().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"address\":\"t7\",\"state\":\"live\",\"foreground\":{\"pid\":12}}}\n").await.unwrap();
            let (_stalled, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(2)).await;
        });
        assert!(query(&path, "remote/t7", 12).await.is_none());
        assert_eq!(query(&path, "t7", 12).await.unwrap().address, "t7");
        let result = tokio::time::timeout(Duration::from_secs(1), query(&path, "t7", 12)).await;
        assert!(matches!(result, Ok(None)));
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
