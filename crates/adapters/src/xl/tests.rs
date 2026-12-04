use super::*;
use std::sync::Arc;
use tokio::{sync::mpsc, time::timeout};

struct Recorder {
    changed: Vec<u8>,
    flushes: UnboundedSender<Vec<u8>>,
}

impl DeckDevice for Recorder {
    fn brightness(&mut self, _: u8) -> io::Result<()> {
        Ok(())
    }

    fn image(&mut self, key: u8, _: &[u8]) -> io::Result<()> {
        self.changed.push(key);
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes
            .send(std::mem::take(&mut self.changed))
            .map_err(io::Error::other)
    }
}

#[tokio::test]
async fn update_and_reconnect_repaint_the_expected_keys() {
    let (frames, mut rx) = watch::channel(DeckFrame::default());
    let (events, _events_rx) = mpsc::unbounded_channel();
    let (flushes, mut written) = mpsc::unbounded_channel();
    let mut deck = Recorder {
        changed: vec![],
        flushes,
    };
    let all: Vec<u8> = (0..KEY_COUNT as u8).collect();
    for attempt in 0..2 {
        let (reader, stopped) = oneshot::channel();
        let simulate = async {
            assert_eq!(written.recv().await.unwrap(), all);
            if attempt == 0 {
                frames.send_modify(|frame| frame.keys[7] = Arc::new(vec![1]));
                assert_eq!(written.recv().await.unwrap(), [7]);
            }
            drop(reader); // USB-läsaren kopplades bort under vila.
        };
        timeout(Duration::from_secs(2), async {
            tokio::join!(write_frames(&mut rx, &events, stopped, &mut deck), simulate);
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn shutdown_wakes_idle_output_and_releases_the_button_reader() {
    for close_frames in [false, true] {
        let (frames, mut rx) = watch::channel(DeckFrame::default());
        let (events, events_rx) = mpsc::unbounded_channel();
        let (reader, stopped) = oneshot::channel();
        let (flushes, mut written) = mpsc::unbounded_channel();
        let mut deck = Recorder {
            changed: vec![],
            flushes,
        };
        let mut frames = Some(frames);
        let mut events_rx = Some(events_rx);
        let simulate = async {
            assert_eq!(written.recv().await.unwrap().len(), KEY_COUNT);
            if close_frames {
                frames.take();
            } else {
                events_rx.take();
            }
        };
        timeout(Duration::from_secs(2), async {
            tokio::join!(write_frames(&mut rx, &events, stopped, &mut deck), simulate);
        })
        .await
        .unwrap();
        assert!(reader.is_closed());
    }
}
