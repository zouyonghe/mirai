use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const EVENTS: &[&str] = &[
    "PermissionRequest",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "UserPromptSubmit",
    "Stop",
    "SessionEnd",
    "Notification",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookInstallStatus {
    pub config_path: String,
    pub exists: bool,
    pub installed: bool,
    pub installed_events: Vec<String>,
    pub stale_events: Vec<String>,
    pub existing_other_hooks: usize,
    pub mirai_ping_path: Option<String>,
    pub mirai_ping_ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookDiffPreview {
    pub config_path: String,
    pub file_hash: String,
    pub already_installed: bool,
    pub mirai_ping_ready: bool,
    pub mirai_ping_error: Option<String>,
    pub events_to_add: Vec<String>,
    pub events_to_update: Vec<String>,
    pub preview_snippet: String,
}

pub fn claude_settings_path() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or("Cannot locate home directory")?;
    Ok(home.join(".claude").join("settings.json"))
}

/// P1-2: Strictly verify an actual executable mirai-ping binary exists (never write a broken bare command!)
pub fn resolve_mirai_ping_bin() -> Result<String, String> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // 1. Bundled sibling inside .app/Contents/MacOS/mirai-ping or target/debug/mirai-ping
            let sibling = dir.join(ping_filename());
            if is_executable_file(&sibling) {
                return checked_helper_path(&sibling).map(str::to_owned);
            }
            // 2. Cargo dev build sibling when running tests/examples from deps/
            if let Some(parent) = dir.parent() {
                let up_sibling = parent.join(ping_filename());
                if is_executable_file(&up_sibling) {
                    return checked_helper_path(&up_sibling).map(str::to_owned);
                }
            }
        }
    }
    Err("Bundled mirai-ping executable not found next to Mirai app binary".to_string())
}

fn ping_filename() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "mirai-ping.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "mirai-ping"
    }
}

// Hook commands quote the helper with double quotes; shell expansions are still active.
fn checked_helper_path(path: &Path) -> Result<&str, String> {
    let bin = path.to_str().ok_or("Helper path must be UTF-8")?;
    if !path.is_absolute()
        || bin.rsplit(std::path::is_separator).next() != Some(ping_filename())
        || bin.contains(['"', '$', '`', '\r', '\n'])
        || (cfg!(unix) && bin.contains('\\'))
    {
        return Err("Cannot safely quote mirai-ping path; move Mirai to Applications".into());
    }
    Ok(bin)
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn inspect_status() -> Result<HookInstallStatus, String> {
    let path = claude_settings_path()?;
    let ping_res = resolve_mirai_ping_bin();
    let (mirai_ping_path, mirai_ping_ready) = match ping_res {
        Ok(p) => (Some(p), true),
        Err(_) => (None, false),
    };

    if !path.exists() {
        return Ok(HookInstallStatus {
            config_path: path.to_string_lossy().to_string(),
            exists: false,
            installed: false,
            installed_events: vec![],
            stale_events: vec![],
            existing_other_hooks: 0,
            mirai_ping_path,
            mirai_ping_ready,
        });
    }

    let raw = fs::read_to_string(&path).map_err(|e| format!("Read failed: {}", e))?;
    let val: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON: {}", e))?;

    let mut installed_events = Vec::new();
    let mut stale_events = Vec::new();
    let mut other_count = 0usize;

    if let Some(hooks_obj) = val.get("hooks").and_then(|v| v.as_object()) {
        for (ev, list) in hooks_obj {
            if let Some(arr) = list.as_array() {
                let mut has_mirai_in_event = false;
                for group in arr {
                    if let Some(sub_hooks) = group.get("hooks").and_then(|v| v.as_array()) {
                        for sub in sub_hooks {
                            match EVENTS
                                .contains(&ev.as_str())
                                .then(|| exact_mirai_event(sub, ev))
                                .flatten()
                            {
                                Some(bin) if mirai_ping_path.as_deref() == Some(bin) => {
                                    has_mirai_in_event = true;
                                }
                                Some(_) => {
                                    if !stale_events.contains(ev) {
                                        stale_events.push(ev.clone());
                                    }
                                }
                                None => other_count += 1,
                            }
                        }
                    } else {
                        other_count += 1;
                    }
                }
                if has_mirai_in_event {
                    installed_events.push(ev.clone());
                }
            }
        }
    }

    Ok(HookInstallStatus {
        config_path: path.to_string_lossy().to_string(),
        exists: true,
        installed: !installed_events.is_empty() || !stale_events.is_empty(),
        installed_events,
        stale_events,
        existing_other_hooks: other_count,
        mirai_ping_path,
        mirai_ping_ready,
    })
}

pub fn preview_install() -> Result<HookDiffPreview, String> {
    let path = claude_settings_path()?;
    let raw = if path.exists() {
        fs::read_to_string(&path).map_err(|e| e.to_string())?
    } else {
        "{}".to_string()
    };
    let hash = simple_hash(&raw);
    let val: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON: {}", e))?;

    let (mirai_ping_ready, mirai_ping_error, display_bin) = match resolve_mirai_ping_bin() {
        Ok(p) => (true, None, p),
        Err(e) => (false, Some(e), "<missing mirai-ping>".to_string()),
    };
    let (events_to_add, events_to_update) = migration_for_value(&val, &display_bin);

    let preview_snippet = format!(
        "// Appends non-blocking mirai-ping entries (preserving all existing hooks):\n{}",
        events_to_add
            .iter()
            .map(|e| format!(
                "  + hooks.{}: \"{}\" --agent claude_code --event {}",
                e, display_bin, e
            ))
            .chain(events_to_update.iter().map(|e| format!(
                "  ~ hooks.{}: update helper path to \"{}\" --agent claude_code --event {}",
                e, display_bin, e
            )))
            .collect::<Vec<_>>()
            .join("\n")
    );

    Ok(HookDiffPreview {
        config_path: path.to_string_lossy().to_string(),
        file_hash: hash,
        already_installed: events_to_add.is_empty() && events_to_update.is_empty(),
        mirai_ping_ready,
        mirai_ping_error,
        events_to_add,
        events_to_update,
        preview_snippet,
    })
}

#[cfg(test)]
fn migration_for(path: &Path, ping_bin: &str) -> (Vec<String>, Vec<String>) {
    let raw = fs::read_to_string(path).unwrap_or_else(|_| "{}".into());
    let value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    migration_for_value(&value, ping_bin)
}

fn migration_for_value(value: &Value, ping_bin: &str) -> (Vec<String>, Vec<String>) {
    let mut add = Vec::new();
    let mut update = Vec::new();
    for &event in EVENTS {
        let hooks = value
            .get("hooks")
            .and_then(|h| h.get(event))
            .and_then(Value::as_array);
        let current = hooks
            .map(|groups| {
                groups.iter().any(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|subs| {
                            subs.iter().any(|sub| sub == &mirai_hook(ping_bin, event))
                        })
                })
            })
            .unwrap_or(false);
        let stale = hooks
            .map(|groups| {
                groups.iter().any(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|subs| {
                            subs.iter().any(|sub| {
                                exact_mirai_event(sub, event).is_some_and(|path| path != ping_bin)
                            })
                        })
                })
            })
            .unwrap_or(false);
        if stale {
            update.push(event.to_string());
        } else if !current {
            add.push(event.to_string());
        }
    }
    (add, update)
}

fn exact_mirai_event<'a>(sub: &'a Value, event: &str) -> Option<&'a str> {
    if sub.as_object().is_none_or(|obj| obj.len() != 2)
        || sub.get("type").and_then(Value::as_str) != Some("command")
    {
        return None;
    }
    let command = sub.get("command").and_then(Value::as_str)?;
    let prefix = command.strip_prefix('"')?;
    let (path, suffix) = prefix.split_once('"')?;
    if suffix != format!(" --agent claude_code --event {event}")
        || !Path::new(path).is_absolute()
        || path.rsplit(std::path::is_separator).next() != Some(ping_filename())
    {
        return None;
    }
    Some(path)
}

/// P1-2 & P1-4: Require non-empty expected_hash AND verified executable mirai-ping path!
pub fn install_hooks(expected_hash: &str) -> Result<HookInstallStatus, String> {
    if expected_hash.trim().is_empty() {
        return Err("Missing preview hash: preview config before installing".into());
    }
    let ping_bin = resolve_mirai_ping_bin()?;
    let path = claude_settings_path()?;
    install_hooks_at(&path, &ping_bin, expected_hash)?;
    inspect_status()
}

pub fn uninstall_hooks() -> Result<HookInstallStatus, String> {
    let path = claude_settings_path()?;
    uninstall_hooks_at(&path)?;
    inspect_status()
}

pub fn install_hooks_at(path: &Path, ping_bin: &str, expected_hash: &str) -> Result<(), String> {
    if expected_hash.trim().is_empty() {
        return Err("Missing preview hash: preview required before writing".into());
    }
    checked_helper_path(Path::new(ping_bin))?;
    if !is_executable_file(Path::new(ping_bin)) {
        return Err(format!(
            "mirai-ping executable not found or not executable: {}",
            ping_bin
        ));
    }

    let existed = path.try_exists().map_err(|e| e.to_string())?;
    let raw = if existed {
        fs::read_to_string(path).map_err(|e| e.to_string())?
    } else {
        "{}".to_string()
    };

    if simple_hash(&raw) != expected_hash {
        return Err("Config file changed externally since preview; please re-preview".into());
    }

    let mut root: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON: {}", e))?;
    let mut changed = false;
    let obj = root
        .as_object_mut()
        .ok_or("settings.json root must be a JSON object")?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("settings.json hooks must be an object")?;
    for &ev in EVENTS {
        let arr = hooks
            .entry(ev.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{} must be an array", ev))?;

        changed |= remove_mirai_entries(arr, ev, Some(ping_bin));
        if !arr.iter().any(|group| {
            group
                .get("hooks")
                .and_then(Value::as_array)
                .is_some_and(|subs| subs.iter().any(|sub| sub == &mirai_hook(ping_bin, ev)))
        }) {
            changed = true;
            arr.push(json!({
                "matcher": "",
                "hooks": [mirai_hook(ping_bin, ev)]
            }));
        }
    }

    if !changed {
        return Ok(());
    }
    if !existed {
        fs::create_dir_all(path.parent().ok_or("Missing config directory")?)
            .map_err(|e| e.to_string())?;
    }
    atomic_write_json(path, &root, existed.then_some(raw.as_str()))
}

fn mirai_hook(bin: &str, event: &str) -> Value {
    json!({"type":"command", "command":format!("\"{}\" --agent claude_code --event {}", bin, event)})
}

// Migration keeps the current helper; uninstall removes all exact Mirai entries.
fn remove_mirai_entries(groups: &mut Vec<Value>, event: &str, keep_bin: Option<&str>) -> bool {
    let mut changed = false;
    groups.retain_mut(|group| {
        let Some(subs) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = subs.len();
        subs.retain(|sub| exact_mirai_event(sub, event).is_none_or(|bin| Some(bin) == keep_bin));
        if subs.len() == before {
            return true;
        }
        changed = true;
        // Only discard a default group emptied by this operation, never user metadata.
        *group != json!({"matcher":"", "hooks":[]})
    });
    changed
}

pub fn uninstall_hooks_at(path: &Path) -> Result<(), String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut root: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON: {}", e))?;
    let mut changed = false;
    if let Some(hooks) = root.get_mut("hooks").and_then(|v| v.as_object_mut()) {
        for &event in EVENTS {
            if let Some(groups) = hooks.get_mut(event).and_then(Value::as_array_mut) {
                let removed = remove_mirai_entries(groups, event, None);
                changed |= removed;
                if removed && groups.is_empty() {
                    hooks.remove(event);
                }
            }
        }
    }
    if !changed {
        return Ok(());
    }
    atomic_write_json(path, &root, Some(&raw))
}

fn backup_file(path: &Path, raw: &str) -> Result<(), String> {
    use std::io::{ErrorKind, Write};
    let parent = path.parent().ok_or("Missing config directory")?;
    let home = if parent.ends_with(".claude") {
        parent.parent().ok_or("Missing Claude settings home")?
    } else {
        parent
    };
    let backup_dir = home.join(".mirai").join("backups");
    fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for index in 0..100 {
        let dst = backup_dir.join(format!("claude-settings-{ts}-{index}.json.bak"));
        match options.open(&dst) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(raw.as_bytes()).and_then(|_| file.sync_all()) {
                    let _ = fs::remove_file(dst);
                    return Err(e.to_string());
                }
                return Ok(());
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Cannot reserve a unique backup file".into())
}

fn atomic_write_json(path: &Path, val: &Value, original: Option<&str>) -> Result<(), String> {
    use std::io::Write;
    let serialized = serde_json::to_string_pretty(val).map_err(|e| e.to_string())? + "\n";
    let tmp = path.with_extension("json.mirai.tmp");
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        file.write_all(serialized.as_bytes())
            .map_err(|e| e.to_string())?;
        if let Some(raw) = original {
            let meta = fs::metadata(path).map_err(|e| e.to_string())?;
            file.set_permissions(meta.permissions())
                .map_err(|e| e.to_string())?;
            backup_file(path, raw)?;
            if fs::read_to_string(path).map_err(|e| e.to_string())? != raw {
                return Err("Config changed during update; please re-preview".into());
            }
            fs::rename(&tmp, path).map_err(|e| e.to_string())
        } else {
            // Publish the new config only if another writer hasn't created it first.
            fs::hard_link(&tmp, path).map_err(|e| e.to_string())
        }
    })();
    if result.is_err() || original.is_none() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn simple_hash(s: &str) -> String {
    let mut h: u64 = 14695981039346656037;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    format!("{:016x}", h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dummy_executable(dir: &Path) -> PathBuf {
        let bin = dir.join("mirai-ping");
        fs::write(&bin, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        }
        bin
    }

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mirai-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join(".claude")).unwrap();
        dir
    }

    #[test]
    fn uninstall_removes_stale_exact_hook_and_preserves_custom_hooks() {
        let dir = fixture("custom");
        let path = dir.join(".claude/settings.json");
        let cmd = "\"/Applications/Mirai.app/Contents/MacOS/mirai-ping\" --agent claude_code --event Stop";
        let raw = json!({"hooks":{"Other":[],"Stop":[{"hooks":[
            {"type":"command","command":format!("{cmd} --custom")},
            {"type":"command","command":cmd,"timeout":10},
            {"type":"command","command":"\"/other/mirai-ping\" --agent claude_code --event Stop"}
        ]}]}})
        .to_string();
        fs::write(&path, &raw).unwrap();
        uninstall_hooks_at(&path).unwrap();
        let installed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(installed["hooks"]["Other"], json!([]));
        assert_eq!(
            installed["hooks"]["Stop"][0]["hooks"],
            json!([
                {"type":"command","command":"\"/Applications/Mirai.app/Contents/MacOS/mirai-ping\" --agent claude_code --event Stop --custom"},
                {"type":"command","command":"\"/Applications/Mirai.app/Contents/MacOS/mirai-ping\" --agent claude_code --event Stop","timeout":10}
            ])
        );
        assert_ne!(fs::read_to_string(&path).unwrap(), raw);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_and_install_migrate_exact_old_helper_paths() {
        let dir = fixture("migration");
        let path = dir.join(".claude/settings.json");
        let old_bin = dir.join("old/mirai-ping");
        let new_bin = make_dummy_executable(&dir);
        let event = "Stop";
        let old = mirai_hook(old_bin.to_str().unwrap(), event);
        let custom = json!({"type":"command","command":"echo user","timeout":10});
        fs::write(
            &path,
            serde_json::to_string(
                &json!({"hooks":{"Stop":[{"matcher":"","hooks":[old, custom]}]}}),
            )
            .unwrap(),
        )
        .unwrap();
        let (add, update) = migration_for(&path, new_bin.to_str().unwrap());
        assert!(!add.contains(&event.to_string()));
        assert_eq!(update, vec![event.to_string()]);
        let hash = simple_hash(&fs::read_to_string(&path).unwrap());
        install_hooks_at(&path, new_bin.to_str().unwrap(), &hash).unwrap();
        let installed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(installed["hooks"]["Stop"]
            .as_array()
            .unwrap()
            .iter()
            .any(|group| {
                group["hooks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|hook| hook == &mirai_hook(new_bin.to_str().unwrap(), event))
            }));
        assert!(installed["hooks"]["Stop"]
            .as_array()
            .unwrap()
            .iter()
            .any(|group| {
                group["hooks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|hook| hook == &custom)
            }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uninstall_removes_exact_hooks_from_old_helper_paths_only() {
        let dir = fixture("stale-uninstall");
        let path = dir.join(".claude/settings.json");
        let old_hook = mirai_hook("/old/location/mirai-ping", "Stop");
        let custom_hook = json!({"type":"command", "command":"/old/location/mirai-ping --agent claude_code --event Stop --custom"});
        let extended_hook = json!({"type":"command", "command":"\"/old/location/mirai-ping\" --agent claude_code --event Stop", "timeout":10});
        fs::write(&path, json!({"hooks":{"Stop":[{"matcher":"", "hooks":[old_hook, custom_hook.clone(), extended_hook.clone()]}]}}).to_string()).unwrap();

        uninstall_hooks_at(&path).unwrap();

        let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let hooks = after["hooks"]["Stop"][0]["hooks"].as_array().unwrap();
        assert_eq!(hooks, &[custom_hook, extended_hook]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_and_uninstall_preserve_empty_and_custom_groups() {
        let dir = fixture("group-preservation");
        let path = dir.join(".claude/settings.json");
        let bin = make_dummy_executable(&dir);
        let bin = bin.to_str().unwrap();
        let old = mirai_hook("/old/mirai-ping", "Stop");
        let empty = json!({"matcher":"", "hooks":[]});
        let custom = json!({"matcher":"", "hooks":[old], "timeout":10});
        let user = json!({"type":"command", "command":"echo keep"});
        let raw = json!({"hooks":{"Stop":[
            empty, custom, {"matcher":"", "hooks":[old]},
            {"matcher":"Bash", "hooks":[old, user]},
            {"matcher":"", "hooks":[mirai_hook(bin, "Stop")]}
        ]}})
        .to_string();
        fs::write(&path, &raw).unwrap();

        install_hooks_at(&path, bin, &simple_hash(&raw)).unwrap();
        let installed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let preserved = json!([
            empty, {"matcher":"", "hooks":[], "timeout":10},
            {"matcher":"Bash", "hooks":[user]}
        ]);
        let mut expected = preserved.clone();
        expected
            .as_array_mut()
            .unwrap()
            .push(json!({"matcher":"", "hooks":[mirai_hook(bin, "Stop")]}));
        assert_eq!(installed["hooks"]["Stop"], expected);

        uninstall_hooks_at(&path).unwrap();
        let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(after["hooks"]["Stop"], preserved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn user_helper_commands_do_not_trigger_migration_or_uninstall() {
        let dir = fixture("user-commands");
        let path = dir.join(".claude/settings.json");
        let bin = "/Applications/Mirai.app/Contents/MacOS/mirai-ping";
        let settings = json!({"hooks":{"Stop":[{"matcher":"", "hooks":[
            mirai_hook("mirai-ping", "Stop"),
            mirai_hook("./tools/mirai-ping", "Stop"),
            mirai_hook("/other/mirai-ping/", "Stop"),
            mirai_hook("/other/mirai-ping", "PreToolUse")
        ]}], "PreToolUse":[]}});
        let raw = settings.to_string();
        fs::write(&path, &raw).unwrap();
        let (add, update) = migration_for_value(&settings, bin);
        assert!(update.is_empty());
        assert!(add.contains(&"Stop".to_string()));
        uninstall_hooks_at(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        assert!(!dir.join(".mirai/backups").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrates_legacy_exact_helper_paths_with_shell_metacharacters() {
        let dir = fixture("legacy-unsafe-helper-path");
        let path = dir.join(".claude/settings.json");
        let bin = make_dummy_executable(&dir);
        let bin = bin.to_str().unwrap();
        let legacy = mirai_hook("/opt/$USER/Mirai.app/Contents/MacOS/mirai-ping", "Stop");
        let custom = json!({"type":"command", "command":"echo keep"});
        let raw = json!({"hooks":{"Stop":[{"matcher":"", "hooks":[legacy, custom]}]}}).to_string();
        fs::write(&path, &raw).unwrap();

        let value: Value = serde_json::from_str(&raw).unwrap();
        let (add, update) = migration_for_value(&value, bin);
        assert!(!add.contains(&"Stop".to_string()));
        assert!(update.contains(&"Stop".to_string()));

        install_hooks_at(&path, bin, &simple_hash(&raw)).unwrap();
        let installed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let hooks: Vec<&Value> = installed["hooks"]["Stop"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|group| group["hooks"].as_array().unwrap())
            .collect();
        assert!(hooks.contains(&&custom));
        assert!(hooks.contains(&&mirai_hook(bin, "Stop")));
        assert!(!hooks.contains(&&legacy));

        uninstall_hooks_at(&path).unwrap();
        let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(after["hooks"]["Stop"][0]["hooks"], json!([custom]));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_updates_when_current_and_stale_paths_both_exist() {
        let value = json!({"hooks":{"Stop":[{"hooks":[
            mirai_hook("/old/location/mirai-ping", "Stop"),
            mirai_hook("/new/location/mirai-ping", "Stop")
        ]}]}});

        let (add, update) = migration_for_value(&value, "/new/location/mirai-ping");

        assert!(!add.contains(&"Stop".to_string()));
        assert!(update.contains(&"Stop".to_string()));
    }

    #[test]
    fn installs_claude_tool_completion_and_session_end_hooks() {
        for event in [
            "PostToolUse",
            "PostToolUseFailure",
            "UserPromptSubmit",
            "SessionEnd",
        ] {
            assert!(EVENTS.contains(&event), "missing {event}");
        }
    }

    #[test]
    fn install_rejects_paths_that_expand_inside_double_quotes() {
        let dir = fixture("unsafe-path");
        let path = dir.join(".claude/settings.json");
        let parent = dir.join("$HOME");
        fs::create_dir(&parent).unwrap();
        let bin = make_dummy_executable(&parent);
        assert!(install_hooks_at(&path, bin.to_str().unwrap(), &simple_hash("{}")).is_err());
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preserve_config_when_backup_fails_or_input_disappears() {
        let dir = fixture("conflict");
        let path = dir.join(".claude/settings.json");
        let bin = make_dummy_executable(&dir);
        let original = "{\"model\":\"test\"}";
        fs::write(&path, original).unwrap();
        fs::write(dir.join(".mirai"), "blocked").unwrap();
        assert!(install_hooks_at(&path, bin.to_str().unwrap(), &simple_hash(original)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::remove_file(&path).unwrap();
        assert!(atomic_write_json(&path, &json!({}), Some(original)).is_err());
        assert!(!path.exists());
        atomic_write_json(&path, &json!({}), None).unwrap();
        assert!(atomic_write_json(&path, &json!({"other":true}), None).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preserve_distinct_backups_only_for_real_changes() {
        let dir = fixture("backup");
        let path = dir.join(".claude/settings.json");
        let bin = make_dummy_executable(&dir);
        let original = "{\"model\":\"test\"}\n";
        fs::write(&path, original).unwrap();
        install_hooks_at(&path, bin.to_str().unwrap(), &simple_hash(original)).unwrap();
        let installed = fs::read_to_string(&path).unwrap();
        install_hooks_at(&path, bin.to_str().unwrap(), &simple_hash(&installed)).unwrap();
        uninstall_hooks_at(&path).unwrap();
        uninstall_hooks_at(&path).unwrap();
        let copies: Vec<_> = fs::read_dir(dir.join(".mirai/backups"))
            .unwrap()
            .map(|f| fs::read_to_string(f.unwrap().path()).unwrap())
            .collect();
        assert_eq!(copies.len(), 2);
        assert!(copies.contains(&original.to_owned()) && copies.contains(&installed));
        fs::remove_dir_all(dir).unwrap();
    }

    /// Review P0-3: Co-located Mirai + user hook in SAME matcher group + similarly named user hook!
    #[test]
    fn review_p0_3_uninstall_preserves_same_group_and_similar_name_user_hooks() {
        let dir = fixture("mixed");
        let path = dir.join(".claude/settings.json");

        let mixed = json!({
            "hooks": {
                "Stop": [
                    {
                        "matcher": "custom-matcher",
                        "hooks": [
                            {"type": "command", "command": "\"/Applications/Mirai.app/Contents/MacOS/mirai-ping\" --agent claude_code --event Stop"},
                            {"type": "command", "command": "user-hook --notify"},
                            {"type": "command", "command": "/usr/local/bin/my-mirai-ping-wrapper --keep"}
                        ]
                    }
                ]
            }
        });
        fs::write(&path, serde_json::to_string_pretty(&mixed).unwrap()).unwrap();

        // Uninstall twice (idempotent)
        uninstall_hooks_at(&path).unwrap();
        uninstall_hooks_at(&path).unwrap();

        let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let stop_groups = after["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop_groups.len(), 1);
        assert_eq!(stop_groups[0]["matcher"], "custom-matcher");
        let sub_hooks = stop_groups[0]["hooks"].as_array().unwrap();
        assert_eq!(sub_hooks.len(), 2);
        assert_eq!(sub_hooks[0]["command"], "user-hook --notify");
        assert_eq!(
            sub_hooks[1]["command"],
            "/usr/local/bin/my-mirai-ping-wrapper --keep"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// Review P1-2 & P1-4: Missing hash, stale hash, and missing executable MUST fail without modifying file!
    #[test]
    fn review_p1_2_and_p1_4_reject_missing_hash_stale_hash_and_missing_binary() {
        let dir = fixture("preview");
        let path = dir.join(".claude/settings.json");
        let dummy_bin = make_dummy_executable(&dir);

        let initial_raw = "{\n  \"model\": \"claude\"\n}\n";
        fs::write(&path, initial_raw).unwrap();
        let valid_hash = simple_hash(initial_raw);

        // 1. Empty hash rejected
        assert!(install_hooks_at(&path, dummy_bin.to_str().unwrap(), "").is_err());
        // 2. Stale hash rejected
        assert!(install_hooks_at(&path, dummy_bin.to_str().unwrap(), "deadbeef").is_err());
        // 3. Missing executable rejected
        assert!(install_hooks_at(&path, "/nonexistent/mirai-ping", &valid_hash).is_err());
        // Original file completely untouched!
        assert_eq!(fs::read_to_string(&path).unwrap(), initial_raw);

        // 4. Valid hash + valid executable succeeds and is idempotent
        install_hooks_at(&path, dummy_bin.to_str().unwrap(), &valid_hash).unwrap();
        let second_hash = simple_hash(&fs::read_to_string(&path).unwrap());
        install_hooks_at(&path, dummy_bin.to_str().unwrap(), &second_hash).unwrap();

        let after: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(after["hooks"]["Stop"].as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
