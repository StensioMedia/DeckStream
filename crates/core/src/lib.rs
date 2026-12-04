//! Hårdvaruoberoende egenskaper för Stream Deck XL.
pub mod model;
pub mod ports;
pub mod runtime;

pub const KEY_COUNT: usize = 32;
pub const KEY_PIXELS: u32 = 96;

/// Knappen som ska lysa och tryckas under hårdvaruprovet.
pub const PROBE_KEY: u8 = 0;
