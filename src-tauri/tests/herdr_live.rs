#![cfg(target_os = "macos")]

use mirai_lib::probes::{herdr, process::ProcessProbe};
use std::env;

#[test]
#[ignore = "requires a live local Herdr Core terminal; set MIRAI_HERDR_PID and MIRAI_HERDR_TERMINAL"]
fn live_terminal_matches_foreground_pid() {
    let pid: u32 = env::var("MIRAI_HERDR_PID").unwrap().parse().unwrap();
    let terminal = env::var("MIRAI_HERDR_TERMINAL").unwrap();
    let mut probe = ProcessProbe::new();
    let events = probe.scan();
    let (found_pid, started_at) = events
        .into_iter()
        .find_map(|event| match event {
            mirai_lib::engine::model::NormalizedEvent::ProcessHeartbeat {
                pid: found,
                started_at,
                ..
            } if found == pid => Some((found, started_at)),
            _ => None,
        })
        .expect("target process was not discovered");
    probe.register_herdr(found_pid, started_at, Some(&terminal));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let facts = runtime.block_on(herdr::snapshot(probe.herdr_targets()));
    let (_, _, facts) = facts
        .into_iter()
        .find(|(_, _, facts)| facts.address == terminal)
        .expect("Herdr terminal did not match the Pi foreground PID");
    assert!(facts.state.is_some(), "live terminal returned no status");
}
