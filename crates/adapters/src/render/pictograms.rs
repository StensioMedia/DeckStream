//! De inbyggda symbolernas linjer rasteriseras en gång per glyf och färgas per knapp.
mod symbols;

use super::Color;
use image::RgbImage;
use std::sync::OnceLock;

const SIZE: usize = 30;
const SCALE: f32 = SIZE as f32 / 24.0;
type Mask = [u8; SIZE * SIZE];
type Point = (u8, u8);

enum Stroke {
    Path(&'static [Point]),
    Circle(Point, u8),
    Dot(Point),
}

struct Symbol {
    glyph: &'static str,
    strokes: &'static [Stroke],
    mask: OnceLock<Mask>,
}

impl Symbol {
    const fn new(glyph: &'static str, strokes: &'static [Stroke]) -> Self {
        Self {
            glyph,
            strokes,
            mask: OnceLock::new(),
        }
    }

    fn rasterize(&self) -> Mask {
        std::array::from_fn(|i| {
            let x = ((i % SIZE) as f32 + 0.5) / SCALE;
            let y = ((i / SIZE) as f32 + 0.5) / SCALE;
            let distance = self
                .strokes
                .iter()
                .map(|stroke| stroke.distance(x, y))
                .fold(f32::INFINITY, f32::min);
            // Linjebredden är två enheter i originalets 24 × 24-rutnät.
            let coverage = (0.5 + (1.0 - distance) * SCALE).clamp(0.0, 1.0);
            (coverage * 255.0).round() as u8
        })
    }
}

impl Stroke {
    fn distance(&self, x: f32, y: f32) -> f32 {
        match self {
            Self::Circle((cx, cy), radius) => {
                ((x - f32::from(*cx)).hypot(y - f32::from(*cy)) - f32::from(*radius)).abs()
            }
            Self::Dot((cx, cy)) => (x - f32::from(*cx)).hypot(y - f32::from(*cy)),
            Self::Path(points) => points
                .windows(2)
                .map(|pair| segment_distance(x, y, pair[0], pair[1]))
                .fold(f32::INFINITY, f32::min),
        }
    }
}

fn segment_distance(x: f32, y: f32, start: Point, end: Point) -> f32 {
    let (sx, sy) = (f32::from(start.0), f32::from(start.1));
    let dx = f32::from(end.0) - sx;
    let dy = f32::from(end.1) - sy;
    let along = ((x - sx) * dx + (y - sy) * dy) / (dx * dx + dy * dy);
    let t = along.clamp(0.0, 1.0);
    (x - sx - t * dx).hypot(y - sy - t * dy)
}

pub(super) fn draw(canvas: &mut RgbImage, glyph: &str, color: Color) -> bool {
    let glyph = glyph.trim_end_matches('\u{fe0f}');
    let Some(symbol) = symbols::SYMBOLS.iter().find(|s| s.glyph == glyph) else {
        return false;
    };
    let mask = symbol.mask.get_or_init(|| symbol.rasterize());
    let left = (canvas.width() - SIZE as u32) / 2;
    for (i, &coverage) in mask.iter().enumerate().filter(|(_, a)| **a > 0) {
        let x = left + (i % SIZE) as u32;
        let y = 4 + (i / SIZE) as u32;
        let pixel = canvas.get_pixel_mut(x, y);
        let alpha = u32::from(coverage);
        for (channel, &target) in pixel.0.iter_mut().zip(&color) {
            *channel = ((u32::from(*channel) * (255 - alpha) + u32::from(target) * alpha + 127)
                / 255) as u8;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_declared_symbol_has_a_distinct_sharp_antialiased_mask() {
        let mut masks = BTreeSet::new();
        for entry in &symbols::SYMBOLS {
            let mask = entry.rasterize();
            assert!(mask.contains(&255) && mask.contains(&0), "{}", entry.glyph);
            assert!(mask.iter().any(|a| (1..255).contains(a)));
            assert!(masks.insert(mask), "Duplicerad symbol {}", entry.glyph);
        }
        let mut canvas = RgbImage::new(96, 96);
        assert!(!draw(&mut canvas, "CPU", [1, 2, 3]));
        assert!(!draw(&mut canvas, "⌘", [1, 2, 3]));
        assert!(draw(&mut canvas, "GIT", [1, 2, 3]));
        assert!(draw(&mut canvas, "⚙️", [1, 2, 3]));
    }
}
