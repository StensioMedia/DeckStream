use deckstream_core::{
    model::PsmuxConfig,
    ports::{PaneCommand, PaneSender, PaneTarget},
};
use std::io;

pub(super) async fn send(
    panes: &impl PaneSender,
    config: &PsmuxConfig,
    target: &PaneTarget,
    text: Option<&str>,
    key: Option<&str>,
    enter: bool,
) -> io::Result<()> {
    if let Some(text) = text {
        panes.send(config, target, PaneCommand::Text(text)).await?;
    }
    if let Some(key) = key.or(enter.then_some("Enter")) {
        panes.send(config, target, PaneCommand::Key(key)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
