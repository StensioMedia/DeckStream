//! Bildrevisioner och knapphändelser delas av den virtuella decken och XL-adaptern.
use deckstream_core::KEY_COUNT;
use std::{io, sync::Arc, thread::JoinHandle};
use tokio::sync::{mpsc::UnboundedSender, watch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckFrame {
    pub keys: Vec<Arc<Vec<u8>>>,
    pub brightness: u8,
}

impl Default for DeckFrame {
    fn default() -> Self {
        let blank = Arc::new(Vec::new());
        Self {
            keys: vec![blank; KEY_COUNT],
            brightness: 70,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckEvent {
    Key { key: u8, down: bool },
    Connected(bool),
    Busy,
}

pub type Driver = fn(watch::Receiver<DeckFrame>, UnboundedSender<DeckEvent>) -> JoinHandle<()>;

pub use deckstream_core::ports::DeckDevice;

/// Kvitterar först efter lyckad flush. Efter avbrott skickas hela skärmen igen.
#[derive(Default)]
pub struct DisplayWriter {
    last: Option<DeckFrame>,
}

impl DisplayWriter {
    pub fn send(&mut self, frame: &DeckFrame, device: &mut impl DeckDevice) -> io::Result<()> {
        if frame.keys.len() != KEY_COUNT || frame.brightness > 100 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Ogiltig deckbild eller ljusstyrka",
            ));
        }
        let last = self.last.take();
        if last
            .as_ref()
            .is_none_or(|old| old.brightness != frame.brightness)
        {
            device.brightness(frame.brightness)?;
        }
        let mut dirty = false;
        for (key, png) in frame.keys.iter().enumerate() {
            if last.as_ref().is_some_and(|old| old.keys[key] == *png) {
                continue;
            }
            device.image(key as u8, png)?;
            dirty = true;
        }
        if dirty {
            device.flush()?;
        }
        self.last = Some(frame.clone());
        Ok(())
    }
}

#[derive(Default)]
pub struct VirtualDeck(pub DeckFrame);

impl DeckDevice for VirtualDeck {
    fn brightness(&mut self, level: u8) -> io::Result<()> {
        self.0.brightness = level;
        Ok(())
    }
    fn image(&mut self, key: u8, png: &[u8]) -> io::Result<()> {
        let dest = self
            .0
            .keys
            .get_mut(usize::from(key))
            .ok_or_else(|| io::Error::other("Fel knappnummer"))?;
        *dest = Arc::new(png.to_vec());
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn virtual_driver(
    mut frames: watch::Receiver<DeckFrame>,
    events: UnboundedSender<DeckEvent>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
            return;
        };
        let mut writer = DisplayWriter::default();
        let mut deck = VirtualDeck::default();
        if events.send(DeckEvent::Connected(true)).is_err() {
            return;
        }
        runtime.block_on(async {
            loop {
                if writer.send(&frames.borrow_and_update(), &mut deck).is_err() {
                    break;
                }
                if frames.changed().await.is_err() {
                    break;
                }
            }
        });
        let _ = events.send(DeckEvent::Connected(false));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Count {
        writes: u32,
        flushes: u32,
        brightness: u32,
        fail: bool,
    }
    impl DeckDevice for Count {
        fn image(&mut self, _: u8, _: &[u8]) -> io::Result<()> {
            self.writes += 1;
            Ok(())
        }
        fn brightness(&mut self, _: u8) -> io::Result<()> {
            self.brightness += 1;
            Ok(())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            if self.fail {
                Err(io::Error::other("Urkopplad"))
            } else {
                Ok(())
            }
        }
    }
    #[test]
    fn commits_changed_keys_only_and_retries_all_after_failed_flush() {
        let mut recorder = Count::default();
        let mut writer = DisplayWriter::default();
        let mut frame = DeckFrame::default();
        writer.send(&frame, &mut recorder).unwrap();
        writer.send(&frame, &mut recorder).unwrap();
        assert_eq!(
            (recorder.writes, recorder.flushes, recorder.brightness),
            (32, 1, 1)
        );
        frame.keys[5] = Arc::new(vec![1]);
        recorder.fail = true;
        assert!(writer.send(&frame, &mut recorder).is_err());
        assert_eq!(recorder.writes, 33);
        recorder.fail = false;
        writer.send(&frame, &mut recorder).unwrap();
        assert_eq!(recorder.writes, 65);
        frame.brightness = 15;
        writer.send(&frame, &mut recorder).unwrap();
        assert_eq!(
            (recorder.writes, recorder.flushes, recorder.brightness),
            (65, 3, 3)
        );
    }
}
