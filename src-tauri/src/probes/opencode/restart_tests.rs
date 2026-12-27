use super::*;
use crate::engine::state::StateEngine;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn accept(listener: &TcpListener) -> (String, TcpStream) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut headers).await.unwrap() > 0);
    }
    (
        headers.split_whitespace().nth(1).unwrap().into(),
        reader.into_inner(),
    )
}

async fn sync(listener: &TcpListener, active: &str, sessions: &str, approvals: &str) -> TcpStream {
    let (path, mut events) = accept(listener).await;
    assert_eq!(path, "/api/event");
    events.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"type\":\"server.connected\"}\n\n").await.unwrap();
    for _ in 0..3 {
        let (path, mut socket) = accept(listener).await;
        let data = match path.as_str() {
            "/api/session/active" => active,
            "/api/session?limit=12" => sessions,
            "/api/permission/request" => approvals,
            _ => panic!("unexpected request: {path}"),
        };
        let response = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{{\"data\":{data}}}");
        socket.write_all(response.as_bytes()).await.unwrap();
    }
    events
}

async fn apply_until_live(
    engine: &mut StateEngine,
    rx: &mut mpsc::UnboundedReceiver<NormalizedEvent>,
) {
    loop {
        let event = rx.recv().await.unwrap();
        let live = matches!(
            event,
            NormalizedEvent::AdapterHealthChanged {
                health: AdapterHealth::Live,
                ..
            }
        );
        assert!(engine.apply(event).is_empty(), "replayed a notification");
        if live {
            return;
        }
    }
}

#[tokio::test]
async fn restart_reconciles_twenty_requests_across_three_sessions() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = |id: &str, listener: &TcpListener| ServiceDiscovery {
        id: id.into(),
        url: format!("http://{}", listener.local_addr().unwrap()),
        password: None,
        version: None,
        pid: None,
    };
    let current = Arc::new(Mutex::new(service("old", &first)));
    let discovery = current.clone();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let adapter = tokio::spawn(run_adapter(
        tx,
        move || Some(discovery.lock().unwrap().clone()),
        Duration::from_secs(2),
    ));
    let scenario = async {
        let mut engine = StateEngine::new();
        let sessions = r#"[
            {"id":"s0","title":"zero","location":{"directory":"/same"}},
            {"id":"s1","title":"one","location":{"directory":"/same"}},
            {"id":"s2","title":"two","location":{"directory":"/same"}}
        ]"#;
        let mut events = sync(&first, r#"{"s0":{},"s1":{}}"#, sessions, "[]").await;
        apply_until_live(&mut engine, &mut rx).await;
        for i in 0..20 {
            let ask = format!("data: {{\"type\":\"permission.asked\",\"data\":{{\"sessionID\":\"s{}\",\"id\":\"r{i}\",\"action\":\"edit\"}}}}\n\n", i % 3);
            events.write_all(ask.repeat(2).as_bytes()).await.unwrap();
            assert_eq!(engine.apply(rx.recv().await.unwrap()).len(), 1);
            assert!(engine.apply(rx.recv().await.unwrap()).is_empty());
        }
        let initial = engine.snapshot(now_millis());
        assert_eq!(initial.total_sessions, 3);
        assert_eq!(initial.pending_approval_requests, 20);

        *current.lock().unwrap() = service("new", &second);
        drop(events);
        let disconnected = rx.recv().await.unwrap();
        assert!(matches!(
            disconnected,
            NormalizedEvent::AdapterHealthChanged {
                health: AdapterHealth::Reconnecting,
                ..
            }
        ));
        engine.apply(disconnected);
        let offline = engine.snapshot(now_millis());
        assert_eq!(offline.pending_approval_requests, 20);
        assert!(offline.sessions.iter().all(|s| s.flags.needs_resync));

        // s0 is no longer running but its last edit predates the restart.
        // s1 and s2 have fallen out of the recent list.
        let mut events = sync(
            &second,
            "{}",
            r#"[{"id":"s0","title":"zero","time":{"updated":1},"location":{"directory":"/same"}}]"#,
            r#"[{"sessionID":"s0","id":"r0","action":"edit"}]"#,
        )
        .await;
        apply_until_live(&mut engine, &mut rx).await;
        let restored = engine.snapshot(now_millis());
        assert_eq!(restored.pending_approval_requests, 1);
        assert!(restored.sessions.iter().all(|s| !s.flags.needs_resync));
        events.write_all(b"data: {\"type\":\"permission.replied\",\"data\":{\"sessionID\":\"s0\",\"requestID\":\"r0\",\"reply\":\"reject\"}}\n\n").await.unwrap();
        engine.apply(rx.recv().await.unwrap());
        let final_state = engine.snapshot(now_millis());
        assert_eq!(final_state.pending_approval_requests, 0);
        assert_eq!(final_state.running_count, 0);
    };
    tokio::time::timeout(Duration::from_secs(10), scenario)
        .await
        .expect("adapter did not finish reconnecting");
    adapter.abort();
}
