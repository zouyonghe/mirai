#![cfg(unix)]

use std::fs;
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn warmup_does_not_report_a_hook_event() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let home = std::env::temp_dir().join(format!(
        "mirai-ping-warmup-{}-{}",
        std::process::id(),
        listener.local_addr().unwrap().port()
    ));
    fs::create_dir(&home).unwrap();
    fs::create_dir(home.join(".mirai")).unwrap();
    fs::write(
        home.join(".mirai/runtime.json"),
        format!(
            r#"{{"port":{},"token":"fixture"}}"#,
            listener.local_addr().unwrap().port()
        ),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_mirai-ping"))
        .arg("--warmup")
        .env("HOME", &home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    fs::remove_dir_all(home).unwrap();

    assert_eq!(output.status.code(), Some(0));
    listener.set_nonblocking(true).unwrap();
    assert!(
        listener.accept().is_err(),
        "warmup sent an event to the server"
    );
}

#[test]
fn exits_silently_even_when_the_hook_writer_never_closes_stdin() {
    let _ = measure_hook(false);
}

#[test]
#[ignore = "wall-clock latency check; run separately on an idle Mac"]
fn warm_hook_latency_stays_below_100_ms() {
    let mut samples = std::array::from_fn::<_, 20, _>(|_| measure_hook(true));
    samples.sort_unstable();
    eprintln!(
        "SessionStart warmup: n=20 p95={:?} max={:?}",
        samples[18], samples[19]
    );
    assert!(samples[18] <= Duration::from_millis(100));
}

fn measure_hook(warmup: bool) -> Duration {
    let home = std::env::temp_dir().join(format!(
        "mirai-ping-{}-{}",
        std::process::id(),
        u64::from(warmup)
    ));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir(&home).unwrap();
    fs::create_dir(home.join(".mirai")).unwrap();
    fs::write(
        home.join(".mirai/runtime.json"),
        r#"{"port":0,"token":"fixture"}"#,
    )
    .unwrap();

    if warmup {
        let output = Command::new(env!("CARGO_BIN_EXE_mirai-ping"))
            .arg("--warmup")
            .env("HOME", &home)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
    }

    let start = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_mirai-ping"))
        .env("HOME", &home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = start + Duration::from_secs(2);
    while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
    }
    let elapsed = start.elapsed();
    let output = child.wait_with_output().unwrap();
    fs::remove_dir_all(home).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    elapsed
}
