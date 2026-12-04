use super::{Action, Config, Metric, Tile};
use std::collections::BTreeSet;

pub(super) fn check_action(
    action: &Action,
    pages: &BTreeSet<&str>,
    config: &Config,
) -> Result<(), String> {
    match action {
        Action::Page { id } if !pages.contains(id.as_str()) => {
            Err(format!("Sidan ”{id}” finns inte."))
        }
        Action::Command { id } => check_command(id, config),
        Action::Mcp { id } if !config.mcp.bindings.contains_key(id) => Err(format!(
            "MCP-kopplingen ”{id}” finns inte i inställningarna."
        )),
        Action::Hotkey { keys } if keys.is_empty() || keys.iter().any(|s| s.trim().is_empty()) => {
            Err("Kortkommandot behöver minst en tangent och får inte ha tomma tangentnamn.".into())
        }
        Action::Pane { text, key, enter } => match (text, key) {
            (Some(text), None) if !text.is_empty() => Ok(()),
            (None, Some(key)) if !key.trim().is_empty() && !enter => Ok(()),
            _ => Err("Pane kräver antingen text eller en tangent. Enter hör till text.".into()),
        },
        Action::Ssh { server, command } => {
            check_server(server, config)?;
            if !valid_deck_command(command) {
                return Err(format!("Ogiltigt deck-run-kommando ”{command}”."));
            }
            Ok(())
        }
        Action::Open { target }
            if !http_url(target)
                && !matches!(
                    target.as_str(),
                    "deckstream:settings"
                        | "deckstream:status"
                        | "deckstream:reload"
                        | "deckstream:codex-review"
                ) =>
        {
            Err("Öppna kräver en HTTP(S)-adress eller ett känt DeckStream-mål.".into())
        }
        Action::Http {
            url,
            method,
            secret,
            ..
        } => check_http(url, method, secret.as_deref()),
        Action::SelectSlot { slot: 0 } => Err("Sessionsplatser numreras från 1.".into()),
        Action::Brightness { delta } if !(-100..=100).contains(delta) => {
            Err("Ljusändring ska ligga mellan −100 och 100.".into())
        }
        Action::Multi { steps } => steps
            .iter()
            .try_for_each(|step| check_action(step, pages, config)),
        _ => Ok(()),
    }
}

pub(super) fn check_tile(tile: &Tile, config: &Config) -> Result<(), String> {
    match tile {
        Tile::Agent { slot: 0 } => Err("Sessionsplatser numreras från 1.".into()),
        Tile::Http {
            server,
            expect,
            warn_ms,
        } => {
            check_server(server, config)?;
            if !(100..=599).contains(expect) || *warn_ms == 0 {
                return Err("HTTP-rutan kräver statuskod 100–599 och positiv varningstid.".into());
            }
            Ok(())
        }
        Tile::SshMetrics { server, show, name } => {
            check_server(server, config)?;
            if matches!(show, Metric::Service | Metric::Timer)
                && !name.as_deref().is_some_and(safe_unit)
            {
                return Err("Rutan kräver ett tjänst- eller timernamn.".into());
            }
            Ok(())
        }
        Tile::Cmd { id } => {
            check_command(id, config)?;
            if config.commands[id].confirm != super::Confirm::None || config.commands[id].detached {
                return Err("En kommandoruta kräver ett kommando med utdata som får köras utan bekräftelse.".into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_http(url: &str, method: &str, secret: Option<&str>) -> Result<(), String> {
    if !http_url(url) {
        return Err("HTTP kräver en http://- eller https://-adress med värdnamn.".into());
    }
    if !matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) {
        return Err(format!("Okänd HTTP-metod ”{method}”."));
    }
    if secret.is_some_and(|s| !safe_name(s)) {
        return Err("HTTP-hemligheten ska anges med ett giltigt namn.".into());
    }
    Ok(())
}

fn check_command(id: &str, config: &Config) -> Result<(), String> {
    config
        .commands
        .contains_key(id)
        .then_some(())
        .ok_or_else(|| format!("Kommandot ”{id}” finns inte i config."))
}

fn check_server(id: &str, config: &Config) -> Result<(), String> {
    config
        .servers
        .contains_key(id)
        .then_some(())
        .ok_or_else(|| format!("Servern ”{id}” finns inte i config."))
}

pub(super) fn http_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
        && !authority.contains('@')
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
}

pub(super) fn safe_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub(super) fn safe_unit(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._@:-".contains(&b))
}

pub fn valid_ssh_alias(alias: &str) -> bool {
    safe_unit(alias)
}

pub fn valid_deck_command(s: &str) -> bool {
    matches!(s, "metrics" | "reboot")
        || s.split_once(' ')
            .is_some_and(|(verb, unit)| matches!(verb, "restart" | "reload") && safe_unit(unit))
}

pub fn valid_icon_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered_device = device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"));
    name.len() <= 100
        && !stem.is_empty()
        && !stem.starts_with('.')
        && !matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !numbered_device.is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
        && ext.eq_ignore_ascii_case("png")
        && !name
            .chars()
            .any(|c| c.is_control() || r#"\/:"<>|?*"#.contains(c))
}
