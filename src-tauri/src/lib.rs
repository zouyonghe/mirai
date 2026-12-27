pub mod adapters;
pub mod engine;
pub mod platform;
pub mod probes;

use crate::adapters::claude_hooks::{
    inspect_status, install_hooks, preview_install, uninstall_hooks, HookDiffPreview,
    HookInstallStatus,
};
use crate::engine::model::*;
use crate::engine::state::StateEngine;
use crate::platform::focus::{focus_window, FocusResult};
use crate::probes::hook_server::start_hook_server;
use crate::probes::opencode::run_opencode_adapter;
use crate::probes::process::{now_millis, ProcessProbe};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, State,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSettings {
    pub auto_watch: bool,
    pub mute_alerts: bool,
    pub privacy_hide_project_in_notifications: bool,
    pub show_active_card: bool,
    pub show_attention_card: bool,
    /// "auto" | "zh" | "en"
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "auto".to_string()
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            auto_watch: true,
            mute_alerts: false,
            privacy_hide_project_in_notifications: false,
            show_active_card: true,
            show_attention_card: true,
            language: default_language(),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".mirai").join("settings.json"))
}

fn load_settings() -> UserSettings {
    let Some(path) = settings_path() else {
        return UserSettings::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(settings: &UserSettings) {
    let Some(path) = settings_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, json);
    }
}

fn is_zh(settings: &UserSettings) -> bool {
    match settings.language.as_str() {
        "zh" => true,
        "en" => false,
        _ => system_is_zh(),
    }
}

fn system_is_zh() -> bool {
    static SYSTEM_IS_ZH: OnceLock<bool> = OnceLock::new();
    *SYSTEM_IS_ZH.get_or_init(|| {
        let locale = std::env::var("LANG")
            .or_else(|_| std::env::var("LC_ALL"))
            .ok()
            .or_else(macos_apple_locale);
        locale
            .map(|l| l.to_lowercase().starts_with("zh"))
            .unwrap_or(false)
    })
}

#[cfg(target_os = "macos")]
fn macos_apple_locale() -> Option<String> {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLocale"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
}

#[cfg(not(target_os = "macos"))]
fn macos_apple_locale() -> Option<String> {
    None
}

pub struct AppState {
    pub engine: Arc<Mutex<StateEngine>>,
    pub settings: Arc<Mutex<UserSettings>>,
}

#[tauri::command]
fn get_snapshot(state: State<'_, AppState>) -> EngineSnapshot {
    let eng = state.engine.lock().unwrap();
    eng.snapshot(now_millis())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> UserSettings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: UserSettings,
) -> UserSettings {
    {
        let mut guard = state.settings.lock().unwrap();
        *guard = settings.clone();
    }
    save_settings(&settings);
    if let Some(tray) = app.tray_by_id("mirai-tray") {
        let snap = state.engine.lock().unwrap().snapshot(now_millis());
        let _ = tray.set_title(Some(format_tray_title(&snap, is_zh(&settings))));

        if let (Ok(toggle_i), Ok(quit_i)) = (
            MenuItem::with_id(
                &app,
                "toggle",
                if is_zh(&settings) {
                    "打开/隐藏 Mirai 面板"
                } else {
                    "Toggle Mirai Dashboard"
                },
                true,
                None::<&str>,
            ),
            MenuItem::with_id(
                &app,
                "quit",
                if is_zh(&settings) {
                    "退出 Mirai"
                } else {
                    "Quit Mirai"
                },
                true,
                None::<&str>,
            ),
        ) {
            if let Ok(menu) = Menu::with_items(&app, &[&toggle_i, &quit_i]) {
                let _ = tray.set_menu(Some(menu));
            }
        }
    }
    settings
}

#[tauri::command]
fn focus_session(app: AppHandle, state: State<'_, AppState>, session_key: String) -> FocusResult {
    let (wref, project) = {
        let eng = state.engine.lock().unwrap();
        let snap = eng.snapshot(now_millis());
        match snap.sessions.into_iter().find(|s| s.key == session_key) {
            Some(s) => (s.window_ref, s.project_name),
            None => {
                return FocusResult {
                    ok: false,
                    level_used: FocusLevel::None,
                    message: "Session no longer active".to_string(),
                }
            }
        }
    };

    let res = focus_window(&wref, &project);
    if res.ok {
        if let Some(win) = app.get_webview_window("dashboard") {
            let _ = win.hide();
        }
    }
    res
}

#[tauri::command]
fn focus_next_waiting(app: AppHandle, state: State<'_, AppState>) -> FocusResult {
    let target = {
        let eng = state.engine.lock().unwrap();
        let snap = eng.snapshot(now_millis());
        snap.sessions
            .into_iter()
            .find(|s| {
                matches!(
                    s.display_status,
                    DisplayStatus::WaitingApproval | DisplayStatus::ApprovalUncertain
                )
            })
            .or_else(|| {
                let snap2 = eng.snapshot(now_millis());
                snap2
                    .sessions
                    .into_iter()
                    .find(|s| s.display_status == DisplayStatus::Running)
            })
    };

    let Some(sess) = target else {
        return FocusResult {
            ok: false,
            level_used: FocusLevel::None,
            message: "No waiting or running sessions".to_string(),
        };
    };

    let res = focus_window(&sess.window_ref, &sess.project_name);
    if res.ok {
        if let Some(win) = app.get_webview_window("dashboard") {
            let _ = win.hide();
        }
    }
    res
}

#[tauri::command]
fn set_manual_host(
    app: AppHandle,
    state: State<'_, AppState>,
    session_key: String,
    window_ref: WindowRef,
) -> EngineSnapshot {
    let mut eng = state.engine.lock().unwrap();
    eng.set_manual_window_binding(&session_key, window_ref, now_millis());
    let snap = eng.snapshot(now_millis());
    let _ = app.emit("mirai://snapshot", &snap);
    snap
}

#[tauri::command]
fn get_claude_hooks_status() -> Result<HookInstallStatus, String> {
    inspect_status()
}

#[tauri::command]
fn preview_claude_hooks() -> Result<HookDiffPreview, String> {
    preview_install()
}

/// P1-4: Strict non-empty expected_hash required!
#[tauri::command]
fn install_claude_hooks(expected_hash: String) -> Result<HookInstallStatus, String> {
    install_hooks(&expected_hash)
}

#[tauri::command]
fn uninstall_claude_hooks() -> Result<HookInstallStatus, String> {
    uninstall_hooks()
}

#[tauri::command]
fn hide_dashboard(app: AppHandle) {
    if let Some(win) = app.get_webview_window("dashboard") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn toggle_dashboard(app: &AppHandle, anchor: Option<(f64, f64)>) {
    let Some(win) = app.get_webview_window("dashboard") else {
        return;
    };

    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }

    let scale = win.scale_factor().unwrap_or(2.0);
    let win_w = 372.0 * scale;
    let margin = 12.0 * scale;

    if let Some((anchor_x, anchor_y)) = anchor {
        let mut pos_x = anchor_x - win_w / 2.0;
        if let Ok(Some(monitor)) = win.current_monitor() {
            let mon_pos = monitor.position();
            let mon_size = monitor.size();
            let min_x = mon_pos.x as f64 + margin;
            let max_x = (mon_pos.x + mon_size.width as i32) as f64 - win_w - margin;
            pos_x = pos_x.clamp(min_x, max_x.max(min_x));
        }
        let pos_y = anchor_y + 6.0 * scale;
        let _ = win.set_position(PhysicalPosition::new(pos_x as i32, pos_y as i32));
    } else if let Ok(Some(monitor)) = win.current_monitor() {
        let mon_pos = monitor.position();
        let size = monitor.size();
        let x = (mon_pos.x + size.width as i32) - (win_w as i32) - (16.0 * scale) as i32;
        let y = mon_pos.y + (36.0 * scale) as i32;
        let _ = win.set_position(PhysicalPosition::new(x.max(mon_pos.x + 12), y));
    }

    let _ = win.show();
    let _ = win.set_focus();
}

fn adapter_content_changed(previous: &[AdapterStatus], current: &[AdapterStatus]) -> bool {
    previous.len() != current.len()
        || current.iter().any(|now| {
            previous
                .iter()
                .find(|old| old.agent_type == now.agent_type)
                .is_none_or(|old| {
                    old.health != now.health
                        || old.version != now.version
                        || old.server_id != now.server_id
                        || old.detail != now.detail
                })
        })
}

fn snapshot_content_changed(previous: Option<&EngineSnapshot>, current: &EngineSnapshot) -> bool {
    let Some(previous) = previous else {
        return true;
    };

    previous.overall_health != current.overall_health
        || adapter_content_changed(&previous.adapters, &current.adapters)
        || previous.sessions != current.sessions
        || previous.total_sessions != current.total_sessions
        || previous.running_count != current.running_count
        || previous.pending_approval_requests != current.pending_approval_requests
        || previous.uncertain_approval_requests != current.uncertain_approval_requests
        || previous.completed_count != current.completed_count
        || previous.error_count != current.error_count
        || previous.idle_count != current.idle_count
        || previous.activity_history != current.activity_history
        || previous.tui_host_candidates != current.tui_host_candidates
}

fn format_tray_title(snap: &EngineSnapshot, zh: bool) -> String {
    match snap.overall_health {
        OverallHealth::Offline => if zh { " 离线" } else { " Offline" }.to_string(),
        OverallHealth::Syncing => if zh { " 同步…" } else { " Sync…" }.to_string(),
        OverallHealth::Live | OverallHealth::Partial => {
            let mut parts = Vec::new();
            if snap.running_count > 0 {
                parts.push(format!("●{}", snap.running_count));
            }
            if snap.pending_approval_requests > 0 {
                parts.push(format!("⚠{}", snap.pending_approval_requests));
            }
            if snap.error_count > 0 {
                parts.push(format!("✕{}", snap.error_count));
            }
            if parts.is_empty() {
                String::new()
            } else {
                format!(" {}", parts.join(" "))
            }
        }
    }
}

fn publish_snapshot_if_changed(
    app: &AppHandle,
    tray: &tauri::tray::TrayIcon,
    settings: &UserSettings,
    last_snapshot: &mut Option<EngineSnapshot>,
    last_tray_title: &mut Option<String>,
    snapshot: EngineSnapshot,
) {
    let changed = snapshot_content_changed(last_snapshot.as_ref(), &snapshot);
    if !changed {
        return;
    }

    let tray_title = format_tray_title(&snapshot, is_zh(settings));
    if last_tray_title.as_deref() != Some(tray_title.as_str()) {
        let _ = tray.set_title(Some(tray_title.clone()));
        *last_tray_title = Some(tray_title);
    }
    *last_snapshot = Some(snapshot.clone());
    let _ = app.emit("mirai://snapshot", &snapshot);
}

fn send_os_notification(app: &AppHandle, trigger: &NotificationTrigger, settings: &UserSettings) {
    if settings.mute_alerts {
        return;
    }
    let zh = is_zh(settings);
    let title = match trigger.kind {
        NotificationKind::ApprovalPending => {
            if zh {
                format!("⚠ {} 等待审批", trigger.agent_label)
            } else {
                format!("⚠ {} needs approval", trigger.agent_label)
            }
        }
        NotificationKind::Completed => {
            if zh {
                format!("✓ {} 已完成", trigger.agent_label)
            } else {
                format!("✓ {} completed", trigger.agent_label)
            }
        }
        NotificationKind::Error => {
            if zh {
                format!("✕ {} 执行异常", trigger.agent_label)
            } else {
                format!("✕ {} error", trigger.agent_label)
            }
        }
    };
    let body = if settings.privacy_hide_project_in_notifications {
        match trigger.kind {
            NotificationKind::ApprovalPending => {
                if zh {
                    "有 AI Agent 正在等待你的审批".to_string()
                } else {
                    "An AI agent is waiting for your approval".to_string()
                }
            }
            NotificationKind::Completed => {
                if zh {
                    "任务已完成".to_string()
                } else {
                    "Task finished".to_string()
                }
            }
            NotificationKind::Error => {
                if zh {
                    "Agent 报告了一项异常".to_string()
                } else {
                    "Agent reported an error".to_string()
                }
            }
        }
    } else {
        format!("{} · {}", trigger.project_name, trigger.detail)
    };

    let _ = app.notification().builder().title(title).body(body).show();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("mirai=info")
        .init();

    let engine = Arc::new(Mutex::new(StateEngine::new()));
    let settings = Arc::new(Mutex::new(load_settings()));

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            engine: engine.clone(),
            settings: settings.clone(),
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            get_settings,
            update_settings,
            focus_session,
            focus_next_waiting,
            set_manual_host,
            get_claude_hooks_status,
            preview_claude_hooks,
            install_claude_hooks,
            uninstall_claude_hooks,
            hide_dashboard,
            quit_app,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // Page in the helper before the first approval hook can need it.
            // This is deliberately fire-and-forget; Agent startup is never blocked.
            if let Ok(ping_bin) = crate::adapters::claude_hooks::resolve_mirai_ping_bin() {
                let _ = std::thread::Builder::new().spawn(move || {
                    let _ = Command::new(ping_bin)
                        .arg("--warmup")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                });
            }

            let zh_boot = is_zh(&settings.lock().unwrap());
            let toggle_label = if zh_boot {
                "打开/隐藏 Mirai 面板"
            } else {
                "Toggle Mirai Dashboard"
            };
            let quit_label = if zh_boot {
                "退出 Mirai"
            } else {
                "Quit Mirai"
            };

            let toggle_i = MenuItem::with_id(app, "toggle", toggle_label, true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle_i, &quit_i])?;

            let tray_icon_bytes = include_bytes!("../icons/tray-icon.png");
            let tray_image = Image::from_bytes(tray_icon_bytes)?;

            let tray = TrayIconBuilder::with_id("mirai-tray")
                .icon_templated(tray_image)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => toggle_dashboard(app, None),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        rect,
                        ..
                    } = event
                    {
                        let scale = tray
                            .app_handle()
                            .get_webview_window("dashboard")
                            .and_then(|w| w.scale_factor().ok())
                            .unwrap_or(2.0);
                        let pos = rect.position.to_physical::<f64>(scale);
                        let sz = rect.size.to_physical::<f64>(scale);
                        toggle_dashboard(
                            tray.app_handle(),
                            Some((pos.x + sz.width / 2.0, pos.y + sz.height)),
                        );
                    }
                })
                .build(app)?;

            #[cfg(target_os = "macos")]
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SUPER), Code::KeyM);
            #[cfg(not(target_os = "macos"))]
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyM);

            let handle_for_shortcut = app.handle().clone();
            let _ = app
                .global_shortcut()
                .on_shortcut(shortcut, move |_app, _sc, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_dashboard(&handle_for_shortcut, None);
                    }
                });

            if let Some(dash) = app.get_webview_window("dashboard") {
                let dash_clone = dash.clone();
                dash.on_window_event(move |event| {
                    if let tauri::WindowEvent::Focused(false) = event {
                        let _ = dash_clone.hide();
                    }
                });
            }

            let (tx, mut rx) = mpsc::unbounded_channel::<NormalizedEvent>();
            let process_probe = Arc::new(Mutex::new(ProcessProbe::new()));

            let tx_hook = tx.clone();
            let hook_process_probe = process_probe.clone();
            tauri::async_runtime::spawn(async move {
                let result = start_hook_server(tx_hook.clone(), hook_process_probe).await;
                let (health, detail) = match result {
                    Ok(port) => (
                        AdapterHealth::Live,
                        format!("Listening for local hooks on port {port}"),
                    ),
                    Err(error) => (
                        AdapterHealth::Offline,
                        format!("Hook listener failed: {error}"),
                    ),
                };
                let _ = tx_hook.send(NormalizedEvent::AdapterHealthChanged {
                    agent_type: AgentType::ClaudeCode,
                    health,
                    version: None,
                    server_id: None,
                    detail: Some(detail),
                    updated_at: now_millis(),
                });
            });

            let tx_oc = tx.clone();
            tauri::async_runtime::spawn(async move {
                run_opencode_adapter(tx_oc).await;
            });

            let tx_proc = tx.clone();
            let settings_proc = settings.clone();
            let scan_probe = process_probe;
            tauri::async_runtime::spawn(async move {
                let mut had_terminals = false;
                loop {
                    let enabled = settings_proc.lock().map(|s| s.auto_watch).unwrap_or(true);
                    let (events, targets) = if enabled {
                        scan_probe
                            .lock()
                            .map(|mut probe| (probe.scan(), probe.herdr_targets()))
                            .unwrap_or_default()
                    } else {
                        Default::default()
                    };
                    for ev in events {
                        let _ = tx_proc.send(ev);
                    }
                    // Never await socket I/O while holding the process lock or inside a hook.
                    if had_terminals || !targets.is_empty() {
                        let terminals = tokio::time::timeout(
                            Duration::from_millis(500),
                            probes::herdr::snapshot(targets),
                        )
                        .await
                        .unwrap_or_default();
                        had_terminals = !terminals.is_empty();
                        let _ = tx_proc.send(NormalizedEvent::HerdrSnapshot(terminals));
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });

            let app_handle = app.handle().clone();
            let eng_arc = engine.clone();
            let set_arc = settings.clone();
            let tray_handle = tray.clone();

            tauri::async_runtime::spawn(async move {
                let mut tick_interval = tokio::time::interval(Duration::from_secs(2));
                let mut last_snapshot: Option<EngineSnapshot> = None;
                let mut last_tray_title: Option<String> = None;
                loop {
                    tokio::select! {
                        Some(ev) = rx.recv() => {
                            let (notifs, snap) = {
                                let mut eng = eng_arc.lock().unwrap();
                                let n = eng.apply(ev);
                                let now = now_millis();
                                eng.tick(now);
                                (n, eng.snapshot(now))
                            };

                            let cur_settings = set_arc.lock().unwrap().clone();
                            for n in &notifs {
                                send_os_notification(&app_handle, n, &cur_settings);
                            }

                            publish_snapshot_if_changed(
                                &app_handle,
                                &tray_handle,
                                &cur_settings,
                                &mut last_snapshot,
                                &mut last_tray_title,
                                snap,
                            );
                        }
                        _ = tick_interval.tick() => {
                            let snap = {
                                let mut eng = eng_arc.lock().unwrap();
                                let now = now_millis();
                                eng.tick(now);
                                eng.snapshot(now)
                            };
                            let cur_settings = set_arc.lock().unwrap().clone();
                            publish_snapshot_if_changed(
                                &app_handle,
                                &tray_handle,
                                &cur_settings,
                                &mut last_snapshot,
                                &mut last_tray_title,
                                snap,
                            );
                        }
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Mirai");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_publication_ignores_generation_timestamp() {
        let engine = StateEngine::new();
        let first = engine.snapshot(1);
        let later = engine.snapshot(2);

        assert!(!snapshot_content_changed(Some(&first), &later));
    }

    #[test]
    fn snapshot_publication_detects_adapter_state_changes() {
        let mut engine = StateEngine::new();
        let first = engine.snapshot(1);
        engine.apply(NormalizedEvent::AdapterHealthChanged {
            agent_type: AgentType::OpenCode,
            health: AdapterHealth::Live,
            version: Some("2.6.7".to_string()),
            server_id: Some("server-1".to_string()),
            detail: Some("Connected".to_string()),
            updated_at: 2,
        });
        let later = engine.snapshot(2);

        assert!(snapshot_content_changed(Some(&first), &later));
    }
}
