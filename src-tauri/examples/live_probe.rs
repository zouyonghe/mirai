use mirai_lib::engine::state::StateEngine;
use mirai_lib::probes::opencode::run_opencode_adapter;
use mirai_lib::probes::process::{now_millis, ProcessProbe};
use std::time::Duration;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut engine = StateEngine::new();

    // 1. Live OS process scan
    let mut probe = ProcessProbe::new();
    let proc_events = probe.scan();
    println!(
        "ProcessProbe detected {} relevant process events",
        proc_events.len()
    );
    for ev in proc_events {
        engine.apply(ev);
    }

    // 2. Live OpenCode SSE + Snapshot adapter for 2.5 seconds
    let tx_oc = tx.clone();
    tokio::spawn(async move {
        run_opencode_adapter(tx_oc).await;
    });

    let deadline = tokio::time::Instant::now() + Duration::from_millis(2500);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Some(ev)) => {
                engine.apply(ev);
            }
            _ => {}
        }
    }

    let snap = engine.snapshot(now_millis());
    println!("=== LIVE ENGINE SNAPSHOT ===");
    println!("overall_health: {:?}", snap.overall_health);
    for a in &snap.adapters {
        println!(
            "  adapter {:?}: {:?} ({:?})",
            a.agent_type, a.health, a.detail
        );
    }
    println!(
        "totals: sessions={}, running={}, pending_approvals={}, completed={}, idle={}",
        snap.total_sessions,
        snap.running_count,
        snap.pending_approval_requests,
        snap.completed_count,
        snap.idle_count
    );
    for s in &snap.sessions {
        println!(
            "  - [{}] {:?} | project={} | branch={:?} | source={:?} | focus={:?} ({:?}, ambiguous={}) | placeholder={}",
            s.agent_label,
            s.display_status,
            s.project_name,
            s.git_branch,
            s.source,
            s.window_ref.level,
            s.window_ref.app_name,
            s.window_ref.ambiguous,
            s.is_placeholder
        );
    }
}
