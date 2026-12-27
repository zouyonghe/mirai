#![cfg(unix)]

use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn exits_silently_even_when_the_hook_writer_never_closes_stdin() {
    let home = std::env::temp_dir().join(format!("mirai-ping-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    fs::create_dir(home.join(".mirai")).unwrap();
    fs::write(
        home.join(".mirai/runtime.json"),
        r#"{"port":0,"token":"fixture"}"#,
    )
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_mirai-ping"))
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _writer = child.stdin.take().unwrap();
    // macOS can spend hundreds of milliseconds launching a freshly built binary.
    // This guards against a hang, not the end-to-end latency target.
    let deadline = Instant::now() + Duration::from_secs(2);
    while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
    }
    let output = child.wait_with_output().unwrap();
    fs::remove_dir_all(home).unwrap();
    assert_eq!(output.status.code(), Some(0), "helper did not exit in time");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
}
