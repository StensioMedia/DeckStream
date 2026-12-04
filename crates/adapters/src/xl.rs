use crate::device::{DeckDevice, DeckEvent, DeckFrame, DisplayWriter};
use deckstream_core::KEY_COUNT;
use elgato_streamdeck::{StreamDeck, StreamDeckInput, info::Kind, list_devices, new_hidapi};
use std::{
    io,
    thread::{self, JoinHandle},
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{mpsc::UnboundedSender, oneshot, watch},
};

struct XlOutput(StreamDeck);

impl DeckDevice for XlOutput {
    fn brightness(&mut self, level: u8) -> io::Result<()> {
        self.0.set_brightness(level).map_err(io::Error::other)
    }
    fn image(&mut self, key: u8, png: &[u8]) -> io::Result<()> {
        if png.is_empty() {
            return self.0.clear_button_image(key).map_err(io::Error::other);
        }
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .map_err(io::Error::other)?;
        self.0
            .set_button_image(key, image)
            .map_err(io::Error::other)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().map_err(io::Error::other)
    }
}

fn open() -> io::Result<(StreamDeck, XlOutput)> {
    let api = new_hidapi().map_err(io::Error::other)?;
    let (kind, serial) = list_devices(&api)
        .into_iter()
        .find(|(kind, _)| matches!(kind, Kind::Xl | Kind::XlV2))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Stream Deck XL saknas"))?;
    let input = StreamDeck::connect(&api, kind, &serial).map_err(io::Error::other)?;
    let output = StreamDeck::connect(&api, kind, &serial).map_err(io::Error::other)?;
    Ok((input, XlOutput(output)))
}

fn read_buttons(
    input: StreamDeck,
    events: &UnboundedSender<DeckEvent>,
    reader: oneshot::Sender<()>,
) {
    let mut previous = [false; KEY_COUNT];
    while !reader.is_closed() {
        match input.read_input(Some(Duration::from_millis(50))) {
            Ok(StreamDeckInput::ButtonStateChange(states)) if states.len() == KEY_COUNT => {
                for (key, (last, down)) in previous.iter_mut().zip(states).enumerate() {
                    if *last != down
                        && events
                            .send(DeckEvent::Key {
                                key: key as u8,
                                down,
                            })
                            .is_err()
                    {
                        return;
                    }
                    *last = down;
                }
            }
            Err(_) => break,
            _ => {}
        }
    }
}

fn connected(
    runtime: &Runtime,
    frames: &mut watch::Receiver<DeckFrame>,
    events: &UnboundedSender<DeckEvent>,
    input: StreamDeck,
    mut output: XlOutput,
) {
    let (reader, stopped) = oneshot::channel();
    thread::scope(|scope| {
        scope.spawn(move || read_buttons(input, events, reader));
        runtime.block_on(write_frames(frames, events, stopped, &mut output));
    });
    let _ = output
        .0
        .clear_all_button_images()
        .and_then(|()| output.0.flush());
}

async fn write_frames(
    frames: &mut watch::Receiver<DeckFrame>,
    events: &UnboundedSender<DeckEvent>,
    mut reader_stopped: oneshot::Receiver<()>,
    output: &mut impl DeckDevice,
) {
    let mut writer = DisplayWriter::default();
    // Varje ny anslutning behöver hela bilden även om ingen knapp ändrats.
    frames.mark_changed();
    loop {
        tokio::select! {
            biased;
            _ = &mut reader_stopped => break,
            _ = events.closed() => break,
            changed = frames.changed() => if changed.is_err() { break; },
        }
        let frame = frames.borrow_and_update().clone();
        if writer.send(&frame, output).is_err() {
            break;
        }
    }
}

pub fn driver(
    mut frames: watch::Receiver<DeckFrame>,
    events: UnboundedSender<DeckEvent>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
            return;
        };
        let mut was_busy = false;
        while !events.is_closed() && frames.has_changed().is_ok() {
            if let Ok((input, output)) = open() {
                was_busy = false;
                if events.send(DeckEvent::Connected(true)).is_err() {
                    return;
                }
                connected(&runtime, &mut frames, &events, input, output);
                let _ = events.send(DeckEvent::Connected(false));
            } else {
                let busy = elgato_running();
                if busy && !was_busy {
                    let _ = events.send(DeckEvent::Busy);
                }
                was_busy = busy;
            }
            for _ in 0..20 {
                if events.is_closed() || frames.has_changed().is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    })
}

#[cfg(test)]
mod tests;

fn elgato_running() -> bool {
    #[cfg(windows)]
    {
        crate::windows::desktop::elgato_running().unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
