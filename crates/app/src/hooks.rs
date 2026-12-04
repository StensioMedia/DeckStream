use crate::files::atomic_write;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use deckstream_adapters::hook_probe::EVENTS;
mod empty_settings;

fn ours(hook: &Value) -> bool {
    if hook["type"] == "http"
        && let Some(url) = hook["url"].as_str()
        && let Some(rest) = url.strip_prefix("http://127.0.0.1:")
        && let Some((port, event)) = rest.split_once("/hooks/claude/")
    {
        return port.parse::<u16>().is_ok() && EVENTS.contains(&event);
    }
    if hook["type"] != "command" {
        return false;
    }
    let Some((exe, args)) = hook["command"]
        .as_str()
        .and_then(|s| s.strip_prefix('"'))
        .and_then(|s| s.split_once("\" "))
    else {
        return false;
    };
    let parts: Vec<_> = args.split_whitespace().collect();
    let recognized = match parts.as_slice() {
        ["--session-start", port, env] => valid_arguments(port, env),
        ["--claude-hook", port, env, event] => valid_arguments(port, env) && EVENTS.contains(event),
        _ => false,
    };
    !exe.contains(['"', '\r', '\n'])
        && Path::new(exe)
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("deckstream.exe"))
        && recognized
}
fn valid_arguments(port: &str, env: &str) -> bool {
    port.parse::<u16>().is_ok()
        && !env.is_empty()
        && env.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn remove_ours(settings: &mut Value) -> Result<bool, String> {
    let root = settings
        .as_object_mut()
        .ok_or("Claude-inställningen behöver vara ett objekt")?;
    let Some(value) = root.get_mut("hooks") else {
        return Ok(false);
    };
    let hooks = value.as_object_mut().ok_or("hooks är inte ett objekt")?;
    let mut changed = false;
    hooks.retain(|_, groups| {
        let Some(groups) = groups.as_array_mut() else {
            return true;
        };
        let initially_empty = groups.is_empty();
        groups.retain_mut(|group| {
            let Some(entries) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let before = entries.len();
            entries.retain(|hook| !ours(hook));
            changed |= entries.len() != before;
            before == 0 || !entries.is_empty()
        });
        initially_empty || !groups.is_empty()
    });
    if changed && hooks.is_empty() {
        root.remove("hooks");
    }
    Ok(changed)
}

pub fn config_dir() -> io::Result<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".claude")))
        .ok_or_else(|| io::Error::other("Användarprofil saknas"))
}

pub fn merge(
    settings: &mut Value,
    port: u16,
    exe: &Path,
    pane_env: &str,
    _bridge: bool,
) -> Result<(), String> {
    remove_ours(settings)?;
    let root = settings
        .as_object_mut()
        .ok_or("Claude-inställningen behöver vara ett objekt")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("hooks är inte ett objekt")?;
    for event in EVENTS {
        let arr = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or("Ogiltig hookgrupp")?;
        let hook = {
            let exe = exe.to_str().ok_or("Ogiltig exe-sökväg")?.replace('\\', "/");
            if exe.contains(['"', '\n', '\r', '$', '`'])
                || !valid_arguments(&port.to_string(), pane_env)
            {
                return Err("Exe-sökvägen kan inte användas i en Claude-hook".into());
            }
            json!({"type":"command",
                "command":format!("\"{exe}\" --claude-hook {port} {pane_env} {event}"),
                "timeout":if event=="PermissionRequest"{120}else{3}})
        };
        arr.push(json!({"hooks":[hook]}));
    }
    Ok(())
}
pub fn install(dir: &Path, port: u16, exe: &Path, pane_env: &str, bridge: bool) -> io::Result<()> {
    install_with_cleanup(
        dir,
        port,
        exe,
        pane_env,
        bridge,
        deckstream_adapters::windows::user_env::remove_hook_token,
    )
}

fn install_with_cleanup(
    dir: &Path,
    port: u16,
    exe: &Path,
    pane_env: &str,
    bridge: bool,
    cleanup: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    install_settings(dir, port, exe, pane_env, bridge)?;
    cleanup()
}

fn install_settings(
    dir: &Path,
    port: u16,
    exe: &Path,
    pane_env: &str,
    bridge: bool,
) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let _guard =
        deckstream_adapters::windows::settings_lock(&dir.join("settings.deckstream.lock"))?;
    let mut previous_marker = None;
    let result = edit(dir, false, |settings, missing| {
        let empty = empty_settings::EmptySettings::from(settings, missing);
        merge(settings, port, exe, pane_env, bridge).map_err(io::Error::other)?;
        previous_marker = empty.remember(dir)?;
        Ok(true)
    });
    if result.is_err()
        && let Some(previous) = previous_marker
    {
        let restored = match previous {
            Some(marker) => marker.write(dir),
            None => fs::remove_file(dir.join(empty_settings::FILE)),
        };
        return crate::cleanup_results([
            ("Claude-inställningar", result),
            ("Återställ hookmetadata", restored),
        ]);
    }
    result
}

pub fn uninstall(dir: &Path) -> io::Result<()> {
    if !dir.try_exists()? {
        return Ok(());
    }
    let _guard =
        deckstream_adapters::windows::settings_lock(&dir.join("settings.deckstream.lock"))?;
    let empty = empty_settings::EmptySettings::load(dir)?;
    let remove_if_empty = empty.as_ref().is_some_and(|e| e.missing_file);
    edit(dir, remove_if_empty, |settings, _| {
        let removed = remove_ours(settings).map_err(io::Error::other)?;
        if removed && let Some(empty) = &empty {
            empty.restore(settings);
        }
        Ok(removed)
    })?;
    if empty.is_some() {
        fs::remove_file(dir.join(empty_settings::FILE))?;
    }
    Ok(())
}

fn edit(
    dir: &Path,
    remove_if_empty: bool,
    update: impl FnOnce(&mut Value, bool) -> io::Result<bool>,
) -> io::Result<()> {
    let path = dir.join("settings.json");
    let old = match fs::read(&path) {
        Ok(data) => Some(data),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut settings = match &old {
        Some(s) => serde_json::from_slice(s)?,
        None => json!({}),
    };
    if !update(&mut settings, old.is_none())? {
        return Ok(());
    }
    if let Some(bytes) = &old {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let mut backup =
            fs::File::create_new(dir.join(format!("settings.deckstream-{stamp}.bak")))?;
        use std::io::Write;
        backup.write_all(bytes)?;
        backup.sync_all()?;
    }
    let current = match fs::read(&path) {
        Ok(data) => Some(data),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if current != old {
        return Err(io::Error::other(
            "Claude-inställningarna ändrades under redigeringen. Försök igen.",
        ));
    }
    if remove_if_empty && settings.as_object().is_some_and(|root| root.is_empty()) {
        return fs::remove_file(path);
    }
    atomic_write(&path, &serde_json::to_vec_pretty(&settings)?)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod uninstall_tests {
    use super::*;
    fn test_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap())
    }

    #[test]
    fn uninstall_round_trip_preserves_foreign_hooks_and_backs_up_before_writing() {
        let dir = test_dir();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let original = json!({"theme":"dark","hooks":{"SessionStart":[{"matcher":"mine",
            "hooks":[{"type":"command","command":"echo mine"}]}],"Stop":[],"Custom":[],"Other":[{"hooks":[]}]}});
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        install_settings(
            &dir,
            5800,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
        )
        .unwrap();
        let installed = fs::read(&path).unwrap();
        uninstall(&dir).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            original
        );
        let backups = || {
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "bak"))
                .collect::<Vec<_>>()
        };
        assert!(backups().iter().any(|p| fs::read(p).unwrap() == installed));
        uninstall(&dir).unwrap();
        assert_eq!(backups().len(), 2);
        assert!(!dir.join(empty_settings::FILE).exists());
        fs::write(&path, br#"{"hooks":{}}"#).unwrap();
        for port in [5800, 5801] {
            install_settings(
                &dir,
                port,
                Path::new("C:/test/deckstream.exe"),
                "PANE",
                false,
            )
            .unwrap();
        }
        uninstall(&dir).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
            json!({"hooks":{}})
        );
    }

    #[test]
    fn failed_install_restores_metadata_and_reports_an_active_settings_lock() {
        let dir = test_dir();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, br#"{"hooks":{}}"#).unwrap();
        fs::create_dir(path.with_extension("deckstream-new")).unwrap();
        assert!(
            install_settings(
                &dir,
                5800,
                Path::new("C:/test/deckstream.exe"),
                "PANE",
                false
            )
            .is_err()
        );
        assert!(!dir.join(empty_settings::FILE).exists());
        assert_eq!(fs::read(path).unwrap(), br#"{"hooks":{}}"#);
        let _guard =
            deckstream_adapters::windows::settings_lock(&dir.join("settings.deckstream.lock"))
                .unwrap();
        assert_eq!(
            uninstall(&dir).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn newly_created_settings_are_removed_only_while_they_contain_nothing_else() {
        let dir = test_dir();
        let path = dir.join("settings.json");
        let install = || {
            install_settings(
                &dir,
                5800,
                Path::new("C:/test/deckstream.exe"),
                "PANE",
                false,
            )
            .unwrap()
        };
        install();
        install();
        uninstall(&dir).unwrap();
        assert!(!path.exists());
        install();
        let mut settings: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        settings["theme"] = json!("dark");
        fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
        uninstall(&dir).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
            json!({"theme":"dark"})
        );
    }

    #[test]
    fn uninstall_handles_missing_invalid_and_mixed_settings() {
        let dir = test_dir();
        uninstall(&dir).unwrap();
        assert!(!dir.exists());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, b"invalid").unwrap();
        assert!(uninstall(&dir).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"invalid");

        let ours = json!({"type":"command","command":"\"C:/old/deckstream.exe\" --session-start 5800 PANE"});
        let foreign = json!({"type":"command","command":"echo untouched"});
        let mut settings =
            json!({"hooks":{"SessionStart":[{"matcher":"*","hooks":[ours, foreign]}]}});
        assert!(remove_ours(&mut settings).unwrap());
        assert_eq!(
            settings,
            json!({"hooks":{"SessionStart":[{"matcher":"*","hooks":[foreign]}]}})
        );
        let mut empty = json!({});
        merge(
            &mut empty,
            5800,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
        )
        .unwrap();
        assert!(remove_ours(&mut empty).unwrap());
        assert_eq!(empty, json!({}));
    }
}
