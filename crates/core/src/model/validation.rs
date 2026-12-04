use super::value_checks::{check_action, check_tile, http_url, valid_icon_name, valid_ssh_alias};
use super::{Button, Config, Confirm, Layout};
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

pub fn parse_layout(json: &str) -> Result<Layout, String> {
    decode(json, "layout")
}
pub fn parse_config(json: &str) -> Result<Config, String> {
    decode(json, "config")
}

fn decode<T: DeserializeOwned>(json: &str, kind: &str) -> Result<T, String> {
    serde_json::from_str(json).map_err(|err| {
        let description = err.to_string();
        if let Some(variant) = description
            .strip_prefix("unknown variant `")
            .and_then(|s| s.split('`').next())
        {
            format!(
                "Okänd typ eller okänt val ”{variant}” i {kind} på rad {}.",
                err.line()
            )
        } else {
            format!(
                "Ogiltig {kind} på rad {}, kolumn {}: {err}",
                err.line(),
                err.column()
            )
        }
    })
}

pub fn validate(layout: &Layout, config: &Config) -> Result<(), String> {
    validate_config(config)?;
    let mut ids = BTreeSet::new();
    for page in &layout.pages {
        if page.id.trim().is_empty() || page.name.trim().is_empty() {
            return Err("Alla sidor behöver både id och namn.".into());
        }
        if !ids.insert(page.id.as_str()) {
            return Err(format!("Sid-id ”{}” förekommer flera gånger.", page.id));
        }
    }
    if !ids.contains(layout.home.as_str()) {
        return Err(format!("Startsidan ”{}” saknas.", layout.home));
    }
    for page in &layout.pages {
        for (&key, button) in &page.keys {
            if usize::from(key) >= crate::KEY_COUNT {
                return Err(format!(
                    "Sida ”{}”: knappnummer {key} ska vara 0–31.",
                    page.id
                ));
            }
            check_button(button, page.id == layout.home, &ids, config)
                .map_err(|e| format!("Sida ”{}”, knapp {key}: {e}", page.id))?;
        }
    }
    Ok(())
}

fn check_button(b: &Button, home: bool, ids: &BTreeSet<&str>, cfg: &Config) -> Result<(), String> {
    if b.glyph.chars().count() > 5 {
        return Err("Glyfen får vara högst fem tecken.".into());
    }
    if !matches!(
        b.style.as_str(),
        "ok" | "work"
            | "wait"
            | "ask"
            | "err"
            | "idle"
            | "claude"
            | "codex"
            | "brain"
            | "srv"
            | "git"
            | "skript"
            | "sys"
            | "nav"
            | "v2"
    ) {
        return Err(format!("Okänd knappstil ”{}”.", b.style));
    }
    if b.icon.as_deref().is_some_and(|name| !valid_icon_name(name)) {
        return Err("Ikonen måste vara ett PNG-filnamn i icons/.".into());
    }
    for a in [&b.action, &b.hold_action].into_iter().flatten() {
        check_action(a, ids, cfg)?;
    }
    if let Some(tile) = &b.tile {
        check_tile(tile, cfg)?;
    }
    if home && b.effective_confirm(cfg) > Confirm::None {
        return Err("En knapp som kräver bekräftelse får inte ligga på startsidan.".into());
    }
    let tap_level = b
        .action
        .as_ref()
        .map(|a| a.minimum_confirm(cfg))
        .unwrap_or_default();
    if b.hold_action.is_some() && b.confirm.max(tap_level) > Confirm::None {
        return Err("Ordinarie åtgärd kräver håll. Lägg hållåtgärden på en egen knapp.".into());
    }
    Ok(())
}

fn validate_config(cfg: &Config) -> Result<(), String> {
    super::mcp::validate(&cfg.mcp)?;
    if cfg.port == 0 {
        return Err("Porten ska vara 1–65535.".into());
    }
    if cfg.brightness > 100 || cfg.dim_brightness > cfg.brightness {
        return Err(
            "Ljusstyrkan ska vara 0–100 och dämpningsnivån högst normal ljusstyrka.".into(),
        );
    }
    if [
        cfg.hold_ms,
        cfg.double_window_ms,
        cfg.dim_after_s,
        cfg.poll_s.http,
        cfg.poll_s.cmd,
        cfg.poll_s.ssh_metrics,
        cfg.ssh.timeout_s,
        cfg.ssh.connect_timeout_s,
    ]
    .contains(&0)
    {
        return Err("Tider och pollningsintervall måste vara större än noll.".into());
    }
    if !(1..=110).contains(&cfg.permission_timeout_s) {
        return Err("Behörighetens tidsgräns ska vara 1–110 sekunder.".into());
    }
    if cfg.thresholds.warn > cfg.thresholds.error || cfg.thresholds.error > 100 {
        return Err("Gränserna kräver varning ≤ fel ≤ 100.".into());
    }
    if cfg.ssh.executable.trim().is_empty() || !valid_env_name(&cfg.pane_env) {
        return Err("Kontrollera SSH-programmet och namnet på panelens miljövariabel.".into());
    }
    for (id, srv) in &cfg.servers {
        if id.trim().is_empty() || !valid_ssh_alias(&srv.ssh_alias) || !http_url(&srv.url) {
            return Err(format!(
                "Server ”{id}” behöver id, SSH-alias och en HTTP(S)-adress."
            ));
        }
    }
    for (id, cmd) in &cfg.commands {
        if id.trim().is_empty()
            || cmd.run.first().is_none_or(|a| a.trim().is_empty())
            || cmd.run.iter().any(|arg| arg.contains('\0'))
            || cmd.timeout_s == 0
        {
            return Err(format!(
                "Kommando ”{id}” behöver id, körbart program och positiv tidsgräns."
            ));
        }
    }
    if cfg.psmux.enabled {
        check_templates(cfg)?;
    }
    Ok(())
}

fn valid_env_name(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn check_templates(cfg: &Config) -> Result<(), String> {
    let p = &cfg.psmux;
    for (argv, required) in [
        (&p.send_text, &["{pane}", "{text}"][..]),
        (&p.send_key, &["{pane}", "{key}"][..]),
        (&p.focus, &["{pane}"][..]),
    ] {
        if argv.first().is_none_or(|a| a.trim().is_empty())
            || required
                .iter()
                .any(|token| !argv.iter().skip(1).any(|arg| arg == *token))
        {
            return Err(format!(
                "psmux-mallen behöver ett program och argumenten {}.",
                required.join(", ")
            ));
        }
    }
    Ok(())
}
