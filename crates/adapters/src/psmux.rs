use crate::servers::run_psmux;
use deckstream_core::{
    model::PsmuxConfig,
    ports::{PaneCommand, PaneSender, PaneTarget},
};
use std::io;

pub struct Psmux;

impl PaneSender for Psmux {
    async fn send(
        &self,
        config: &PsmuxConfig,
        target: &PaneTarget,
        command: PaneCommand<'_>,
    ) -> io::Result<()> {
        // psmux 3.4 interprets these payloads as flags even after -l and --.
        if matches!(command, PaneCommand::Text(text) if text.starts_with('-')) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Paneltext som börjar med '-' spärras: psmux 3.4 kan tolka texten som kommandoflaggor.",
            ));
        }
        let args = arguments(config, target, command)?;
        run_psmux(&args).await
    }
}

fn qualified_pane(target: &PaneTarget) -> io::Result<String> {
    let error =
        || io::Error::other("Panelens session eller id är okänt. Kontrollera Claude-hookarna.");
    let (named, pane) = match target.id.split_once(':') {
        Some((name, pane)) => (Some(name), pane),
        None => (None, target.id.as_str()),
    };
    let session = target.session.as_deref().ok_or_else(error)?;
    if session.is_empty()
        || session.starts_with('-')
        || named.is_some_and(|name| name != session)
        || !session
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(error());
    }
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let stable_id = pane.strip_prefix('.').unwrap_or(pane);
    if stable_id.strip_prefix('%').is_some_and(numeric) {
        return Ok(format!("={session}:.{stable_id}"));
    }
    if pane
        .split_once('.')
        .is_some_and(|(window, index)| numeric(window) && numeric(index))
    {
        return Ok(format!("={session}:{pane}"));
    }
    Err(error())
}

fn arguments(
    config: &PsmuxConfig,
    target: &PaneTarget,
    command: PaneCommand<'_>,
) -> io::Result<Vec<String>> {
    let pane = qualified_pane(target)?;
    let (template, content) = match command {
        PaneCommand::Focus => (&config.focus, ""),
        PaneCommand::Text(value) => (&config.send_text, value),
        PaneCommand::Key(value) => (&config.send_key, value),
    };
    Ok(template
        .iter()
        .map(|slot| match slot.as_str() {
            "{pane}" => pane.clone(),
            "{text}" | "{key}" => content.to_owned(),
            _ => slot.clone(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colliding_ids_have_distinct_explicit_targets_for_text_keys_and_focus() {
        let config = PsmuxConfig::default();
        let target = |session: &str| PaneTarget {
            id: "%1".into(),
            session: Some(session.into()),
        };
        assert_eq!(
            arguments(
                &config,
                &target("a"),
                PaneCommand::Text("/review gå igenom")
            )
            .unwrap(),
            [
                "psmux",
                "send-keys",
                "-t",
                "=a:.%1",
                "-l",
                "/review gå igenom"
            ]
        );
        assert_eq!(
            arguments(&config, &target("b"), PaneCommand::Focus).unwrap(),
            ["psmux", "select-pane", "-t", "=b:.%1"]
        );
        assert_eq!(
            arguments(&config, &target("a"), PaneCommand::Key("Enter")).unwrap(),
            ["psmux", "send-keys", "-t", "=a:.%1", "Enter"]
        );
    }

    #[test]
    fn ambiguous_or_contradictory_targets_are_rejected() {
        for (id, session) in [("%1", None), ("b:0.1", Some("a")), ("%", Some("a"))] {
            let target = PaneTarget {
                id: id.into(),
                session: session.map(String::from),
            };
            assert!(qualified_pane(&target).is_err());
        }
    }

    #[tokio::test]
    async fn leading_dash_text_is_rejected_before_starting_any_process() {
        let mut config = PsmuxConfig::default();
        config.send_text[0] = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/psmux-must-not-start/does-not-exist.exe")
            .to_string_lossy()
            .into_owned();
        let target = PaneTarget {
            id: "%1".into(),
            session: Some("isolated-test".into()),
        };
        for text in ["-", "-t", "-R", "--", "-leading text", "-räksmörgås 😀"] {
            let error = Psmux
                .send(&config, &target, PaneCommand::Text(text))
                .await
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{text}");
            assert!(error.to_string().contains("psmux 3.4"));
        }
    }
}
