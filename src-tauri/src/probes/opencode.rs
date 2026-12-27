use crate::engine::model::*;
use crate::probes::process::{now_millis, read_git_branch};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::StreamExt;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Deserialize)]
struct ServiceDiscovery {
    id: String,
    version: Option<String>,
    url: String,
    #[allow(dead_code)]
    pid: Option<u32>,
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ActiveSessionsResponse {
    data: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct PermissionListResponse {
    data: Vec<PermissionItem>,
}

#[derive(Debug, Deserialize)]
struct PermissionItem {
    id: String,
    #[serde(rename = "sessionID")]
    session_id: String,
    action: String,
    #[serde(default)]
    resources: Vec<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionListResponse {
    data: Vec<SessionSummaryItem>,
}

#[derive(Debug, Deserialize)]
struct SessionSummaryItem {
    id: String,
    title: Option<String>,
    location: Option<SessionLocation>,
    time: Option<SessionTime>,
}

#[derive(Debug, Deserialize)]
struct SessionLocation {
    directory: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionInfoResponse {
    data: SessionInfo,
}

#[derive(Debug, Deserialize)]
struct SessionInfo {
    title: Option<String>,
    location: Option<SessionLocation>,
}

struct SessionMetadata {
    title: Option<String>,
    cwd: Option<String>,
    git_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionTime {
    updated: Option<u64>,
    busy: Option<u64>,
    idle: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct SseEnvelope {
    id: Option<String>,
    created: Option<u64>,
    #[serde(rename = "type")]
    event_type: String,
    data: serde_json::Value,
}

struct SnapshotFetchResult {
    synced_at: u64,
    sessions: Vec<SnapshotSessionItem>,
    approvals: Vec<SnapshotApprovalItem>,
}

fn service_file_path() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    Some(
        home.join(".local")
            .join("state")
            .join("opencode")
            .join("service.json"),
    )
}

fn load_service() -> Option<ServiceDiscovery> {
    let path = service_file_path()?;
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn build_auth_header(password: Option<&str>) -> String {
    let pw = password.unwrap_or("");
    let encoded = STANDARD.encode(format!("opencode:{}", pw));
    format!("Basic {}", encoded)
}

/// OpenCode v2.6+ read-only SSE + Snapshot adapter.
pub async fn run_opencode_adapter(tx: mpsc::UnboundedSender<NormalizedEvent>) {
    run_adapter(tx, load_service, Duration::from_secs(5)).await;
}

async fn run_adapter(
    tx: mpsc::UnboundedSender<NormalizedEvent>,
    load_service: impl Fn() -> Option<ServiceDiscovery>,
    _handshake_timeout: Duration,
) {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .build()
        .expect("reqwest client");

    let mut conn_gen: u64 = 0;

    loop {
        let Some(svc) = load_service() else {
            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                agent_type: AgentType::OpenCode,
                health: AdapterHealth::Offline,
                version: None,
                server_id: None,
                detail: Some("OpenCode background service not running".to_string()),
                updated_at: now_millis(),
            });
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        };

        conn_gen += 1;
        let base_url = svc.url.trim_end_matches('/').to_string();
        let auth = build_auth_header(svc.password.as_deref());

        let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
            agent_type: AgentType::OpenCode,
            health: AdapterHealth::Connecting,
            version: svc.version.clone(),
            server_id: Some(svc.id.clone()),
            detail: Some(format!("Connecting to {}", base_url)),
            updated_at: now_millis(),
        });

        let sse_res = tokio::time::timeout(
            _handshake_timeout,
            client
                .get(format!("{}/api/event", base_url))
                .header("Authorization", &auth)
                .header("Accept", "text/event-stream")
                .send(),
        )
        .await;

        let resp = match sse_res {
            Ok(Ok(r)) if r.status().is_success() => r,
            Ok(Ok(r)) => {
                let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                    agent_type: AgentType::OpenCode,
                    health: AdapterHealth::Reconnecting,
                    version: svc.version.clone(),
                    server_id: Some(svc.id.clone()),
                    detail: Some(format!("HTTP {} from OpenCode server", r.status())),
                    updated_at: now_millis(),
                });
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
            Ok(Err(_)) => {
                let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                    agent_type: AgentType::OpenCode,
                    health: AdapterHealth::Offline,
                    version: svc.version.clone(),
                    server_id: Some(svc.id.clone()),
                    detail: Some("Cannot reach OpenCode local server".to_string()),
                    updated_at: now_millis(),
                });
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
            Err(_) => {
                let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                    agent_type: AgentType::OpenCode,
                    health: AdapterHealth::Reconnecting,
                    version: svc.version.clone(),
                    server_id: Some(svc.id.clone()),
                    detail: Some("OpenCode SSE handshake timed out".to_string()),
                    updated_at: now_millis(),
                });
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
        };

        let snap_client = client.clone();
        let snap_url = base_url.clone();
        let snap_auth = auth.clone();
        let (snap_tx, mut snap_rx) =
            tokio::sync::oneshot::channel::<Result<SnapshotFetchResult, String>>();
        let mut snap_tx = Some(snap_tx);

        let mut stream = resp.bytes_stream();
        let mut line_buf = String::new();
        let mut buffered_events: Vec<NormalizedEvent> = Vec::new();
        let mut synced = false;
        let mut connected = false;
        let mut snapshot_started = false;
        let mut stream_seq: u64 = 0;
        let mut metadata_requested = HashSet::new();
        let mut last_sse_activity = tokio::time::Instant::now();
        let handshake_deadline = tokio::time::Instant::now() + _handshake_timeout;
        let mut watchdog = tokio::time::interval(Duration::from_secs(5));
        watchdog.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                snap_result = &mut snap_rx, if snapshot_started && !synced => {
                    synced = true;
                    match snap_result {
                        Ok(Ok(fetched)) => {
                            let buffered_session_ids: HashSet<String> = buffered_events
                                .iter()
                                .filter_map(session_id_for_event)
                                .map(str::to_string)
                                .collect();
                            metadata_requested.extend(fetched.sessions.iter().filter_map(|item| {
                                let has_title = item.title.is_some();
                                let has_cwd = item.cwd.is_some();
                                (has_title && has_cwd).then(|| item.session_id.clone())
                            }));
                            // P1-1: Send snapshot + buffered SSE events together for atomic merge before notifying!
                            let _ = tx.send(NormalizedEvent::AuthoritativeSnapshot {
                                agent_type: AgentType::OpenCode,
                                server_id: svc.id.clone(),
                                conn_gen,
                                synced_at: fetched.synced_at,
                                approvals_authoritative: true,
                                sessions: fetched.sessions,
                                approvals: fetched.approvals,
                                buffered_events: std::mem::take(&mut buffered_events),
                            });
                            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                                agent_type: AgentType::OpenCode,
                                health: AdapterHealth::Live,
                                version: svc.version.clone(),
                                server_id: Some(svc.id.clone()),
                                detail: Some(format!("Connected · v{}", svc.version.as_deref().unwrap_or("2.x"))),
                                updated_at: now_millis(),
                            });
                            for session_id in buffered_session_ids {
                                request_session_metadata(
                                    &client,
                                    &base_url,
                                    &auth,
                                    &svc.id,
                                    conn_gen,
                                    session_id,
                                    &tx,
                                    &mut metadata_requested,
                                );
                            }
                        }
                        Ok(Err(err_msg)) => {
                            // P0-2: Snapshot query FAILED! Do NOT emit an empty authoritative snapshot;
                            // preserve prior state, mark Reconnecting/needs_resync, and retry!
                            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                                agent_type: AgentType::OpenCode,
                                health: AdapterHealth::Reconnecting,
                                version: svc.version.clone(),
                                server_id: Some(svc.id.clone()),
                                detail: Some(format!("Snapshot failed ({}), retrying", err_msg)),
                                updated_at: now_millis(),
                            });
                            break;
                        }
                        Err(_) => {
                            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                                agent_type: AgentType::OpenCode,
                                health: AdapterHealth::Reconnecting,
                                version: svc.version.clone(),
                                server_id: Some(svc.id.clone()),
                                detail: Some("Snapshot task cancelled, retrying".to_string()),
                                updated_at: now_millis(),
                            });
                            break;
                        }
                    }
                }

                chunk_opt = stream.next() => {
                    match chunk_opt {
                        Some(Ok(bytes)) => {
                            last_sse_activity = tokio::time::Instant::now();
                            let text = String::from_utf8_lossy(&bytes);
                            line_buf.push_str(&text);
                            while let Some(pos) = line_buf.find('\n') {
                                let line = line_buf[..pos].trim_end_matches('\r').to_string();
                                line_buf.drain(..=pos);
                                if let Some(data_str) = line.strip_prefix("data:") {
                                    let trimmed = data_str.trim();
                                    if trimmed.is_empty() {
                                        continue;
                                    }
                                    if is_server_connected(trimmed) {
                                        if !connected {
                                            connected = true;
                                            snapshot_started = true;
                                            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                                                agent_type: AgentType::OpenCode,
                                                health: AdapterHealth::Syncing,
                                                version: svc.version.clone(),
                                                server_id: Some(svc.id.clone()),
                                                detail: Some("Syncing sessions & pending approvals".to_string()),
                                                updated_at: now_millis(),
                                            });
                                            let snap_tx = snap_tx.take().expect("snapshot starts once");
                                            let snap_client = snap_client.clone();
                                            let snap_url = snap_url.clone();
                                            let snap_auth = snap_auth.clone();
                                            tokio::spawn(async move {
                                                let res = fetch_authoritative_snapshot(&snap_client, &snap_url, &snap_auth).await;
                                                let _ = snap_tx.send(res);
                                            });
                                        }
                                        continue;
                                    }
                                    stream_seq += 1;
                                    if let Some(norm) = parse_opencode_sse(trimmed, &svc.id, conn_gen, stream_seq) {
                                        if synced {
                                            let session_id = session_id_for_event(&norm).map(str::to_string);
                                            let _ = tx.send(norm);
                                            if let Some(session_id) = session_id {
                                                request_session_metadata(
                                                    &client,
                                                    &base_url,
                                                    &auth,
                                                    &svc.id,
                                                    conn_gen,
                                                    session_id,
                                                    &tx,
                                                    &mut metadata_requested,
                                                );
                                            }
                                        } else {
                                            buffered_events.push(norm);
                                        }
                                    }
                                }
                            }
                        }
                        Some(Err(_)) | None => {
                            let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                                agent_type: AgentType::OpenCode,
                                health: AdapterHealth::Reconnecting,
                                version: svc.version.clone(),
                                server_id: Some(svc.id.clone()),
                                detail: Some("SSE stream disconnected, reconnecting...".to_string()),
                                updated_at: now_millis(),
                            });
                            break;
                        }
                    }
                }

                _ = tokio::time::sleep_until(handshake_deadline), if !connected => {
                    let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                        agent_type: AgentType::OpenCode,
                        health: AdapterHealth::Reconnecting,
                        version: svc.version.clone(),
                        server_id: Some(svc.id.clone()),
                        detail: Some("OpenCode SSE handshake timed out before server.connected".to_string()),
                        updated_at: now_millis(),
                    });
                    break;
                }

                _ = watchdog.tick() => {
                    let current_service = load_service();
                    let service_changed = service_requires_reconnect(&svc, current_service.as_ref());
                    let heartbeat_stale =
                        sse_heartbeat_timed_out(last_sse_activity, tokio::time::Instant::now());
                    if service_changed || heartbeat_stale {
                        let detail = if service_changed {
                            "OpenCode service identity changed, reconnecting..."
                        } else {
                            "OpenCode SSE heartbeat timed out, reconnecting..."
                        };
                        let _ = tx.send(NormalizedEvent::AdapterHealthChanged {
                            agent_type: AgentType::OpenCode,
                            health: AdapterHealth::Reconnecting,
                            version: svc.version.clone(),
                            server_id: Some(svc.id.clone()),
                            detail: Some(detail.to_string()),
                            updated_at: now_millis(),
                        });
                        break;
                    }
                }
            }
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn session_id_for_event(event: &NormalizedEvent) -> Option<&str> {
    match event {
        NormalizedEvent::SessionStateChanged { session_id, .. }
        | NormalizedEvent::ApprovalAsked { session_id, .. }
        | NormalizedEvent::ApprovalResolved { session_id, .. } => Some(session_id),
        _ => None,
    }
}

fn is_server_connected(raw: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .is_some_and(|event| {
            event.get("type").and_then(serde_json::Value::as_str) == Some("server.connected")
        })
}

fn service_requires_reconnect(
    expected: &ServiceDiscovery,
    current: Option<&ServiceDiscovery>,
) -> bool {
    current.is_none_or(|current| current.id != expected.id || current.url != expected.url)
}

fn sse_heartbeat_timed_out(last_activity: tokio::time::Instant, now: tokio::time::Instant) -> bool {
    now.duration_since(last_activity) > Duration::from_secs(35)
}

fn request_session_metadata(
    client: &reqwest::Client,
    base_url: &str,
    auth: &str,
    server_id: &str,
    conn_gen: u64,
    session_id: String,
    tx: &mpsc::UnboundedSender<NormalizedEvent>,
    requested: &mut HashSet<String>,
) {
    if !requested.insert(session_id.clone()) {
        return;
    }

    let client = client.clone();
    let base_url = base_url.to_string();
    let auth = auth.to_string();
    let server_id = server_id.to_string();
    let tx = tx.clone();
    tokio::spawn(async move {
        let fetch = tokio::time::timeout(
            Duration::from_secs(1),
            fetch_session_metadata(&client, &base_url, &auth, &session_id),
        )
        .await;
        if let Ok(Ok(metadata)) = fetch {
            let _ = tx.send(NormalizedEvent::SessionMetadataUpdated {
                agent_type: AgentType::OpenCode,
                session_id,
                title: metadata.title,
                cwd: metadata.cwd,
                git_branch: metadata.git_branch,
                conn_gen: Some(conn_gen),
                server_id: Some(server_id),
            });
        }
    });
}

fn session_info_url(base_url: &str, session_id: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(base_url).map_err(|e| e.to_string())?;
    url.path_segments_mut()
        .map_err(|_| "OpenCode URL cannot accept path segments".to_string())?
        .extend(["api", "session", session_id]);
    Ok(url.to_string())
}

fn session_metadata_from_info(info: SessionInfo) -> SessionMetadata {
    let cwd = info.location.and_then(|location| location.directory);
    let git_branch = cwd.as_deref().and_then(read_git_branch);
    SessionMetadata {
        title: info.title,
        cwd,
        git_branch,
    }
}

#[cfg(test)]
fn parse_session_metadata(raw: &str) -> Result<SessionMetadata, String> {
    let response: SessionInfoResponse =
        serde_json::from_str(raw).map_err(|e| format!("session metadata parse error: {e}"))?;
    Ok(session_metadata_from_info(response.data))
}

async fn fetch_session_metadata(
    client: &reqwest::Client,
    base_url: &str,
    auth: &str,
    session_id: &str,
) -> Result<SessionMetadata, String> {
    let url = session_info_url(base_url, session_id)?;
    let response =
        fetch_json_strict::<SessionInfoResponse>(client, &url, auth, "session metadata").await?;
    Ok(session_metadata_from_info(response.data))
}

/// P0-2: Strictly propagate HTTP status, network, timeout, and JSON parse errors instead of returning empty lists!
async fn fetch_json_strict<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    auth: &str,
    label: &str,
) -> Result<T, String> {
    let resp = client
        .get(url)
        .header("Authorization", auth)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|e| format!("{}: {}", label, e))?;

    if !resp.status().is_success() {
        return Err(format!("{}: HTTP {}", label, resp.status()));
    }

    resp.json::<T>()
        .await
        .map_err(|e| format!("{} parse error: {}", label, e))
}

async fn fetch_authoritative_snapshot(
    client: &reqwest::Client,
    base_url: &str,
    auth: &str,
) -> Result<SnapshotFetchResult, String> {
    let synced_at = now_millis();

    let active_url = format!("{}/api/session/active", base_url);
    let perm_url = format!("{}/api/permission/request", base_url);
    let list_url = format!("{}/api/session?limit=12", base_url);

    let (active_res, perm_res, list_res) = tokio::join!(
        fetch_json_strict::<ActiveSessionsResponse>(client, &active_url, auth, "session/active"),
        fetch_json_strict::<PermissionListResponse>(client, &perm_url, auth, "permission/request"),
        fetch_json_strict::<SessionListResponse>(client, &list_url, auth, "session/list"),
    );

    // P0-2: BOTH active sessions and pending permissions MUST succeed to declare snapshot authoritative!
    let active_map = active_res?.data;
    let perms = perm_res?.data;
    let recent_sessions = list_res?.data;

    let recent_cutoff = synced_at.saturating_sub(20 * 60 * 1000);
    let mut sessions = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    for item in recent_sessions {
        let is_running = active_map.contains_key(&item.id);
        let has_perm = perms.iter().any(|p| p.session_id == item.id);
        let updated = item
            .time
            .as_ref()
            .and_then(|t| t.updated.or(t.busy).or(t.idle))
            .unwrap_or(synced_at);

        if is_running || has_perm || updated >= recent_cutoff || sessions.len() < 4 {
            let cwd = item.location.and_then(|l| l.directory);
            let git_branch = cwd.as_deref().and_then(read_git_branch);
            let execution_status = if is_running {
                ExecutionStatus::Running
            } else {
                ExecutionStatus::Idle
            };
            seen_ids.insert(item.id.clone());
            sessions.push(SnapshotSessionItem {
                session_id: item.id,
                title: item.title,
                cwd,
                git_branch,
                execution_status,
                updated_at: updated,
            });
        }
    }

    for sid in active_map.keys() {
        if !seen_ids.contains(sid) {
            sessions.push(SnapshotSessionItem {
                session_id: sid.clone(),
                title: None,
                cwd: None,
                git_branch: None,
                execution_status: ExecutionStatus::Running,
                updated_at: synced_at,
            });
        }
    }

    let approvals: Vec<SnapshotApprovalItem> = perms
        .into_iter()
        .map(|p| {
            let summary = p.message.or_else(|| {
                if p.resources.is_empty() {
                    None
                } else {
                    Some(format!("{} ({})", p.action, p.resources.len()))
                }
            });
            SnapshotApprovalItem {
                session_id: p.session_id,
                request_id: p.id,
                action: p.action,
                summary,
                asked_at: synced_at,
            }
        })
        .collect();

    Ok(SnapshotFetchResult {
        synced_at,
        sessions,
        approvals,
    })
}

fn parse_opencode_sse(
    raw: &str,
    server_id: &str,
    conn_gen: u64,
    seq: u64,
) -> Option<NormalizedEvent> {
    let env: SseEnvelope = serde_json::from_str(raw).ok()?;
    let now = now_millis();
    let event_at = env.created.unwrap_or(now);

    match env.event_type.as_str() {
        "session.status" => {
            let session_id = env.data.get("sessionID")?.as_str()?.to_string();
            let status_type = env
                .data
                .get("status")
                .and_then(|s| s.get("type"))
                .and_then(|t| t.as_str())
                .unwrap_or("unknown");

            let exec_status = match status_type {
                "running" | "busy" => ExecutionStatus::Running,
                "idle" => ExecutionStatus::Idle,
                "retry" => ExecutionStatus::Running,
                _ => ExecutionStatus::Unknown,
            };

            Some(NormalizedEvent::SessionStateChanged {
                agent_type: AgentType::OpenCode,
                session_id,
                status: exec_status,
                source: SignalSource::ServerSse,
                confidence: Confidence::High,
                event_id: env.id,
                conn_gen: Some(conn_gen),
                source_seq: Some(seq),
                event_at,
                received_at: now,
                title: None,
                tool_name: None,
                cwd: None,
                git_branch: None,
                pid: None,
                started_at: None,
                server_id: Some(server_id.to_string()),
                window_ref: None,
                hook_connected: true,
            })
        }

        "permission.asked" => {
            let session_id = env.data.get("sessionID")?.as_str()?.to_string();
            let req_id = env.data.get("id")?.as_str()?.to_string();
            let action = env
                .data
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("permission")
                .to_string();
            let summary = env
                .data
                .get("message")
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(60).collect::<String>());

            Some(NormalizedEvent::ApprovalAsked {
                agent_type: AgentType::OpenCode,
                session_id,
                request_id: Some(req_id),
                action,
                summary,
                is_supplemental: false,
                source: SignalSource::ServerSse,
                event_id: env.id,
                conn_gen: Some(conn_gen),
                source_seq: Some(seq),
                event_at,
                received_at: now,
                cwd: None,
                git_branch: None,
                pid: None,
                started_at: None,
                server_id: Some(server_id.to_string()),
            })
        }

        "permission.replied" => {
            let session_id = env.data.get("sessionID")?.as_str()?.to_string();
            let req_id = env.data.get("requestID")?.as_str()?.to_string();
            let reply_str = env.data.get("reply").and_then(|v| v.as_str()).unwrap_or("");
            let cancelled = reply_str.contains("reject") || reply_str.contains("cancel");

            Some(NormalizedEvent::ApprovalResolved {
                agent_type: AgentType::OpenCode,
                session_id,
                request_id: Some(req_id),
                cancelled,
                uncertain: false,
                source: SignalSource::ServerSse,
                event_id: env.id,
                conn_gen: Some(conn_gen),
                source_seq: Some(seq),
                event_at,
                received_at: now,
                server_id: Some(server_id.to_string()),
            })
        }

        _ => None,
    }
}

#[cfg(test)]
mod restart_tests;

#[cfg(test)]
mod metadata_tests {
    use super::{
        fetch_authoritative_snapshot, is_server_connected, parse_opencode_sse,
        parse_session_metadata, request_session_metadata, service_requires_reconnect,
        session_info_url, sse_heartbeat_timed_out,
    };
    use crate::engine::model::{ExecutionStatus, NormalizedEvent};
    use std::collections::HashSet;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn parses_public_session_title_and_directory() {
        let metadata = parse_session_metadata(
            r#"{"data":{"id":"ses_new","title":"New session","location":{"directory":"/workspace/new-project"}}}"#,
        )
        .unwrap();

        assert_eq!(metadata.title.as_deref(), Some("New session"));
        assert_eq!(metadata.cwd.as_deref(), Some("/workspace/new-project"));
    }

    #[test]
    fn session_info_url_encodes_session_id_as_one_path_segment() {
        let url = session_info_url("http://127.0.0.1:4096", "ses/a%?").unwrap();
        assert_eq!(url, "http://127.0.0.1:4096/api/session/ses%2Fa%25%3F");
    }

    #[test]
    fn server_connected_is_recognized_as_sync_barrier() {
        assert!(is_server_connected(r#"{"type":"server.connected"}"#));
        assert!(!is_server_connected(
            r#"{"type":"session.status","data":{"sessionID":"ses_1","status":{"type":"busy"}}}"#
        ));
    }

    #[test]
    fn idle_and_retry_are_not_immediate_completion_or_error() {
        let parse_status = |status: &str| {
            let raw = format!(
                r#"{{"type":"session.status","data":{{"sessionID":"ses_1","status":{{"type":"{status}"}}}}}}"#
            );
            match parse_opencode_sse(&raw, "server-1", 1, 1).unwrap() {
                NormalizedEvent::SessionStateChanged { status, .. } => status,
                _ => panic!("expected session status event"),
            }
        };

        assert_eq!(parse_status("idle"), ExecutionStatus::Idle);
        assert_eq!(parse_status("retry"), ExecutionStatus::Running);
    }

    #[test]
    fn service_replacement_and_missing_heartbeat_request_reconnect() {
        let expected = super::ServiceDiscovery {
            id: "server-1".into(),
            version: Some("2.6.7".into()),
            url: "http://127.0.0.1:4096".into(),
            pid: None,
            password: None,
        };
        let replacement = super::ServiceDiscovery {
            id: "server-2".into(),
            ..expected.clone()
        };

        assert!(!service_requires_reconnect(&expected, Some(&expected)));
        assert!(service_requires_reconnect(&expected, Some(&replacement)));
        assert!(service_requires_reconnect(&expected, None));

        let now = tokio::time::Instant::now();
        assert!(!sse_heartbeat_timed_out(now - Duration::from_secs(34), now));
        assert!(sse_heartbeat_timed_out(now - Duration::from_secs(36), now));
    }

    async fn expect_handshake_timeout(response: &[u8]) {
        use crate::engine::model::AdapterHealth;
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let service = super::ServiceDiscovery {
            id: "stalled".into(),
            url: format!("http://{}", listener.local_addr().unwrap()),
            version: None,
            pid: None,
            password: None,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(super::run_adapter(
            tx,
            move || Some(service.clone()),
            Duration::from_millis(200),
        ));
        let (mut socket, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
            .await
            .unwrap()
            .unwrap();
        if !response.is_empty() {
            socket.write_all(response).await.unwrap();
        }
        assert!(matches!(
            rx.recv().await,
            Some(NormalizedEvent::AdapterHealthChanged {
                health: AdapterHealth::Connecting,
                ..
            })
        ));
        let next = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
        task.abort();
        assert!(
            matches!(
                next,
                Ok(Some(NormalizedEvent::AdapterHealthChanged {
                    health: AdapterHealth::Reconnecting,
                    ..
                }))
            ),
            "unexpected event: {next:?}"
        );
    }

    #[tokio::test]
    async fn stalled_headers_trigger_handshake_timeout() {
        expect_handshake_timeout(b"").await;
    }

    #[tokio::test]
    async fn heartbeat_without_connected_triggers_handshake_timeout() {
        expect_handshake_timeout(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"type\":\"server.heartbeat\"}\n\n",
        ).await;
    }

    #[tokio::test]
    async fn snapshot_requires_session_list_success() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request_line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut request_line)
                    .unwrap();
                let (status, body) = if request_line.starts_with("GET /api/session/active ") {
                    ("200 OK", r#"{"data":{}}"#)
                } else if request_line.starts_with("GET /api/permission/request ") {
                    ("200 OK", r#"{"data":[]}"#)
                } else {
                    ("500 Internal Server Error", "{}")
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        let result = fetch_authoritative_snapshot(
            &reqwest::Client::new(),
            &format!("http://{address}"),
            "Basic test",
        )
        .await;
        assert!(result.is_err());
        server.join().unwrap();
    }

    #[tokio::test]
    async fn asynchronously_emits_metadata_for_new_session() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request_line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut request_line)
                .unwrap();
            let body = r#"{"data":{"id":"ses_new","title":"New session","location":{"directory":"/workspace/new-project"}}}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
            request_line
        });

        let client = reqwest::Client::new();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        request_session_metadata(
            &client,
            &format!("http://{address}"),
            "Basic test",
            "server-1",
            7,
            "ses_new".into(),
            &tx,
            &mut HashSet::new(),
        );

        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            NormalizedEvent::SessionMetadataUpdated {
                session_id,
                title,
                cwd,
                conn_gen,
                server_id,
                ..
            } => {
                assert_eq!(session_id, "ses_new");
                assert_eq!(title.as_deref(), Some("New session"));
                assert_eq!(cwd.as_deref(), Some("/workspace/new-project"));
                assert_eq!(conn_gen, Some(7));
                assert_eq!(server_id.as_deref(), Some("server-1"));
            }
            _ => panic!("expected session metadata event"),
        }
        assert_eq!(
            server.join().unwrap(),
            "GET /api/session/ses_new HTTP/1.1\r\n"
        );
    }
}
