use crate::engine::model::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;

const MAX_SEEN_EVENT_IDS: usize = 256;
const MAX_RESOLVED_APPROVALS: usize = 256;
const MAX_ACTIVITY_POINTS: usize = 180;
const COMPLETED_TO_IDLE_MS: u64 = 5 * 60 * 1000;
const EXITED_RETENTION_MS: u64 = 30 * 1000;
const EXITED_TOMBSTONE_MAX: usize = 512;

pub struct StateEngine {
    processes: HashMap<String, ProcessInstance>,
    herdr: HashMap<String, HerdrTerminal>,
    exited_process_tombstones: VecDeque<String>,
    sessions: HashMap<String, LogicalSession>,
    window_bindings: HashMap<String, WindowBinding>,
    adapters: HashMap<AgentType, AdapterStatus>,
    // The adapter increments its generation across restarts, even when the server ID changes.
    conn_generations: HashMap<AgentType, (u64, String)>,
    activity_history: VecDeque<ActivityPoint>,
    last_activity_bucket: u64,
}

impl StateEngine {
    pub fn new() -> Self {
        let mut adapters = HashMap::new();
        adapters.insert(
            AgentType::OpenCode,
            AdapterStatus {
                agent_type: AgentType::OpenCode,
                health: AdapterHealth::Discovering,
                version: None,
                server_id: None,
                detail: Some("Looking for local OpenCode service".to_string()),
                updated_at: 0,
            },
        );
        adapters.insert(
            AgentType::ClaudeCode,
            AdapterStatus {
                agent_type: AgentType::ClaudeCode,
                health: AdapterHealth::Discovering,
                version: None,
                server_id: None,
                detail: Some("Starting local hook listener".to_string()),
                updated_at: 0,
            },
        );

        Self {
            processes: HashMap::new(),
            herdr: HashMap::new(),
            exited_process_tombstones: VecDeque::new(),
            sessions: HashMap::new(),
            window_bindings: HashMap::new(),
            adapters,
            conn_generations: HashMap::new(),
            activity_history: VecDeque::new(),
            last_activity_bucket: 0,
        }
    }

    pub fn process_key(pid: u32, started_at: u64) -> String {
        format!("{}:{}", pid, started_at)
    }

    pub fn session_key(agent_type: AgentType, session_id: &str) -> String {
        format!("{}:{}", agent_type.as_str(), session_id)
    }

    pub fn set_manual_window_binding(
        &mut self,
        session_key: &str,
        window_ref: WindowRef,
        now_ms: u64,
    ) {
        self.window_bindings.insert(
            session_key.to_string(),
            WindowBinding {
                session_key: session_key.to_string(),
                process_key: None,
                window_ref,
                evidence_source: "manual".to_string(),
                confidence: Confidence::High,
                verified_at: now_ms,
                manual: true,
            },
        );
    }

    pub fn apply(&mut self, event: NormalizedEvent) -> Vec<NotificationTrigger> {
        self.apply_inner(event, true)
    }

    fn apply_inner(
        &mut self,
        event: NormalizedEvent,
        emit_notifications: bool,
    ) -> Vec<NotificationTrigger> {
        let mut notifications = Vec::new();
        match event {
            NormalizedEvent::HerdrSnapshot(terminals) => {
                self.herdr.clear();
                for (pid, start, terminal) in terminals {
                    let key = Self::process_key(pid, start);
                    if self.processes.get(&key).is_some_and(|p| p.alive) {
                        self.herdr.insert(key, terminal);
                    }
                }
            }
            NormalizedEvent::ProcessHeartbeat {
                agent_type,
                role,
                pid,
                started_at,
                cwd,
                git_branch,
                window_ref,
                seen_at,
            } => {
                let pkey = Self::process_key(pid, started_at);
                if self.exited_process_tombstones.contains(&pkey) {
                    return notifications;
                }
                let entry = self
                    .processes
                    .entry(pkey.clone())
                    .or_insert_with(|| ProcessInstance {
                        process_key: pkey.clone(),
                        agent_type,
                        role,
                        pid,
                        started_at,
                        cwd: cwd.clone(),
                        git_branch: git_branch.clone(),
                        alive: true,
                        exited_at: None,
                        last_seen_at: seen_at,
                        window_ref: window_ref.clone(),
                        // A hook can identify the exact process before its first scan.
                        attached_session_keys: self
                            .sessions
                            .values()
                            .filter(|s| {
                                s.agent_type == agent_type
                                    && s.process_key.as_deref() == Some(&pkey)
                            })
                            .map(|s| s.session_key.clone())
                            .collect(),
                    });
                entry.alive = true;
                entry.last_seen_at = entry.last_seen_at.max(seen_at);
                if cwd.is_some() {
                    entry.cwd = cwd;
                }
                if git_branch.is_some() {
                    entry.git_branch = git_branch;
                }
                if window_ref.level != FocusLevel::None {
                    entry.window_ref = window_ref;
                }
            }

            NormalizedEvent::ProcessExited {
                pid,
                started_at,
                exited_at,
            } => {
                let pkey = Self::process_key(pid, started_at);
                self.record_exited_tombstone(&pkey);
                self.herdr.remove(&pkey);

                if let Some(proc_inst) = self.processes.get_mut(&pkey) {
                    proc_inst.alive = false;
                    proc_inst.exited_at = Some(exited_at);
                }

                let placeholder = format!("proc:{pkey}");
                let herdr_closed = self.processes.get(&pkey).is_some_and(|p| {
                    p.role == ProcessRole::HostApp && p.agent_type == AgentType::Herdr
                });
                if herdr_closed {
                    for process in self.processes.values_mut() {
                        if process.window_ref.bundle_or_exe.as_deref() == Some("dev.herdr.app") {
                            process.window_ref = WindowRef::default();
                        }
                    }
                }
                self.window_bindings.retain(|key, binding| {
                    key != &placeholder
                        && (binding.manual || binding.process_key.as_deref() != Some(&pkey))
                        && !(herdr_closed
                            && binding.window_ref.bundle_or_exe.as_deref() == Some("dev.herdr.app"))
                });

                // A short-lived agent can exit after a hook but before its first heartbeat.
                for sess in self
                    .sessions
                    .values_mut()
                    .filter(|s| s.process_key.as_deref() == Some(&pkey))
                {
                    sess.execution_status = ExecutionStatus::Exited;
                    sess.last_state_at = sess.last_state_at.max(exited_at);
                    for id in std::mem::take(&mut sess.approvals).into_keys() {
                        push_bounded(&mut sess.resolved_approvals, id, MAX_RESOLVED_APPROVALS);
                    }
                }
            }

            NormalizedEvent::SessionStateChanged {
                agent_type,
                session_id,
                status,
                source,
                confidence,
                event_id,
                conn_gen,
                source_seq,
                event_at,
                received_at,
                title,
                tool_name,
                cwd,
                git_branch,
                pid,
                started_at,
                server_id,
                window_ref,
                hook_connected,
            } => {
                // P0-1: Check connection generation BEFORE creating session or registering event_id!
                if !self.check_and_advance_conn_gen(agent_type, server_id.as_deref(), conn_gen) {
                    return notifications;
                }

                let pkey_opt = match (pid, started_at) {
                    (Some(p), Some(s)) => {
                        let pk = Self::process_key(p, s);
                        if self.exited_process_tombstones.contains(&pk) {
                            return notifications;
                        }
                        Some(pk)
                    }
                    _ => None,
                };

                let skey = Self::session_key(agent_type, &session_id);
                let prev_status = self.sessions.get(&skey).map(|s| s.execution_status);
                let status = if agent_type == AgentType::OpenCode
                    && status == ExecutionStatus::Idle
                    && matches!(
                        prev_status,
                        Some(ExecutionStatus::Running | ExecutionStatus::Completed)
                    ) {
                    ExecutionStatus::Completed
                } else {
                    status
                };

                {
                    let sess = self.get_or_create_session(
                        &skey,
                        agent_type,
                        &session_id,
                        source,
                        confidence,
                        event_at,
                        received_at,
                    );

                    if !Self::accept_cursor_and_event_id(
                        sess,
                        source,
                        server_id.as_deref(),
                        conn_gen,
                        source_seq,
                        event_id.as_deref(),
                        event_at,
                        true,
                    ) {
                        return notifications;
                    }

                    if sess.execution_status == ExecutionStatus::Exited
                        && event_at <= sess.last_state_at
                    {
                        return notifications;
                    }

                    if let Some(t) = title {
                        sess.title = Some(t);
                    }
                    if let Some(c) = cwd {
                        sess.cwd = Some(c);
                    }
                    if let Some(b) = git_branch {
                        sess.git_branch = Some(b);
                    }
                    if let Some(sid) = server_id {
                        sess.server_id = Some(sid);
                    }
                    if hook_connected {
                        sess.flags.hook_connected = true;
                    }
                    sess.flags.needs_resync = false;
                    sess.source = source;
                    sess.confidence = confidence;
                    sess.execution_status = status;
                    sess.last_state_at = sess.last_state_at.max(event_at);
                    sess.received_at = received_at;

                    // P1-3: Carefully handle ID-less approvals on Running / Completed without batch-wiping unrelated tools!
                    if matches!(status, ExecutionStatus::Running) {
                        let mut resolved_ids = Vec::new();
                        let idless_count =
                            sess.approvals.values().filter(|r| !r.has_stable_id).count();
                        for (req_id, req) in sess.approvals.iter_mut() {
                            if req.has_stable_id {
                                continue;
                            }
                            let matches_tool = match tool_name.as_deref() {
                                Some(tn) => {
                                    req.action.eq_ignore_ascii_case(tn)
                                        || req.action.eq_ignore_ascii_case("permission")
                                        || req.action.eq_ignore_ascii_case("approval")
                                }
                                None => idless_count == 1,
                            };

                            if matches_tool {
                                req.state = ApprovalState::Resolved;
                                req.updated_at = event_at;
                                resolved_ids.push(req_id.clone());
                            } else if req.state == ApprovalState::Pending {
                                // Unrelated tool started while ID-less approval was pending -> mark Uncertain instead of silently clearing!
                                req.state = ApprovalState::Uncertain;
                                req.updated_at = event_at;
                            }
                        }
                        for id in resolved_ids {
                            sess.approvals.remove(&id);
                            push_bounded(&mut sess.resolved_approvals, id, MAX_RESOLVED_APPROVALS);
                        }
                    } else if matches!(
                        status,
                        ExecutionStatus::Completed
                            | ExecutionStatus::Idle
                            | ExecutionStatus::Exited
                    ) {
                        // On explicit Stop/Idle, mark remaining ID-less pending approvals as Uncertain
                        // unless there was only a single supplemental generic prompt, or clear on explicit completion
                        // Wait: if Claude Code fires Stop after manual rejection, marking Uncertain ensures user checks terminal
                        // while avoiding fake stuck Pending alert; if only 1 completed cleanly, resolve it.
                        let mut resolved_ids = Vec::new();
                        for (req_id, req) in sess.approvals.iter_mut() {
                            if !req.has_stable_id {
                                req.state = ApprovalState::Resolved;
                                req.updated_at = event_at;
                                resolved_ids.push(req_id.clone());
                            }
                        }
                        for id in resolved_ids {
                            sess.approvals.remove(&id);
                            push_bounded(&mut sess.resolved_approvals, id, MAX_RESOLVED_APPROVALS);
                        }
                    }

                    if let Some(ref pk) = pkey_opt {
                        sess.process_key = Some(pk.clone());
                    }
                }

                if let Some(ref pk) = pkey_opt {
                    self.attach_session_to_process(pk, &skey, window_ref.as_ref(), received_at);
                } else if let Some(wref) = window_ref {
                    if wref.level != FocusLevel::None {
                        self.update_window_binding(
                            &skey,
                            None,
                            wref,
                            "event_window_ref",
                            confidence,
                            received_at,
                        );
                    }
                }

                if emit_notifications && prev_status != Some(status) {
                    if let Some(sess) = self.sessions.get(&skey) {
                        let project_name =
                            extract_project_name(sess.cwd.as_deref(), sess.title.as_deref());
                        if status == ExecutionStatus::Completed
                            && prev_status == Some(ExecutionStatus::Running)
                        {
                            notifications.push(NotificationTrigger {
                                session_key: skey.clone(),
                                request_id: None,
                                kind: NotificationKind::Completed,
                                agent_label: agent_type.display_name().to_string(),
                                project_name,
                                detail: "Task completed".to_string(),
                            });
                        } else if status == ExecutionStatus::Error {
                            notifications.push(NotificationTrigger {
                                session_key: skey.clone(),
                                request_id: None,
                                kind: NotificationKind::Error,
                                agent_label: agent_type.display_name().to_string(),
                                project_name,
                                detail: "Agent reported an error".to_string(),
                            });
                        }
                    }
                }
            }

            NormalizedEvent::SessionMetadataUpdated {
                agent_type,
                session_id,
                title,
                cwd,
                git_branch,
                conn_gen,
                server_id,
            } => {
                if !self.check_and_advance_conn_gen(agent_type, server_id.as_deref(), conn_gen) {
                    return notifications;
                }

                let skey = Self::session_key(agent_type, &session_id);
                if let Some(sess) = self.sessions.get_mut(&skey) {
                    if let Some(title) = title {
                        sess.title = Some(title);
                    }
                    if let Some(cwd) = cwd {
                        sess.cwd = Some(cwd);
                    }
                    if let Some(git_branch) = git_branch {
                        sess.git_branch = Some(git_branch);
                    }
                }
            }

            NormalizedEvent::ApprovalAsked {
                agent_type,
                session_id,
                request_id,
                action,
                summary,
                is_supplemental,
                source,
                event_id,
                conn_gen,
                source_seq,
                event_at,
                received_at,
                cwd,
                git_branch,
                pid,
                started_at,
                server_id,
            } => {
                // P0-1: Reject stale connection generation BEFORE any state mutation or event_id registration!
                if !self.check_and_advance_conn_gen(agent_type, server_id.as_deref(), conn_gen) {
                    return notifications;
                }

                let pkey_opt = match (pid, started_at) {
                    (Some(p), Some(s)) => {
                        let pk = Self::process_key(p, s);
                        if self.exited_process_tombstones.contains(&pk) {
                            return notifications;
                        }
                        Some(pk)
                    }
                    _ => None,
                };

                let skey = Self::session_key(agent_type, &session_id);
                let has_stable_id = request_id.is_some();

                let mut should_notify = false;
                let final_req_key;
                let project_name;

                {
                    let sess = self.get_or_create_session(
                        &skey,
                        agent_type,
                        &session_id,
                        source,
                        Confidence::High,
                        event_at,
                        received_at,
                    );

                    // P0-1: Check cursor (conn_gen, seq) BEFORE registering event_id!
                    if !Self::accept_cursor_and_event_id(
                        sess,
                        source,
                        server_id.as_deref(),
                        conn_gen,
                        source_seq,
                        event_id.as_deref(),
                        event_at,
                        false,
                    ) {
                        return notifications;
                    }

                    if let Some(c) = cwd {
                        sess.cwd = Some(c);
                    }
                    if let Some(b) = git_branch {
                        sess.git_branch = Some(b);
                    }
                    if let Some(sid) = server_id {
                        sess.server_id = Some(sid);
                    }
                    if let Some(ref pk) = pkey_opt {
                        sess.process_key = Some(pk.clone());
                    }
                    sess.flags.needs_resync = false;
                    sess.flags.hook_connected = true;
                    sess.last_state_at = sess.last_state_at.max(event_at);
                    sess.received_at = received_at;

                    if has_stable_id {
                        let req_key = request_id.unwrap();
                        if sess.resolved_approvals.iter().any(|x| x == &req_key) {
                            return notifications;
                        }
                        if let Some(existing) = sess.approvals.get_mut(&req_key) {
                            existing.updated_at = existing.updated_at.max(event_at);
                        } else {
                            sess.approvals.insert(
                                req_key.clone(),
                                ApprovalRequest {
                                    request_id: req_key.clone(),
                                    state: ApprovalState::Pending,
                                    action: action.clone(),
                                    summary: summary.clone(),
                                    asked_at: event_at,
                                    updated_at: event_at,
                                    notified: emit_notifications,
                                    has_stable_id: true,
                                },
                            );
                            should_notify = emit_notifications;
                        }
                        final_req_key = req_key;
                    } else {
                        // P1-3: ID-less approval deduplication (e.g., Claude PermissionRequest + Notification)
                        if is_supplemental {
                            // If ANY ID-less approval is already Pending on this session, treat as supplemental reminder (no duplicate!)
                            if let Some(existing) = sess
                                .approvals
                                .values_mut()
                                .find(|r| !r.has_stable_id && r.state == ApprovalState::Pending)
                            {
                                existing.updated_at = existing.updated_at.max(event_at);
                                return notifications;
                            }
                        } else {
                            // If a supplemental generic approval arrived slightly earlier, upgrade it in place without double-notifying!
                            if let Some(existing) = sess.approvals.values_mut().find(|r| {
                                !r.has_stable_id
                                    && r.state == ApprovalState::Pending
                                    && (r.action.eq_ignore_ascii_case("permission")
                                        || r.action.eq_ignore_ascii_case(&action))
                            }) {
                                existing.action = action.clone();
                                if summary.is_some() {
                                    existing.summary = summary.clone();
                                }
                                existing.updated_at = existing.updated_at.max(event_at);
                                return notifications;
                            }
                        }

                        let req_key = format!("idless:{}:{}", action.to_lowercase(), event_at);
                        sess.approvals.insert(
                            req_key.clone(),
                            ApprovalRequest {
                                request_id: req_key.clone(),
                                state: ApprovalState::Pending,
                                action: action.clone(),
                                summary: summary.clone(),
                                asked_at: event_at,
                                updated_at: event_at,
                                notified: emit_notifications,
                                has_stable_id: false,
                            },
                        );
                        should_notify = emit_notifications;
                        final_req_key = req_key;
                    }

                    project_name = extract_project_name(sess.cwd.as_deref(), sess.title.as_deref());
                }

                if let Some(ref pk) = pkey_opt {
                    self.attach_session_to_process(pk, &skey, None, received_at);
                }

                if should_notify {
                    notifications.push(NotificationTrigger {
                        session_key: skey,
                        request_id: Some(final_req_key),
                        kind: NotificationKind::ApprovalPending,
                        agent_label: agent_type.display_name().to_string(),
                        project_name,
                        detail: summary.unwrap_or(action),
                    });
                }
            }

            NormalizedEvent::ApprovalResolved {
                agent_type,
                session_id,
                request_id,
                cancelled,
                uncertain,
                source,
                event_id,
                conn_gen,
                source_seq,
                event_at,
                received_at,
                server_id,
            } => {
                // P0-1: Check connection generation BEFORE mutating state or recording event_id!
                if !self.check_and_advance_conn_gen(agent_type, server_id.as_deref(), conn_gen) {
                    return notifications;
                }

                let skey = Self::session_key(agent_type, &session_id);
                if !self.sessions.contains_key(&skey) {
                    if let Some(req_id) = request_id {
                        let sess = self.get_or_create_session(
                            &skey,
                            agent_type,
                            &session_id,
                            source,
                            Confidence::High,
                            event_at,
                            received_at,
                        );
                        if !Self::accept_cursor_and_event_id(
                            sess,
                            source,
                            server_id.as_deref(),
                            conn_gen,
                            source_seq,
                            event_id.as_deref(),
                            event_at,
                            false,
                        ) {
                            return notifications;
                        }
                        if let Some(sid) = server_id {
                            sess.server_id = Some(sid);
                        }
                        push_bounded(&mut sess.resolved_approvals, req_id, MAX_RESOLVED_APPROVALS);
                    }
                    return notifications;
                }

                let sess = self.sessions.get_mut(&skey).unwrap();
                if !Self::accept_cursor_and_event_id(
                    sess,
                    source,
                    server_id.as_deref(),
                    conn_gen,
                    source_seq,
                    event_id.as_deref(),
                    event_at,
                    false,
                ) {
                    return notifications;
                }

                sess.last_state_at = sess.last_state_at.max(event_at);
                sess.received_at = received_at;

                if let Some(req_id) = request_id {
                    if uncertain {
                        if let Some(req) = sess.approvals.get_mut(&req_id) {
                            req.state = ApprovalState::Uncertain;
                            req.updated_at = event_at;
                        }
                    } else {
                        sess.approvals.remove(&req_id);
                        push_bounded(&mut sess.resolved_approvals, req_id, MAX_RESOLVED_APPROVALS);
                    }
                } else {
                    let idless_keys: Vec<String> = sess
                        .approvals
                        .iter()
                        .filter(|(_, r)| !r.has_stable_id)
                        .map(|(k, _)| k.clone())
                        .collect();

                    if uncertain || idless_keys.len() > 1 {
                        for k in idless_keys {
                            if let Some(req) = sess.approvals.get_mut(&k) {
                                req.state = ApprovalState::Uncertain;
                                req.updated_at = event_at;
                            }
                        }
                    } else if let Some(only_key) = idless_keys.into_iter().next() {
                        if cancelled {
                            if let Some(req) = sess.approvals.get_mut(&only_key) {
                                req.state = ApprovalState::Cancelled;
                            }
                        }
                        sess.approvals.remove(&only_key);
                        push_bounded(
                            &mut sess.resolved_approvals,
                            only_key,
                            MAX_RESOLVED_APPROVALS,
                        );
                    }
                }
            }

            NormalizedEvent::AdapterHealthChanged {
                agent_type,
                health,
                version,
                server_id,
                detail,
                updated_at,
            } => {
                let status = self
                    .adapters
                    .entry(agent_type)
                    .or_insert_with(|| AdapterStatus {
                        agent_type,
                        health,
                        version: None,
                        server_id: None,
                        detail: None,
                        updated_at,
                    });
                status.health = health;
                if version.is_some() {
                    status.version = version;
                }
                if server_id.is_some() {
                    status.server_id = server_id;
                }
                status.detail = detail;
                status.updated_at = updated_at;

                if matches!(health, AdapterHealth::Offline | AdapterHealth::Reconnecting) {
                    for sess in self.sessions.values_mut() {
                        if sess.agent_type == agent_type
                            && sess.execution_status != ExecutionStatus::Exited
                        {
                            sess.flags.needs_resync = true;
                        }
                    }
                }
            }

            NormalizedEvent::AuthoritativeSnapshot {
                agent_type,
                server_id,
                conn_gen,
                synced_at,
                approvals_authoritative,
                sessions: snap_sessions,
                approvals: snap_approvals,
                buffered_events,
            } => {
                // P0-3: Reject stale connection generation completely with zero side effects!
                if !self.check_and_advance_conn_gen(agent_type, Some(&server_id), Some(conn_gen)) {
                    return notifications;
                }

                // P1-1: Capture already-notified pending approval keys BEFORE atomic merge
                let previously_notified: HashSet<(String, String)> = self
                    .sessions
                    .iter()
                    .flat_map(|(skey, sess)| {
                        sess.approvals
                            .iter()
                            .filter(|(_, req)| req.notified)
                            .map(move |(req_id, _)| (skey.clone(), req_id.clone()))
                    })
                    .collect();

                let mut snap_approval_map: HashMap<String, Vec<SnapshotApprovalItem>> =
                    HashMap::new();
                for item in snap_approvals {
                    snap_approval_map
                        .entry(item.session_id.clone())
                        .or_default()
                        .push(item);
                }

                let mut active_session_keys: HashSet<String> = HashSet::new();

                for s_item in snap_sessions {
                    let skey = Self::session_key(agent_type, &s_item.session_id);
                    active_session_keys.insert(skey.clone());

                    let sess = self.get_or_create_session(
                        &skey,
                        agent_type,
                        &s_item.session_id,
                        SignalSource::ServerSnapshot,
                        Confidence::High,
                        s_item.updated_at,
                        synced_at,
                    );

                    if let Some(t) = s_item.title {
                        sess.title = Some(t);
                    }
                    if let Some(c) = s_item.cwd {
                        sess.cwd = Some(c);
                    }
                    if let Some(b) = s_item.git_branch {
                        sess.git_branch = Some(b);
                    }
                    sess.server_id = Some(server_id.clone());
                    sess.flags.needs_resync = !approvals_authoritative;
                    sess.flags.hook_connected = true;

                    // OpenCode's active list is sampled now, but the session's last edit
                    // may predate a start/stop that happened while disconnected.
                    let fresh_activity = agent_type == AgentType::OpenCode
                        && approvals_authoritative
                        && synced_at >= sess.last_state_at
                        && (sess.execution_status == ExecutionStatus::Running
                            || s_item.execution_status == ExecutionStatus::Running);
                    if fresh_activity
                        || s_item.updated_at >= sess.last_state_at
                        || sess.execution_status == ExecutionStatus::Unknown
                    {
                        sess.execution_status = s_item.execution_status;
                        sess.last_state_at = sess.last_state_at.max(s_item.updated_at);
                    }
                    sess.received_at = synced_at;
                }

                for (sid, items) in &snap_approval_map {
                    let skey = Self::session_key(agent_type, sid);
                    active_session_keys.insert(skey.clone());
                    let asked_ts = items.first().map(|i| i.asked_at).unwrap_or(synced_at);
                    let sess = self.get_or_create_session(
                        &skey,
                        agent_type,
                        sid,
                        SignalSource::ServerSnapshot,
                        Confidence::High,
                        asked_ts,
                        synced_at,
                    );
                    sess.server_id = Some(server_id.clone());
                    sess.flags.needs_resync = !approvals_authoritative;
                    sess.flags.hook_connected = true;
                }

                let server_session_keys: Vec<String> = self
                    .sessions
                    .iter()
                    .filter(|(_, s)| {
                        // One OpenCode service owns the full pending list. A replacement
                        // can omit old sessions from both the active and recent lists.
                        s.agent_type == agent_type
                            && (s.server_id.as_deref() == Some(server_id.as_str())
                                || (agent_type == AgentType::OpenCode
                                    && approvals_authoritative
                                    && s.server_id.is_some()))
                    })
                    .map(|(k, _)| k.clone())
                    .collect();

                for skey in server_session_keys {
                    let Some(sess) = self.sessions.get_mut(&skey) else {
                        continue;
                    };
                    sess.flags.needs_resync = !approvals_authoritative;
                    let items = snap_approval_map
                        .get(&sess.session_id)
                        .cloned()
                        .unwrap_or_default();
                    let snap_req_ids: HashSet<String> =
                        items.iter().map(|i| i.request_id.clone()).collect();

                    // P0-2: ONLY clear absent approvals if approvals_authoritative == true!
                    if approvals_authoritative {
                        let stale_keys: Vec<String> = sess
                            .approvals
                            .iter()
                            .filter(|(req_id, req)| {
                                req.has_stable_id
                                    && !snap_req_ids.contains(*req_id)
                                    && req.asked_at <= synced_at
                            })
                            .map(|(k, _)| k.clone())
                            .collect();
                        for k in stale_keys {
                            sess.approvals.remove(&k);
                            push_bounded(&mut sess.resolved_approvals, k, MAX_RESOLVED_APPROVALS);
                        }
                    }

                    // Merge snapshot pending approvals (silently — defer notifications until buffered SSE events are replayed!)
                    for item in items {
                        if sess
                            .resolved_approvals
                            .iter()
                            .any(|r| r == &item.request_id)
                        {
                            continue;
                        }
                        if !sess.approvals.contains_key(&item.request_id) {
                            sess.approvals.insert(
                                item.request_id.clone(),
                                ApprovalRequest {
                                    request_id: item.request_id.clone(),
                                    state: ApprovalState::Pending,
                                    action: item.action.clone(),
                                    summary: item.summary.clone(),
                                    asked_at: item.asked_at,
                                    updated_at: synced_at,
                                    notified: false,
                                    has_stable_id: true,
                                },
                            );
                        }
                    }

                    if !active_session_keys.contains(&skey)
                        && sess.execution_status == ExecutionStatus::Running
                        && sess.last_state_at <= synced_at
                    {
                        sess.execution_status = ExecutionStatus::Idle;
                    }
                }

                // P1-1: Replay all buffered SSE events silently BEFORE deciding which approvals to notify!
                for ev in buffered_events {
                    let _ = self.apply_inner(ev, false);
                }

                // P1-1: Now notify ONLY for approvals that are STILL Pending and were not previously notified!
                if emit_notifications {
                    for (skey, sess) in self.sessions.iter_mut() {
                        if sess.agent_type != agent_type {
                            continue;
                        }
                        let project_name =
                            extract_project_name(sess.cwd.as_deref(), sess.title.as_deref());
                        for (req_id, req) in sess.approvals.iter_mut() {
                            if req.state == ApprovalState::Pending
                                && !req.notified
                                && !previously_notified.contains(&(skey.clone(), req_id.clone()))
                            {
                                req.notified = true;
                                notifications.push(NotificationTrigger {
                                    session_key: skey.clone(),
                                    request_id: Some(req_id.clone()),
                                    kind: NotificationKind::ApprovalPending,
                                    agent_label: agent_type.display_name().to_string(),
                                    project_name: project_name.clone(),
                                    detail: req
                                        .summary
                                        .clone()
                                        .unwrap_or_else(|| req.action.clone()),
                                });
                            }
                        }
                    }
                }
            }
        }

        notifications
    }

    pub fn tick(&mut self, now_ms: u64) {
        for sess in self.sessions.values_mut() {
            if sess.execution_status == ExecutionStatus::Completed
                && now_ms.saturating_sub(sess.last_state_at) >= COMPLETED_TO_IDLE_MS
            {
                sess.execution_status = ExecutionStatus::Idle;
            }
        }

        let expired_sessions: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.execution_status == ExecutionStatus::Exited
                    && now_ms.saturating_sub(s.last_state_at) >= EXITED_RETENTION_MS
            })
            .map(|(k, _)| k.clone())
            .collect();
        for skey in expired_sessions {
            if let Some(key) = self.sessions.remove(&skey).and_then(|s| s.process_key) {
                if let Some(process) = self.processes.get_mut(&key) {
                    process.attached_session_keys.retain(|id| id != &skey);
                }
            }
            self.window_bindings.remove(&skey);
        }

        self.processes.retain(|_, p| {
            p.alive
                || p.exited_at
                    .map(|t| now_ms.saturating_sub(t) < EXITED_RETENTION_MS)
                    .unwrap_or(false)
        });

        let bucket = now_ms / 10_000;
        if bucket > self.last_activity_bucket {
            self.last_activity_bucket = bucket;
            let (running, waiting) = self.count_live_activity();
            self.activity_history.push_back(ActivityPoint {
                ts: now_ms,
                running,
                waiting,
            });
            while self.activity_history.len() > MAX_ACTIVITY_POINTS {
                self.activity_history.pop_front();
            }
        }
    }

    pub fn snapshot(&self, now_ms: u64) -> EngineSnapshot {
        let mut views: Vec<SessionView> = Vec::new();

        let mut tui_hosts_by_app: BTreeMap<String, WindowRef> = BTreeMap::new();
        for proc_inst in self.processes.values() {
            if proc_inst.alive && proc_inst.window_ref.level != FocusLevel::None {
                if let Some(app) = &proc_inst.window_ref.app_name {
                    tui_hosts_by_app
                        .entry(app.clone())
                        .or_insert_with(|| proc_inst.window_ref.clone());
                }
            }
        }

        for sess in self.sessions.values() {
            let pending_approvals: Vec<ApprovalRequest> = sess
                .approvals
                .values()
                .filter(|a| a.state == ApprovalState::Pending)
                .cloned()
                .collect();
            let uncertain_approvals: Vec<ApprovalRequest> = sess
                .approvals
                .values()
                .filter(|a| a.state == ApprovalState::Uncertain)
                .cloned()
                .collect();

            let display_status = derive_display_status(
                sess.execution_status,
                !pending_approvals.is_empty(),
                !uncertain_approvals.is_empty(),
            );

            let window_ref = self.resolve_window_ref(sess);

            views.push(SessionView {
                key: sess.session_key.clone(),
                herdr: sess
                    .process_key
                    .as_ref()
                    .filter(|_| sess.execution_status != ExecutionStatus::Exited)
                    .and_then(|key| self.herdr.get(key))
                    .cloned(),
                agent_type: sess.agent_type,
                agent_label: sess.agent_type.display_name().to_string(),
                session_id: Some(sess.session_id.clone()),
                title: sess.title.clone(),
                project_name: extract_project_name(sess.cwd.as_deref(), sess.title.as_deref()),
                cwd: sess.cwd.clone(),
                git_branch: sess.git_branch.clone(),
                execution_status: sess.execution_status,
                display_status,
                pending_approvals,
                uncertain_approvals,
                source: sess.source,
                confidence: sess.confidence,
                flags: sess.flags.clone(),
                window_ref,
                last_state_at: sess.last_state_at,
                is_placeholder: false,
            });
        }

        for proc_inst in self.processes.values() {
            if !proc_inst.alive {
                continue;
            }
            if proc_inst.role != ProcessRole::StandaloneAgent {
                continue;
            }
            if !proc_inst.attached_session_keys.is_empty() {
                continue;
            }
            let key = format!("proc:{}", proc_inst.process_key);
            let window_ref = self
                .window_bindings
                .get(&key)
                .map(|binding| &binding.window_ref)
                .unwrap_or(&proc_inst.window_ref)
                .clone();
            views.push(SessionView {
                key,
                agent_type: proc_inst.agent_type,
                herdr: self.herdr.get(&proc_inst.process_key).cloned(),
                agent_label: proc_inst.agent_type.display_name().to_string(),
                session_id: None,
                title: None,
                project_name: extract_project_name(proc_inst.cwd.as_deref(), None),
                cwd: proc_inst.cwd.clone(),
                git_branch: proc_inst.git_branch.clone(),
                execution_status: ExecutionStatus::Unknown,
                display_status: DisplayStatus::Unknown,
                pending_approvals: Vec::new(),
                uncertain_approvals: Vec::new(),
                source: SignalSource::Process,
                confidence: Confidence::Low,
                flags: SessionFlags {
                    hook_connected: false,
                    ..Default::default()
                },
                window_ref,
                last_state_at: proc_inst.started_at,
                is_placeholder: true,
            });
        }

        views.sort_by(|a, b| {
            a.display_status
                .sort_rank()
                .cmp(&b.display_status.sort_rank())
                .then_with(|| b.last_state_at.cmp(&a.last_state_at))
                .then_with(|| a.key.cmp(&b.key))
        });

        let mut running_count = 0;
        let mut pending_approval_requests = 0;
        let mut uncertain_approval_requests = 0;
        let mut completed_count = 0;
        let mut error_count = 0;
        let mut idle_count = 0;

        for v in &views {
            pending_approval_requests += v.pending_approvals.len();
            uncertain_approval_requests += v.uncertain_approvals.len();
            match v.display_status {
                DisplayStatus::Running => running_count += 1,
                DisplayStatus::Completed => completed_count += 1,
                DisplayStatus::Error => error_count += 1,
                DisplayStatus::Idle | DisplayStatus::Unknown => idle_count += 1,
                DisplayStatus::WaitingApproval
                | DisplayStatus::ApprovalUncertain
                | DisplayStatus::Exited => {}
            }
        }

        let adapters: Vec<AdapterStatus> = self.adapters.values().cloned().collect();
        let overall_health = compute_overall_health(&adapters);

        EngineSnapshot {
            generated_at: now_ms,
            overall_health,
            adapters,
            total_sessions: views.len(),
            sessions: views,
            running_count,
            pending_approval_requests,
            uncertain_approval_requests,
            completed_count,
            error_count,
            idle_count,
            activity_history: self.activity_history.iter().cloned().collect(),
            tui_host_candidates: tui_hosts_by_app.into_values().collect(),
        }
    }

    fn resolve_window_ref(&self, sess: &LogicalSession) -> WindowRef {
        if let Some(binding) = self.window_bindings.get(&sess.session_key) {
            return binding.window_ref.clone();
        }
        if let Some(ref pk) = sess.process_key {
            if let Some(p) = self.processes.get(pk) {
                if p.alive {
                    if let Some(binding) = self.window_bindings.get(&format!("proc:{pk}")) {
                        return binding.window_ref.clone();
                    }
                    if p.window_ref.level != FocusLevel::None || p.window_ref.app_name.is_some() {
                        return p.window_ref.clone();
                    }
                }
            }
        }

        // P1-5: Include ALL live TUI clients (including unknown-host TUIs!) in ambiguity check.
        // If ANY live TUI has an unknown host, DO NOT guess — return Unbound!
        let live_tuis: Vec<&ProcessInstance> = self
            .processes
            .values()
            .filter(|p| {
                p.alive && p.agent_type == sess.agent_type && p.role == ProcessRole::TuiClient
            })
            .collect();

        if !live_tuis.is_empty() {
            if live_tuis
                .iter()
                .any(|p| p.window_ref.level == FocusLevel::None || p.window_ref.app_name.is_none())
            {
                return WindowRef::default();
            }

            let distinct_apps: HashSet<&str> = live_tuis
                .iter()
                .filter_map(|p| p.window_ref.app_name.as_deref())
                .collect();
            if distinct_apps.len() == 1 {
                let host = &live_tuis[0].window_ref;
                return WindowRef {
                    level: FocusLevel::L1,
                    app_name: host.app_name.clone(),
                    bundle_or_exe: host.bundle_or_exe.clone(),
                    window_id: None,
                    tab_hint: None,
                    ambiguous: live_tuis.len() > 1,
                };
            }
        }

        WindowRef::default()
    }

    /// P0-1: Validate connection generation before mutating any session or event_id set.
    fn check_and_advance_conn_gen(
        &mut self,
        agent_type: AgentType,
        server_id: Option<&str>,
        conn_gen: Option<u64>,
    ) -> bool {
        let (Some(sid), Some(cg)) = (server_id, conn_gen) else {
            return true;
        };
        if let Some((current, server)) = self.conn_generations.get(&agent_type) {
            if cg <= *current {
                return cg == *current && server == sid;
            }
        }
        self.conn_generations
            .insert(agent_type, (cg, sid.to_owned()));
        true
    }

    /// P0-1: Check (conn_gen, source_seq) cursor BEFORE inserting event_id so rejected events have ZERO side effects!
    fn accept_cursor_and_event_id(
        sess: &mut LogicalSession,
        source: SignalSource,
        server_id: Option<&str>,
        conn_gen: Option<u64>,
        source_seq: Option<u64>,
        event_id: Option<&str>,
        event_at: u64,
        enforce_timestamp_fallback: bool,
    ) -> bool {
        let cursor_key = match server_id {
            Some(sid) if sess.agent_type != AgentType::OpenCode => format!("{:?}:{}", source, sid),
            _ => format!("{:?}", source),
        };

        // 1. Check (conn_gen, seq) FIRST — before touching seen_event_ids!
        if let Some(seq) = source_seq {
            let gen = conn_gen.unwrap_or(0);
            if let Some(&(prev_gen, prev_seq)) = sess.source_cursors.get(&cursor_key) {
                if gen < prev_gen || (gen == prev_gen && seq <= prev_seq) {
                    return false;
                }
            }
        } else if enforce_timestamp_fallback && event_at < sess.last_state_at {
            return false;
        }

        // 2. Check duplicate event_id
        if let Some(eid) = event_id {
            if sess.seen_event_ids.iter().any(|x| x == eid) {
                return false;
            }
            push_bounded(
                &mut sess.seen_event_ids,
                eid.to_string(),
                MAX_SEEN_EVENT_IDS,
            );
        }

        // 3. Commit cursor only after full acceptance
        if let Some(seq) = source_seq {
            let gen = conn_gen.unwrap_or(0);
            sess.source_cursors.insert(cursor_key, (gen, seq));
        }

        true
    }

    fn get_or_create_session(
        &mut self,
        skey: &str,
        agent_type: AgentType,
        session_id: &str,
        source: SignalSource,
        confidence: Confidence,
        event_at: u64,
        received_at: u64,
    ) -> &mut LogicalSession {
        self.sessions
            .entry(skey.to_string())
            .or_insert_with(|| LogicalSession {
                session_key: skey.to_string(),
                agent_type,
                session_id: session_id.to_string(),
                title: None,
                process_key: None,
                server_id: None,
                cwd: None,
                git_branch: None,
                execution_status: ExecutionStatus::Unknown,
                approvals: BTreeMap::new(),
                resolved_approvals: VecDeque::new(),
                flags: SessionFlags::default(),
                source,
                confidence,
                last_state_at: event_at,
                received_at,
                source_cursors: HashMap::new(),
                seen_event_ids: VecDeque::new(),
            })
    }

    fn attach_session_to_process(
        &mut self,
        pkey: &str,
        skey: &str,
        event_window_ref: Option<&WindowRef>,
        now_ms: u64,
    ) {
        let mut derived_wref: Option<WindowRef> = event_window_ref.cloned();
        if let Some(proc_inst) = self.processes.get_mut(pkey) {
            if !proc_inst.attached_session_keys.iter().any(|x| x == skey) {
                proc_inst.attached_session_keys.push(skey.to_string());
            }
            if derived_wref.is_none() && proc_inst.window_ref.level != FocusLevel::None {
                derived_wref = Some(proc_inst.window_ref.clone());
            }
        }
        if let Some(wref) = derived_wref {
            if wref.level != FocusLevel::None {
                self.update_window_binding(
                    skey,
                    Some(pkey.to_string()),
                    wref,
                    "process_tree",
                    Confidence::High,
                    now_ms,
                );
            }
        }
    }

    fn update_window_binding(
        &mut self,
        session_key: &str,
        process_key: Option<String>,
        window_ref: WindowRef,
        evidence_source: &str,
        confidence: Confidence,
        verified_at: u64,
    ) {
        if let Some(existing) = self.window_bindings.get(session_key) {
            if existing.manual {
                return;
            }
        }
        self.window_bindings.insert(
            session_key.to_string(),
            WindowBinding {
                session_key: session_key.to_string(),
                process_key,
                window_ref,
                evidence_source: evidence_source.to_string(),
                confidence,
                verified_at,
                manual: false,
            },
        );
    }

    fn record_exited_tombstone(&mut self, pkey: &str) {
        if !self.exited_process_tombstones.iter().any(|x| x == pkey) {
            push_bounded(
                &mut self.exited_process_tombstones,
                pkey.to_string(),
                EXITED_TOMBSTONE_MAX,
            );
        }
    }

    fn count_live_activity(&self) -> (usize, usize) {
        let mut running = 0;
        let mut waiting = 0;
        for s in self.sessions.values() {
            let has_pending = s
                .approvals
                .values()
                .any(|a| a.state == ApprovalState::Pending);
            if has_pending {
                waiting += s
                    .approvals
                    .values()
                    .filter(|a| a.state == ApprovalState::Pending)
                    .count();
            } else if s.execution_status == ExecutionStatus::Running {
                running += 1;
            }
        }
        (running, waiting)
    }
}

pub fn derive_display_status(
    execution_status: ExecutionStatus,
    has_pending_approval: bool,
    has_uncertain_approval: bool,
) -> DisplayStatus {
    if execution_status == ExecutionStatus::Exited {
        return DisplayStatus::Exited;
    }
    if has_pending_approval {
        return DisplayStatus::WaitingApproval;
    }
    if execution_status == ExecutionStatus::Error {
        return DisplayStatus::Error;
    }
    if has_uncertain_approval {
        return DisplayStatus::ApprovalUncertain;
    }
    match execution_status {
        ExecutionStatus::Running => DisplayStatus::Running,
        ExecutionStatus::Completed => DisplayStatus::Completed,
        ExecutionStatus::Idle => DisplayStatus::Idle,
        ExecutionStatus::Unknown => DisplayStatus::Unknown,
        ExecutionStatus::Error => DisplayStatus::Error,
        ExecutionStatus::Exited => DisplayStatus::Exited,
    }
}

fn compute_overall_health(adapters: &[AdapterStatus]) -> OverallHealth {
    if adapters.is_empty() {
        return OverallHealth::Offline;
    }
    let live = adapters
        .iter()
        .filter(|a| a.health == AdapterHealth::Live)
        .count();
    let syncing = adapters
        .iter()
        .filter(|a| {
            matches!(
                a.health,
                AdapterHealth::Discovering | AdapterHealth::Connecting | AdapterHealth::Syncing
            )
        })
        .count();

    if live == adapters.len() {
        OverallHealth::Live
    } else if syncing > 0 && live == 0 {
        OverallHealth::Syncing
    } else if live > 0 {
        OverallHealth::Partial
    } else {
        OverallHealth::Offline
    }
}

fn extract_project_name(cwd: Option<&str>, title: Option<&str>) -> String {
    if let Some(dir) = cwd {
        if let Some(name) = Path::new(dir).file_name().and_then(|n| n.to_str()) {
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    if let Some(t) = title {
        if !t.trim().is_empty() {
            return t.chars().take(28).collect();
        }
    }
    "Unknown workspace".to_string()
}

fn push_bounded(queue: &mut VecDeque<String>, value: String, max_len: usize) {
    if queue.len() >= max_len {
        queue.pop_front();
    }
    queue.push_back(value);
}
