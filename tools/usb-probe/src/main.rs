use deckstream_adapters::{ProbeDevice, run_probe};
use deckstream_core::KEY_PIXELS;
use elgato_streamdeck::info::Kind;
use elgato_streamdeck::{StreamDeck, StreamDeckInput, list_devices, new_hidapi};
use image::{Rgb, RgbImage};
use std::io;
use std::time::{Duration, Instant};

struct Xl(StreamDeck);

impl ProbeDevice for Xl {
    fn light_key(&self, key: u8) -> io::Result<()> {
        let image = RgbImage::from_pixel(KEY_PIXELS, KEY_PIXELS, Rgb([0, 180, 90]));
        self.0
            .set_button_image(key, image.into())
            .map_err(io::Error::other)?;
        self.0.flush().map_err(io::Error::other)
    }

    fn wait_for_key(&self, key: u8, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let event = self.0.read_input(Some(left)).map_err(io::Error::other)?;
            if let StreamDeckInput::ButtonStateChange(states) = event
                && states.get(usize::from(key)) == Some(&true)
            {
                return Ok(());
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Inget tryck på den gröna knappen",
        ))
    }

    fn clear_key(&self, key: u8) -> io::Result<()> {
        self.0.clear_button_image(key).map_err(io::Error::other)?;
        self.0.flush().map_err(io::Error::other)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = new_hidapi()?;
    let (kind, serial) = list_devices(&api)
        .into_iter()
        .find(|(kind, _)| matches!(kind, Kind::Xl | Kind::XlV2))
        .ok_or("Ingen Stream Deck XL hittades")?;
    let deck = Xl(StreamDeck::connect(&api, kind, &serial)?);
    println!("Tryck på den gröna knappen längst upp till vänster inom 30 sekunder.");
    run_probe(&deck, Duration::from_secs(30))?;
    println!("Bild skickad, rätt knapptryck mottaget och knappen släckt.");
    Ok(())
}
