//! Drivrutinsoberoende genomförande av USB-provet i fas 0.

pub mod device;
pub mod hook_probe;
mod process_start;
pub mod psmux;
pub mod render;
pub mod servers;
#[cfg(windows)]
pub mod windows;
pub mod xl;

use deckstream_core::PROBE_KEY;
use std::io;
use std::time::Duration;

/// Minsta gränssnitt som behövs för det interaktiva hårdvaruprovet.
pub trait ProbeDevice {
    fn light_key(&self, key: u8) -> io::Result<()>;
    fn wait_for_key(&self, key: u8, timeout: Duration) -> io::Result<()>;
    fn clear_key(&self, key: u8) -> io::Result<()>;
}

pub fn run_probe(device: &impl ProbeDevice, timeout: Duration) -> io::Result<()> {
    let result = device
        .light_key(PROBE_KEY)
        .and_then(|()| device.wait_for_key(PROBE_KEY, timeout));
    let cleanup = device.clear_key(PROBE_KEY);
    result.and(cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct VirtualDeck {
        calls: RefCell<Vec<(&'static str, u8)>>,
        pressed: bool,
    }

    impl ProbeDevice for VirtualDeck {
        fn light_key(&self, key: u8) -> io::Result<()> {
            self.calls.borrow_mut().push(("light", key));
            Ok(())
        }

        fn wait_for_key(&self, key: u8, _: Duration) -> io::Result<()> {
            self.calls.borrow_mut().push(("wait", key));
            if self.pressed {
                Ok(())
            } else {
                Err(io::ErrorKind::TimedOut.into())
            }
        }

        fn clear_key(&self, key: u8) -> io::Result<()> {
            self.calls.borrow_mut().push(("clear", key));
            Ok(())
        }
    }

    #[test]
    fn probe_clears_the_target_after_press_or_timeout() {
        for pressed in [true, false] {
            let device = VirtualDeck {
                calls: RefCell::new(Vec::new()),
                pressed,
            };
            let result = run_probe(&device, Duration::from_secs(30));
            assert_eq!(result.is_ok(), pressed);
            assert_eq!(
                *device.calls.borrow(),
                [("light", 0), ("wait", 0), ("clear", 0)]
            );
        }
    }
}
pub mod mcp;
