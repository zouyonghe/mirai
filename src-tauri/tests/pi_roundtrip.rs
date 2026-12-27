//! Real Pi CLI, offline RPC mode, isolated HOME. No model, prompt or tool execution.
#![cfg(target_os = "macos")]

use mirai_lib::engine::model::{AgentType, ExecutionStatus, NormalizedEvent};
use mirai_lib::engine::state::StateEngine;
use mirai_lib::probes::hook_server::start_hook_server;
use mirai_lib::probes::process::{now_millis, ProcessProbe};
use std::os::unix::fs::DirBuilderExt;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, fs};
use tokio::process::Command;
use tokio::time::timeout;

#[test]
#[ignore = "requires Pi CLI 1.12; runs without network or a model"]
fn pi_roundtrip() {
    if let Some(dir) = env::var_os("MIRAI_TEST_PI_HOME") {
        let home = fs::canonicalize(dir).unwrap();
        assert_eq!(
            home,
            fs::canonicalize(env::var_os("HOME").unwrap()).unwrap()
        );
        assert!(!home.join(".mirai").exists());
        return run_pi();
    }
    let dir = env::temp_dir().join(format!("mirai-pi-{}-{}", std::process::id(), now_millis()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let result = std::process::Command::new(env::current_exe().unwrap())
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap())
        .env("MIRAI_TEST_PI_HOME", &dir)
        .env("HOME", &dir)
        .current_dir(&dir)
        .args(["--exact", "pi_roundtrip", "--ignored", "--nocapture"])
        .status();
    fs::remove_dir_all(dir).unwrap();
    assert!(result.unwrap().success());
}

#[tokio::main(worker_threads = 2)]
async fn run_pi() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let probe = Arc::new(Mutex::new(ProcessProbe::new()));
    start_hook_server(tx, probe.clone()).await.unwrap();
    let extension = concat!(env!("CARGO_MANIFEST_DIR"), "/../integrations/pi/mirai.js");
    let mut child = Command::new("pi")
        .args([
            "--offline",
            "--mode",
            "rpc",
            "--no-session",
            "--no-extensions",
            "--no-tools",
            "--no-context-files",
            "--no-skills",
            "--no-mcp",
            "--no-approve",
            "-e",
            extension,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let pid = child.id().unwrap();
    let mut engine = StateEngine::new();
    let startup = timeout(Duration::from_secs(8), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(startup, NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::Pi, pid: Some(id), status: ExecutionStatus::Idle, ..
    } if id == pid),
        "Pi did not bind its process on startup"
    );
    engine.apply(startup);
    let events = probe.lock().unwrap().scan();
    let heartbeat = events.into_iter().find(|e| matches!(e,
        NormalizedEvent::ProcessHeartbeat { agent_type:AgentType::Pi, pid:id, .. } if *id == pid
    )).expect("Pi missing from process scan");
    engine.apply(heartbeat);
    let snap = engine.snapshot(now_millis());
    assert_eq!(snap.total_sessions, 1);
    assert!(!snap.sessions[0].is_placeholder);
    drop(child.stdin.take());
    let shutdown = timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    engine.apply(shutdown);
    let snap = engine.snapshot(now_millis());
    assert_eq!(snap.total_sessions, 1);
    assert_eq!(snap.sessions[0].execution_status, ExecutionStatus::Exited);
    assert!(timeout(Duration::from_secs(5), child.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
}
