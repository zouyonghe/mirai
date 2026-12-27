//! Opt-in macOS smoke test against the packaged reporter, without a real Claude session.
#![cfg(target_os = "macos")]

use mirai_lib::engine::model::{ExecutionStatus, NormalizedEvent};
use mirai_lib::engine::state::StateEngine;
use mirai_lib::probes::hook_server::start_hook_server;
use mirai_lib::probes::process::{now_millis, ProcessProbe};
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs};

#[test]
#[ignore = "requires a packaged mirai-ping; see docs/IMPLEMENTATION_REVIEW.md"]
fn hook_roundtrip() {
    let executable = env::current_exe().unwrap();
    if executable.file_name().unwrap() == "claude" {
        let home = fs::canonicalize(env::var_os("HOME").unwrap()).unwrap();
        assert_eq!(home, executable.parent().unwrap().canonicalize().unwrap());
        assert!(!home.join(".mirai").exists());
        return claude_fixture();
    }
    // Run the fixture as 'claude' in a private HOME. Neither the app runtime file
    // nor the user's Claude configuration should be touched by this test.
    let home = env::temp_dir().join(format!(
        "mirai-hook-{}-{}",
        std::process::id(),
        now_millis()
    ));
    let ping =
        fs::canonicalize(env::var_os("MIRAI_PING_BIN").expect("set MIRAI_PING_BIN")).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
    let fixture = home.join("claude");
    fs::copy(executable, &fixture).unwrap();
    let result = Command::new(fixture)
        .env("HOME", &home)
        .env("MIRAI_PING_BIN", ping)
        .args(["--ignored", "--exact", "hook_roundtrip", "--nocapture"])
        .status();
    fs::remove_dir_all(home).unwrap();
    assert!(result.unwrap().success());
}

#[tokio::main(worker_threads = 2)]
async fn claude_fixture() {
    let bin = env::var_os("MIRAI_PING_BIN").unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let probe = Arc::new(Mutex::new(ProcessProbe::new()));
    start_hook_server(tx, probe.clone()).await.unwrap();
    let mut engine = StateEngine::new();
    let mut times = Vec::new();
    let warmed = Command::new(&bin)
        .args([
            "--agent",
            "claude_code",
            "--event",
            "SessionStart",
            "--warmup",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(warmed.status.success());
    assert!(warmed.stdout.is_empty() && warmed.stderr.is_empty());
    assert!(rx.is_empty());
    for i in 0..41 {
        let event = match i {
            40 => "SessionEnd",
            i if i % 2 == 0 => "PermissionRequest",
            _ => "PostToolUse",
        };
        let start = Instant::now();
        // Keep a transient shell between the helper and the simulated agent.
        let mut child = Command::new("/bin/sh")
            .args(["-c", r#""$1" --event "$2"; exit $?"#, "hook"])
            .arg(&bin)
            .arg(event)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(br#"{"session_id":"fixture","tool_name":"Bash"}"#)
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success() && result.stdout.is_empty() && result.stderr.is_empty());
        let ev = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        times.push(start.elapsed().as_secs_f64() * 1000.);
        match &ev {
            NormalizedEvent::ApprovalAsked { pid, .. }
            | NormalizedEvent::SessionStateChanged { pid, .. } => {
                assert_eq!(*pid, Some(std::process::id()))
            }
            _ => panic!("unexpected event"),
        }
        let notices = engine.apply(ev);
        if i == 0 {
            let events = probe.lock().unwrap().scan();
            let scan = events
                .into_iter()
                .find(|ev| {
                    matches!(ev, NormalizedEvent::ProcessHeartbeat { pid, .. } if *pid == std::process::id())
                })
                .expect("fixture missing from process scan");
            engine.apply(scan);
        }
        let snap = engine.snapshot(now_millis());
        assert_eq!(snap.total_sessions, 1);
        assert_eq!(snap.sessions[0].session_id.as_deref(), Some("fixture"));
        assert_eq!(
            snap.pending_approval_requests,
            usize::from(event == "PermissionRequest")
        );
        assert_eq!(notices.len(), snap.pending_approval_requests);
        if event == "SessionEnd" {
            assert_eq!(snap.sessions[0].execution_status, ExecutionStatus::Exited);
        }
    }
    let first = times.remove(0);
    times.sort_by(f64::total_cmp);
    println!(
        "41/41 events, one session; first={first:.1}ms warm p95={:.1}ms max={:.1}ms",
        times[37], times[39]
    );
}
