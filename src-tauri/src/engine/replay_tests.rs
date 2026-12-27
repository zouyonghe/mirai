use crate::engine::model::*;
use crate::engine::state::StateEngine;

fn warp_l1() -> WindowRef {
    WindowRef {
        level: FocusLevel::L1,
        app_name: Some("Warp".to_string()),
        bundle_or_exe: Some("dev.warp.Warp-Stable".to_string()),
        window_id: None,
        tab_hint: None,
        ambiguous: false,
    }
}

fn iterm_l1() -> WindowRef {
    WindowRef {
        level: FocusLevel::L1,
        app_name: Some("iTerm2".to_string()),
        bundle_or_exe: Some("com.googlecode.iterm2".to_string()),
        window_id: None,
        tab_hint: None,
        ambiguous: false,
    }
}

#[test]
fn hook_startup_does_not_report_live_before_confirmation() {
    let mut engine = StateEngine::new();
    let boot = engine.snapshot(0);
    assert_eq!(boot.overall_health, OverallHealth::Syncing);
    assert!(boot
        .adapters
        .iter()
        .all(|a| a.health == AdapterHealth::Discovering));

    engine.apply(NormalizedEvent::AdapterHealthChanged {
        agent_type: AgentType::OpenCode,
        health: AdapterHealth::Offline,
        version: None,
        server_id: None,
        detail: None,
        updated_at: 1,
    });
    assert_eq!(engine.snapshot(1).overall_health, OverallHealth::Syncing);
}

#[test]
fn herdr_is_a_host_not_an_agent_and_manual_focus_works_on_process_rows() {
    let mut engine = StateEngine::new();
    let herdr = WindowRef {
        level: FocusLevel::L1,
        app_name: Some("Herdr".into()),
        bundle_or_exe: Some("dev.herdr.app".into()),
        ..WindowRef::default()
    };
    for (pid, agent_type, role, window_ref) in [
        (1_000, AgentType::Herdr, ProcessRole::HostApp, herdr.clone()),
        (
            1_001,
            AgentType::Pi,
            ProcessRole::StandaloneAgent,
            WindowRef::default(),
        ),
    ] {
        engine.apply(NormalizedEvent::ProcessHeartbeat {
            agent_type,
            role,
            pid,
            started_at: 1,
            cwd: None,
            git_branch: None,
            window_ref,
            seen_at: 2,
        });
    }
    let snap = engine.snapshot(2);
    assert_eq!(snap.total_sessions, 1);
    assert_eq!(snap.sessions[0].agent_label, "Pi");
    assert_eq!(snap.sessions[0].window_ref.level, FocusLevel::None);
    assert_eq!(snap.tui_host_candidates, std::slice::from_ref(&herdr));
    engine.set_manual_window_binding(&snap.sessions[0].key, herdr.clone(), 3);
    assert_eq!(engine.snapshot(3).sessions[0].window_ref, herdr);
    // Even previously confirmed direct associations must go away with the app.
    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::Pi,
        role: ProcessRole::StandaloneAgent,
        pid: 1_002,
        started_at: 2,
        cwd: None,
        git_branch: None,
        window_ref: herdr,
        seen_at: 3,
    });
    engine.apply(NormalizedEvent::ProcessExited {
        pid: 1_000,
        started_at: 1,
        exited_at: 4,
    });
    let closed = engine.snapshot(4);
    assert!(closed.tui_host_candidates.is_empty());
    assert!(closed
        .sessions
        .iter()
        .all(|s| s.window_ref.level == FocusLevel::None));
}

#[test]
fn herdr_facts_never_create_sessions_or_approvals_and_expire_on_disconnect() {
    let mut engine = StateEngine::new();
    let heartbeat = |start| NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::Pi,
        role: ProcessRole::StandaloneAgent,
        pid: 90,
        started_at: start,
        cwd: None,
        git_branch: None,
        window_ref: WindowRef::default(),
        seen_at: 10,
    };
    let update = || {
        NormalizedEvent::HerdrSnapshot(vec![(
            90,
            1,
            HerdrTerminal {
                address: "t7".into(),
                state: Some(HerdrState::Blocked),
            },
        )])
    };
    engine.apply(heartbeat(1));
    assert!(engine.apply(update()).is_empty());
    let snap = engine.snapshot(11);
    assert_eq!(snap.sessions.len(), 1);
    assert_eq!(snap.sessions[0].herdr.as_ref().unwrap().address, "t7");
    assert_eq!(snap.sessions[0].execution_status, ExecutionStatus::Unknown);
    assert_eq!(snap.pending_approval_requests, 0);
    engine.apply(NormalizedEvent::HerdrSnapshot(vec![]));
    assert!(engine.snapshot(12).sessions[0].herdr.is_none());
    engine.apply(NormalizedEvent::ProcessExited {
        pid: 90,
        started_at: 1,
        exited_at: 13,
    });
    engine.apply(heartbeat(14));
    engine.apply(update());
    assert!(engine.snapshot(15).sessions[0].herdr.is_none());
}

#[test]
fn pi_shutdown_gc_restores_a_still_live_process_placeholder() {
    let mut engine = StateEngine::new();
    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::Pi,
        role: ProcessRole::StandaloneAgent,
        pid: 90,
        started_at: 1,
        cwd: None,
        git_branch: None,
        window_ref: WindowRef::default(),
        seen_at: 2,
    });
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::Pi,
        session_id: "old".into(),
        status: ExecutionStatus::Exited,
        source: SignalSource::Plugin,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 5,
        received_at: 5,
        title: None,
        tool_name: None,
        cwd: None,
        git_branch: None,
        pid: Some(90),
        started_at: Some(1),
        server_id: None,
        window_ref: None,
        hook_connected: true,
    });
    engine.tick(31_000);
    let snap = engine.snapshot(31_000);
    assert_eq!(snap.total_sessions, 1);
    assert!(snap.sessions[0].is_placeholder);
}

#[test]
fn manual_binding_overrides_uncertain_live_tui_association() {
    let mut engine = StateEngine::new();
    for (pid, window_ref) in [(100, warp_l1()), (200, WindowRef::default())] {
        engine.apply(NormalizedEvent::ProcessHeartbeat {
            agent_type: AgentType::OpenCode,
            role: ProcessRole::TuiClient,
            pid,
            started_at: pid as u64,
            cwd: None,
            git_branch: None,
            window_ref,
            seen_at: 10,
        });
    }
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::OpenCode,
        session_id: "manual-focus".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::ServerSse,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: Some(1),
        source_seq: Some(1),
        event_at: 11,
        received_at: 11,
        title: Some("Manual focus".into()),
        tool_name: None,
        cwd: Some("/tmp/mirai".into()),
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
        window_ref: None,
        hook_connected: true,
    });

    let unbound = engine.snapshot(12);
    assert_eq!(unbound.sessions[0].window_ref.level, FocusLevel::None);

    engine.set_manual_window_binding("opencode:manual-focus", iterm_l1(), 13);

    let bound = engine.snapshot(14);
    assert_eq!(bound.sessions[0].window_ref.level, FocusLevel::L1);
    assert_eq!(
        bound.sessions[0].window_ref.app_name.as_deref(),
        Some("iTerm2")
    );
    assert!(!bound.sessions[0].window_ref.ambiguous);
}

#[test]
fn claude_tool_completion_and_session_end_clear_stale_approval_state() {
    let mut engine = StateEngine::new();
    engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::ClaudeCode,
        session_id: "claude-session".into(),
        request_id: None,
        action: "Bash".into(),
        summary: None,
        is_supplemental: false,
        source: SignalSource::Hook,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 10,
        received_at: 10,
        cwd: Some("/tmp/mirai".into()),
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
    });

    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::ClaudeCode,
        session_id: "claude-session".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::Hook,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 20,
        received_at: 20,
        title: None,
        tool_name: Some("Bash".into()),
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
        window_ref: None,
        hook_connected: true,
    });
    let snapshot = engine.snapshot(21);
    assert_eq!(snapshot.pending_approval_requests, 0);
    assert_eq!(
        snapshot.sessions[0].execution_status,
        ExecutionStatus::Running
    );

    engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::ClaudeCode,
        session_id: "claude-session".into(),
        request_id: None,
        action: "Read".into(),
        summary: None,
        is_supplemental: false,
        source: SignalSource::Hook,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 25,
        received_at: 25,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
    });

    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::ClaudeCode,
        session_id: "claude-session".into(),
        status: ExecutionStatus::Exited,
        source: SignalSource::Hook,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 30,
        received_at: 30,
        title: None,
        tool_name: None,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
        window_ref: None,
        hook_connected: true,
    });
    let snapshot = engine.snapshot(31);
    assert_eq!(snapshot.pending_approval_requests, 0);
    assert_eq!(
        snapshot.sessions[0].execution_status,
        ExecutionStatus::Exited
    );
}

#[test]
fn session_metadata_update_does_not_change_live_state_or_approval() {
    let mut engine = StateEngine::new();
    engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_new".into(),
        request_id: Some("req_1".into()),
        action: "bash".into(),
        summary: None,
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: None,
        conn_gen: Some(1),
        source_seq: Some(1),
        event_at: 10,
        received_at: 10,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("server-1".into()),
    });
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::OpenCode,
        session_id: "ses_new".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::ServerSse,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: Some(1),
        source_seq: Some(2),
        event_at: 11,
        received_at: 11,
        title: None,
        tool_name: None,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("server-1".into()),
        window_ref: None,
        hook_connected: true,
    });

    engine.apply(NormalizedEvent::SessionMetadataUpdated {
        agent_type: AgentType::OpenCode,
        session_id: "ses_new".into(),
        title: Some("New session".into()),
        cwd: Some("/workspace/new-project".into()),
        git_branch: Some("feature/new".into()),
        conn_gen: Some(1),
        server_id: Some("server-1".into()),
    });
    engine.apply(NormalizedEvent::SessionMetadataUpdated {
        agent_type: AgentType::OpenCode,
        session_id: "ses_new".into(),
        title: Some("Stale title".into()),
        cwd: None,
        git_branch: None,
        conn_gen: Some(0),
        server_id: Some("server-1".into()),
    });

    let snapshot = engine.snapshot(12);
    assert_eq!(snapshot.sessions[0].title.as_deref(), Some("New session"));
    assert_eq!(
        snapshot.sessions[0].cwd.as_deref(),
        Some("/workspace/new-project")
    );
    assert_eq!(
        snapshot.sessions[0].git_branch.as_deref(),
        Some("feature/new")
    );
    assert_eq!(
        snapshot.sessions[0].execution_status,
        ExecutionStatus::Running
    );
    assert_eq!(snapshot.pending_approval_requests, 1);
}

#[test]
fn opencode_rejects_late_snapshot_and_metadata_after_server_id_changes() {
    let mut engine = StateEngine::new();
    let snapshot = |id: &str, generation, updated_at| NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: id.into(),
        conn_gen: generation,
        synced_at: updated_at,
        approvals_authoritative: true,
        sessions: vec![SnapshotSessionItem {
            session_id: "same".into(),
            title: Some(id.into()),
            cwd: None,
            git_branch: None,
            execution_status: ExecutionStatus::Running,
            updated_at,
        }],
        approvals: vec![],
        buffered_events: vec![],
    };
    engine.apply(snapshot("old", 1, 10));
    engine.apply(snapshot("new", 2, 20));
    engine.apply(NormalizedEvent::SessionMetadataUpdated {
        agent_type: AgentType::OpenCode,
        session_id: "same".into(),
        title: None,
        cwd: Some("/stale".into()),
        git_branch: None,
        conn_gen: Some(1),
        server_id: Some("old".into()),
    });
    engine.apply(snapshot("old", 1, 30));
    let current = engine.snapshot(31);
    assert_eq!(current.sessions[0].title.as_deref(), Some("new"));
    assert_eq!(current.sessions[0].cwd, None);
}

#[test]
fn opencode_idle_completes_only_a_previously_running_session() {
    let mut engine = StateEngine::new();
    let event = |status, session_id: &str, event_at| NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::OpenCode,
        session_id: session_id.into(),
        status,
        source: SignalSource::ServerSse,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: Some(1),
        source_seq: Some(event_at),
        event_at,
        received_at: event_at,
        title: None,
        tool_name: None,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("server-1".into()),
        window_ref: None,
        hook_connected: true,
    };

    engine.apply(event(ExecutionStatus::Idle, "ses_idle", 1));
    engine.apply(event(ExecutionStatus::Running, "ses_running", 2));
    let notifications = engine.apply(event(ExecutionStatus::Idle, "ses_running", 3));
    let snapshot = engine.snapshot(4);

    let idle = snapshot
        .sessions
        .iter()
        .find(|s| s.session_id.as_deref() == Some("ses_idle"))
        .unwrap();
    let completed = snapshot
        .sessions
        .iter()
        .find(|s| s.session_id.as_deref() == Some("ses_running"))
        .unwrap();
    assert_eq!(idle.execution_status, ExecutionStatus::Idle);
    assert_eq!(completed.execution_status, ExecutionStatus::Completed);
    assert_eq!(
        notifications
            .iter()
            .filter(|notification| notification.kind == NotificationKind::Completed)
            .count(),
        1
    );
}

#[test]
fn idle_completion_normalization_is_scoped_to_opencode() {
    let mut engine = StateEngine::new();
    let event = |status, event_at| NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::ClaudeCode,
        session_id: "claude-session".into(),
        status,
        source: SignalSource::Hook,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at,
        received_at: event_at,
        title: None,
        tool_name: None,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
        window_ref: None,
        hook_connected: true,
    };

    engine.apply(event(ExecutionStatus::Running, 1));
    engine.apply(event(ExecutionStatus::Idle, 2));

    let snapshot = engine.snapshot(3);
    assert_eq!(snapshot.sessions[0].execution_status, ExecutionStatus::Idle);
}

/// Review P0-1: Reconnect resets stream_seq to 1 -> MUST NOT be blocked by old connection seq=100!
/// And stale events from old conn_gen MUST be rejected with ZERO side effects (not polluting event_id)!
#[test]
fn review_p0_1_reconnect_seq_reset_and_stale_conn_rejected() {
    let mut engine = StateEngine::new();

    // Old connection (conn_gen=1, seq=100) receives approval A
    let n1 = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_A".into()),
        action: "bash".into(),
        summary: Some("Run build".into()),
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_old_100".into()),
        conn_gen: Some(1),
        source_seq: Some(100),
        event_at: 1000,
        received_at: 1001,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: Some("main".into()),
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(n1.len(), 1);
    assert_eq!(engine.snapshot(1002).pending_approval_requests, 1);

    // New connection (conn_gen=2) snapshot still contains req_A -> no duplicate notification
    let n_snap = engine.apply(NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: "srv_1".into(),
        conn_gen: 2,
        synced_at: 2000,
        approvals_authoritative: true,
        sessions: vec![SnapshotSessionItem {
            session_id: "ses_1".into(),
            title: None,
            cwd: Some("/Users/dev/mirai".into()),
            git_branch: Some("main".into()),
            execution_status: ExecutionStatus::Running,
            updated_at: 2000,
        }],
        approvals: vec![SnapshotApprovalItem {
            session_id: "ses_1".into(),
            request_id: "req_A".into(),
            action: "bash".into(),
            summary: Some("Run build".into()),
            asked_at: 1000,
        }],
        buffered_events: vec![],
    });
    assert!(n_snap.is_empty());

    // New connection replies to req_A with seq=1 (< old seq 100!) -> MUST SUCCEED!
    engine.apply(NormalizedEvent::ApprovalResolved {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_A".into()),
        cancelled: false,
        uncertain: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_new_1".into()),
        conn_gen: Some(2),
        source_seq: Some(1),
        event_at: 2010,
        received_at: 2011,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(engine.snapshot(2012).pending_approval_requests, 0);

    // New connection sends new approval B (seq=2) & status change (seq=3) -> MUST SUCCEED!
    let n_b = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        action: "edit".into(),
        summary: None,
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_new_2".into()),
        conn_gen: Some(2),
        source_seq: Some(2),
        event_at: 2020,
        received_at: 2021,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(n_b.len(), 1);
    assert_eq!(engine.snapshot(2022).pending_approval_requests, 1);

    // Late event from OLD connection (conn_gen=1, seq=101) tries to resolve req_B -> MUST HAVE ZERO SIDE EFFECTS!
    engine.apply(NormalizedEvent::ApprovalResolved {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        cancelled: false,
        uncertain: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_shared_id".into()),
        conn_gen: Some(1),
        source_seq: Some(101),
        event_at: 2030,
        received_at: 2031,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(engine.snapshot(2032).pending_approval_requests, 1);

    // Same event_id arriving on NEW connection (conn_gen=2, seq=3) must STILL work (proving old rejected event didn't pollute seen_event_ids!)
    engine.apply(NormalizedEvent::ApprovalResolved {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        cancelled: false,
        uncertain: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_shared_id".into()),
        conn_gen: Some(2),
        source_seq: Some(3),
        event_at: 2035,
        received_at: 2036,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(engine.snapshot(2037).pending_approval_requests, 0);
}

/// Review P0-2: Non-authoritative/failed snapshot MUST NOT clear existing pending approval A!
#[test]
fn review_p0_2_failed_snapshot_preserves_pending_approval_and_allows_recovery() {
    let mut engine = StateEngine::new();

    engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_A".into()),
        action: "bash".into(),
        summary: None,
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_1".into()),
        conn_gen: Some(1),
        source_seq: Some(1),
        event_at: 1000,
        received_at: 1001,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(engine.snapshot(1002).pending_approval_requests, 1);

    // Non-authoritative snapshot with empty approvals -> MUST preserve req_A and mark needs_resync!
    engine.apply(NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: "srv_1".into(),
        conn_gen: 2,
        synced_at: 2000,
        approvals_authoritative: false,
        sessions: vec![],
        approvals: vec![],
        buffered_events: vec![],
    });
    let snap_mid = engine.snapshot(2001);
    assert_eq!(snap_mid.pending_approval_requests, 1);
    assert!(snap_mid.sessions[0].flags.needs_resync);

    // Recovery snapshot with req_A -> still pending=1, needs_resync cleared, 0 duplicate notifications
    let n_rec = engine.apply(NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: "srv_1".into(),
        conn_gen: 3,
        synced_at: 3000,
        approvals_authoritative: true,
        sessions: vec![],
        approvals: vec![SnapshotApprovalItem {
            session_id: "ses_1".into(),
            request_id: "req_A".into(),
            action: "bash".into(),
            summary: None,
            asked_at: 1000,
        }],
        buffered_events: vec![],
    });
    assert!(n_rec.is_empty());
    let snap_ok = engine.snapshot(3001);
    assert_eq!(snap_ok.pending_approval_requests, 1);
    assert!(!snap_ok.sessions[0].flags.needs_resync);

    // Valid authoritative EMPTY snapshot DOES clear req_A
    engine.apply(NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: "srv_1".into(),
        conn_gen: 4,
        synced_at: 4000,
        approvals_authoritative: true,
        sessions: vec![],
        approvals: vec![],
        buffered_events: vec![],
    });
    assert_eq!(engine.snapshot(4001).pending_approval_requests, 0);
}

/// Review P1-1: Production sync order — snapshot contains A while buffered SSE already has reply A
/// -> final pending MUST be 0 AND notifications MUST be 0 (no premature stale notification)!
#[test]
fn review_p1_1_atomic_snapshot_buffer_merge_suppresses_stale_notification() {
    let mut engine = StateEngine::new();

    let notifs = engine.apply(NormalizedEvent::AuthoritativeSnapshot {
        agent_type: AgentType::OpenCode,
        server_id: "srv_1".into(),
        conn_gen: 1,
        synced_at: 2000,
        approvals_authoritative: true,
        sessions: vec![SnapshotSessionItem {
            session_id: "ses_1".into(),
            title: Some("Fix".into()),
            cwd: Some("/Users/dev/mirai".into()),
            git_branch: None,
            execution_status: ExecutionStatus::Running,
            updated_at: 1995,
        }],
        approvals: vec![SnapshotApprovalItem {
            session_id: "ses_1".into(),
            request_id: "req_A".into(),
            action: "bash".into(),
            summary: Some("Run tests".into()),
            asked_at: 1990,
        }],
        buffered_events: vec![NormalizedEvent::ApprovalResolved {
            agent_type: AgentType::OpenCode,
            session_id: "ses_1".into(),
            request_id: Some("req_A".into()),
            cancelled: false,
            uncertain: false,
            source: SignalSource::ServerSse,
            event_id: Some("evt_reply_A".into()),
            conn_gen: Some(1),
            source_seq: Some(1),
            event_at: 1998,
            received_at: 1999,
            server_id: Some("srv_1".into()),
        }],
    });

    assert_eq!(notifs.len(), 0);
    assert_eq!(engine.snapshot(2005).pending_approval_requests, 0);
}

/// Review P1-3: ID-less Claude PermissionRequest + supplemental Notification do NOT double-count,
/// and an UNRELATED tool running moves the unmatched ID-less approval to Uncertain instead of wiping it!
#[test]
fn review_p1_3_idless_claude_dedup_and_unrelated_tool_uncertain() {
    let mut engine = StateEngine::new();

    // Primary PermissionRequest for Bash
    let n1 = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::ClaudeCode,
        session_id: "cc_1".into(),
        request_id: None,
        action: "Bash".into(),
        summary: Some("Tool: Bash".into()),
        is_supplemental: false,
        source: SignalSource::Hook,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 1000,
        received_at: 1001,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
    });
    assert_eq!(n1.len(), 1);

    // Supplemental Notification(permission_prompt) for same approval -> 0 extra notifications, pending stays 1!
    let n2 = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::ClaudeCode,
        session_id: "cc_1".into(),
        request_id: None,
        action: "Permission".into(),
        summary: Some("Waiting for approval".into()),
        is_supplemental: true,
        source: SignalSource::Hook,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 1005,
        received_at: 1006,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
    });
    assert_eq!(n2.len(), 0);
    assert_eq!(engine.snapshot(1010).pending_approval_requests, 1);

    // Unrelated tool "Read" starts running -> Bash approval becomes Uncertain (NOT silently wiped!)
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::ClaudeCode,
        session_id: "cc_1".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::Hook,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 1020,
        received_at: 1021,
        title: Some("Running Read".into()),
        tool_name: Some("Read".into()),
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
        window_ref: None,
        hook_connected: true,
    });
    let snap = engine.snapshot(1025);
    assert_eq!(snap.pending_approval_requests, 0);
    assert_eq!(snap.uncertain_approval_requests, 1);
    assert_eq!(
        snap.sessions[0].display_status,
        DisplayStatus::ApprovalUncertain
    );

    // Matching tool "Bash" runs -> resolves the Bash approval cleanly!
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::ClaudeCode,
        session_id: "cc_1".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::Hook,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 1030,
        received_at: 1031,
        title: Some("Running Bash".into()),
        tool_name: Some("Bash".into()),
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: None,
        window_ref: None,
        hook_connected: true,
    });
    let snap2 = engine.snapshot(1035);
    assert_eq!(snap2.uncertain_approval_requests, 0);
    assert_eq!(snap2.sessions[0].display_status, DisplayStatus::Running);
}

/// Review P1-5: Unknown-host TUI mixed with Warp TUI -> MUST stay Unbound (never guess Warp!)
#[test]
fn review_p1_5_unknown_host_tui_forces_unbound() {
    let mut engine = StateEngine::new();

    // 1 Warp TUI + 1 Unknown-host TUI
    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::OpenCode,
        role: ProcessRole::TuiClient,
        pid: 1001,
        started_at: 100,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        window_ref: warp_l1(),
        seen_at: 5000,
    });
    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::OpenCode,
        role: ProcessRole::TuiClient,
        pid: 1002,
        started_at: 100,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        window_ref: WindowRef::default(), // Unknown host!
        seen_at: 5000,
    });
    engine.apply(NormalizedEvent::SessionStateChanged {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        status: ExecutionStatus::Running,
        source: SignalSource::ServerSse,
        confidence: Confidence::High,
        event_id: None,
        conn_gen: Some(1),
        source_seq: Some(1),
        event_at: 5100,
        received_at: 5100,
        title: None,
        tool_name: None,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
        window_ref: None,
        hook_connected: true,
    });

    let snap = engine.snapshot(5200);
    assert_eq!(snap.sessions[0].window_ref.level, FocusLevel::None);

    // Pure background session (0 TUIs) also stays Unbound
    engine.apply(NormalizedEvent::ProcessExited {
        pid: 1001,
        started_at: 100,
        exited_at: 5300,
    });
    engine.apply(NormalizedEvent::ProcessExited {
        pid: 1002,
        started_at: 100,
        exited_at: 5300,
    });
    assert_eq!(
        engine.snapshot(5400).sessions[0].window_ref.level,
        FocusLevel::None
    );
}

/// Round-3 P0-1: Replay A, B, reply B, duplicate B, reply A -> Attention Queue: 1 -> 2 -> 1 -> 1 -> 0
#[test]
fn p0_1_multi_approval_per_session_no_overwrite_or_reopen() {
    let mut engine = StateEngine::new();

    let n1 = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_A".into()),
        action: "bash".into(),
        summary: Some("Run tests".into()),
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_1".into()),
        conn_gen: Some(1),
        source_seq: Some(1),
        event_at: 1000,
        received_at: 1001,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: Some("main".into()),
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(n1.len(), 1);
    assert_eq!(engine.snapshot(1002).pending_approval_requests, 1);

    let n2 = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        action: "edit".into(),
        summary: Some("Edit config".into()),
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_2".into()),
        conn_gen: Some(1),
        source_seq: Some(2),
        event_at: 1010,
        received_at: 1011,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: Some("main".into()),
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(n2.len(), 1);
    let snap = engine.snapshot(1012);
    assert_eq!(snap.pending_approval_requests, 2);
    assert_eq!(snap.total_sessions, 1);

    engine.apply(NormalizedEvent::ApprovalResolved {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        cancelled: false,
        uncertain: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_3".into()),
        conn_gen: Some(1),
        source_seq: Some(3),
        event_at: 1020,
        received_at: 1021,
        server_id: Some("srv_1".into()),
    });
    let snap = engine.snapshot(1022);
    assert_eq!(snap.pending_approval_requests, 1);
    assert_eq!(snap.sessions[0].pending_approvals[0].request_id, "req_A");

    let n_dup = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_B".into()),
        action: "edit".into(),
        summary: Some("Edit config".into()),
        is_supplemental: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_4_dup".into()),
        conn_gen: Some(1),
        source_seq: Some(4),
        event_at: 1025,
        received_at: 1026,
        cwd: None,
        git_branch: None,
        pid: None,
        started_at: None,
        server_id: Some("srv_1".into()),
    });
    assert!(n_dup.is_empty());
    assert_eq!(engine.snapshot(1027).pending_approval_requests, 1);

    engine.apply(NormalizedEvent::ApprovalResolved {
        agent_type: AgentType::OpenCode,
        session_id: "ses_1".into(),
        request_id: Some("req_A".into()),
        cancelled: false,
        uncertain: false,
        source: SignalSource::ServerSse,
        event_id: Some("evt_5".into()),
        conn_gen: Some(1),
        source_seq: Some(5),
        event_at: 1030,
        received_at: 1031,
        server_id: Some("srv_1".into()),
    });
    assert_eq!(engine.snapshot(1032).pending_approval_requests, 0);
}

#[test]
fn p0_2_and_p1_1_shared_server_tuis_and_cross_host_honesty() {
    let mut engine = StateEngine::new();

    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::OpenCode,
        role: ProcessRole::ServerDaemon,
        pid: 77652,
        started_at: 100,
        cwd: None,
        git_branch: None,
        window_ref: WindowRef::default(),
        seen_at: 5000,
    });
    for pid in [62296, 92744, 22651] {
        engine.apply(NormalizedEvent::ProcessHeartbeat {
            agent_type: AgentType::OpenCode,
            role: ProcessRole::TuiClient,
            pid,
            started_at: 200,
            cwd: Some("/Users/dev/mirai".into()),
            git_branch: Some("main".into()),
            window_ref: warp_l1(),
            seen_at: 5000,
        });
    }
    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::OpenCode,
        role: ProcessRole::McpChild,
        pid: 22668,
        started_at: 200,
        cwd: None,
        git_branch: None,
        window_ref: WindowRef::default(),
        seen_at: 5000,
    });

    for sid in ["ses_1", "ses_2", "ses_3"] {
        engine.apply(NormalizedEvent::SessionStateChanged {
            agent_type: AgentType::OpenCode,
            session_id: sid.into(),
            status: ExecutionStatus::Running,
            source: SignalSource::ServerSse,
            confidence: Confidence::High,
            event_id: None,
            conn_gen: Some(1),
            source_seq: None,
            event_at: 5100,
            received_at: 5100,
            title: Some(format!("Task {}", sid)),
            tool_name: None,
            cwd: Some("/Users/dev/mirai".into()),
            git_branch: Some("main".into()),
            pid: None,
            started_at: None,
            server_id: Some("srv_1".into()),
            window_ref: None,
            hook_connected: true,
        });
    }

    let snap = engine.snapshot(5200);
    assert_eq!(snap.total_sessions, 3);
    assert_eq!(snap.running_count, 3);
    assert_eq!(snap.sessions[0].window_ref.level, FocusLevel::L1);
    assert_eq!(
        snap.sessions[0].window_ref.app_name.as_deref(),
        Some("Warp")
    );
    assert!(snap.sessions[0].window_ref.ambiguous);

    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::OpenCode,
        role: ProcessRole::TuiClient,
        pid: 99999,
        started_at: 300,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: Some("main".into()),
        window_ref: iterm_l1(),
        seen_at: 5300,
    });
    assert_eq!(
        engine.snapshot(5400).sessions[0].window_ref.level,
        FocusLevel::None
    );
}

#[test]
fn p0_4_and_p1_2_separate_clocks_exited_tombstone_and_gc() {
    replay_claude_exit(ScanOrder::BeforeHook);
}

#[test]
fn claude_hook_before_first_scan_binds_once_and_clears_on_exit() {
    replay_claude_exit(ScanOrder::AfterHook);
}

#[test]
fn claude_exit_before_first_scan_clears_hook_approval() {
    replay_claude_exit(ScanOrder::NoHeartbeat);
}

#[derive(PartialEq)]
enum ScanOrder {
    BeforeHook,
    AfterHook,
    NoHeartbeat,
}

fn replay_claude_exit(scan: ScanOrder) {
    let mut engine = StateEngine::new();

    let heartbeat = NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::ClaudeCode,
        role: ProcessRole::StandaloneAgent,
        pid: 4242,
        started_at: 1000,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: Some("main".into()),
        window_ref: iterm_l1(),
        seen_at: 10_002,
    };
    if scan == ScanOrder::BeforeHook {
        engine.apply(heartbeat.clone());
    }

    let notifs = engine.apply(NormalizedEvent::ApprovalAsked {
        agent_type: AgentType::ClaudeCode,
        session_id: "cc_1".into(),
        request_id: None,
        action: "Bash".into(),
        summary: Some("Bash".into()),
        is_supplemental: false,
        source: SignalSource::Hook,
        event_id: None,
        conn_gen: None,
        source_seq: None,
        event_at: 10_001,
        received_at: 10_003,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        pid: Some(4242),
        started_at: Some(1000),
        server_id: None,
    });
    assert_eq!(notifs.len(), 1);
    if scan == ScanOrder::AfterHook {
        engine.apply(heartbeat);
    }
    let live = engine.snapshot(10_004);
    assert_eq!(live.total_sessions, 1);
    assert!(!live.sessions[0].is_placeholder);
    if scan != ScanOrder::NoHeartbeat {
        assert_eq!(live.sessions[0].window_ref, iterm_l1());
    }
    assert_eq!(live.pending_approval_requests, 1);

    engine.tick(10_004 + 600_000);
    assert_eq!(engine.snapshot(610_004).pending_approval_requests, 1);

    engine.apply(NormalizedEvent::ProcessExited {
        pid: 4242,
        started_at: 1000,
        exited_at: 620_000,
    });
    assert_eq!(engine.snapshot(620_001).pending_approval_requests, 0);

    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::ClaudeCode,
        role: ProcessRole::StandaloneAgent,
        pid: 4242,
        started_at: 1000,
        cwd: Some("/Users/dev/mirai".into()),
        git_branch: None,
        window_ref: iterm_l1(),
        seen_at: 625_000,
    });
    engine.tick(655_000);
    assert_eq!(engine.snapshot(655_000).total_sessions, 0);

    engine.apply(NormalizedEvent::ProcessHeartbeat {
        agent_type: AgentType::ClaudeCode,
        role: ProcessRole::StandaloneAgent,
        pid: 4242,
        started_at: 700_000,
        cwd: Some("/Users/dev/other".into()),
        git_branch: None,
        window_ref: iterm_l1(),
        seen_at: 700_100,
    });
    assert_eq!(engine.snapshot(700_200).total_sessions, 1);
}
