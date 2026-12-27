use crate::engine::model::{FocusLevel, WindowRef};
use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusResult {
    pub ok: bool,
    pub level_used: FocusLevel,
    pub message: String,
}

/// Honest Focus execution (L1/L2): NEVER guesses wrong window when ambiguous!
pub fn focus_window(window_ref: &WindowRef, project_name: &str) -> FocusResult {
    if window_ref.level == FocusLevel::None {
        return FocusResult {
            ok: false,
            level_used: FocusLevel::None,
            message: "No verified host window bound to this session".to_string(),
        };
    }

    #[cfg(target_os = "macos")]
    {
        focus_macos(window_ref, project_name)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = project_name;
        FocusResult {
            ok: false,
            level_used: FocusLevel::None,
            message: "Window focus is implemented for macOS in v0.1".to_string(),
        }
    }
}

#[cfg(target_os = "macos")]
fn focus_macos(window_ref: &WindowRef, project_name: &str) -> FocusResult {
    let app_name = match window_ref.app_name.as_deref() {
        Some(a) if !a.is_empty() => a,
        _ => {
            return FocusResult {
                ok: false,
                level_used: FocusLevel::None,
                message: "Missing host application identifier".to_string(),
            }
        }
    };

    // L2: Verified window-title matching for Terminal / iTerm2 when not ambiguous
    if window_ref.level == FocusLevel::L2
        && !window_ref.ambiguous
        && !project_name.is_empty()
        && (app_name == "Terminal" || app_name == "iTerm2")
    {
        if let Some(res) = try_macos_l2_window(app_name, project_name) {
            return res;
        }
    }

    // L1: Activate host application cleanly
    let status = if let Some(bundle) = window_ref.bundle_or_exe.as_deref() {
        Command::new("open").args(["-b", bundle]).status()
    } else {
        Command::new("open").args(["-a", app_name]).status()
    };

    match status {
        Ok(s) if s.success() => {
            let note = if window_ref.ambiguous {
                format!(
                    "Focused {} (L1 · multiple sessions share this host)",
                    app_name
                )
            } else {
                format!("Focused {} (L1)", app_name)
            };
            FocusResult {
                ok: true,
                level_used: FocusLevel::L1,
                message: note,
            }
        }
        _ => FocusResult {
            ok: false,
            level_used: FocusLevel::None,
            message: format!("Failed to activate {}", app_name),
        },
    }
}

#[cfg(target_os = "macos")]
fn try_macos_l2_window(app_name: &str, project_name: &str) -> Option<FocusResult> {
    let safe_project = project_name.replace('"', "").replace('\\', "");
    let script = if app_name == "Terminal" {
        format!(
            r#"tell application "Terminal"
                set matched to {{}}
                repeat with w in windows
                    if (name of w) contains "{}" then
                        set end of matched to w
                    end if
                end repeat
                if (count of matched) is 1 then
                    set frontmost of item 1 of matched to true
                    activate
                    return "OK"
                else if (count of matched) > 1 then
                    return "AMBIGUOUS"
                else
                    return "NONE"
                end if
            end tell"#,
            safe_project
        )
    } else {
        format!(
            r#"tell application "iTerm2"
                set matched to {{}}
                repeat with w in windows
                    if (name of w) contains "{}" then
                        set end of matched to w
                    end if
                end repeat
                if (count of matched) is 1 then
                    select item 1 of matched
                    activate
                    return "OK"
                else if (count of matched) > 1 then
                    return "AMBIGUOUS"
                else
                    return "NONE"
                end if
            end tell"#,
            safe_project
        )
    };

    let output = Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match stdout.as_str() {
        "OK" => Some(FocusResult {
            ok: true,
            level_used: FocusLevel::L2,
            message: format!("Focused {} window for {} (L2)", app_name, project_name),
        }),
        "AMBIGUOUS" => Some(FocusResult {
            ok: true,
            level_used: FocusLevel::L1,
            message: format!(
                "Multiple {} windows match {} — activated app without guessing",
                app_name, project_name
            ),
        }),
        _ => None,
    }
}
