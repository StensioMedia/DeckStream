use crate::files::atomic_write;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use deckstream_adapters::hook_probe::EVENTS;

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
pub fn merge(
    settings: &mut Value,
    port: u16,
    exe: &Path,
    pane_env: &str,
    _bridge: bool,
) -> Result<(), String> {
    let root = settings
        .as_object_mut()
        .ok_or("Claude-inställningen behöver vara ett objekt")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("hooks är inte ett objekt")?;
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        groups.retain_mut(|group| {
            if let Some(entries) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                let count = entries.len();
                entries.retain(|h| !ours(h));
                return count == 0 || !entries.is_empty();
            }
            true
        });
    }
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
    fs::create_dir_all(dir)?;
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
    merge(&mut settings, port, exe, pane_env, bridge).map_err(io::Error::other)?;
    if let Some(bytes) = old {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        fs::write(dir.join(format!("settings.deckstream-{stamp}.bak")), bytes)?;
    }
    atomic_write(&path, &serde_json::to_vec_pretty(&settings)?)?;
    cleanup()
}

#[cfg(test)]
mod tests;
