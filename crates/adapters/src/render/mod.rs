//! Gemensam 96×96-ritning för USB och redigerarens förhandsvisning.
mod font;
mod palette;
mod pictograms;
#[cfg(test)]
mod tests;
mod text;

use deckstream_core::{KEY_PIXELS, model::Confirm, runtime::KeyView};
use image::{
    ImageDecoder, ImageEncoder, Rgb, RgbImage,
    codecs::png::{PngDecoder, PngEncoder},
};
use palette::{Color, Palette, palette};
use std::io::{self, Cursor};

pub fn png(view: &KeyView, icon: Option<&[u8]>) -> io::Result<Vec<u8>> {
    let mut canvas = RgbImage::new(KEY_PIXELS, KEY_PIXELS);
    if !view.blank {
        let colors = palette(&view.style);
        background(&mut canvas, view, &colors);
        let displayed_icon = icon.is_some_and(|data| draw_icon(&mut canvas, data).is_ok());
        text::draw(&mut canvas, view, colors.foreground, displayed_icon)?;
        if let Some(progress) = view.progress {
            ring(&mut canvas, progress, colors.foreground);
        }
        if view.dimmed {
            for channel in canvas.iter_mut() {
                *channel = (u16::from(*channel) * 2 / 3) as u8;
            }
        }
    }
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            canvas.as_raw(),
            KEY_PIXELS,
            KEY_PIXELS,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(io::Error::other)?;
    Ok(bytes)
}

fn inside(x: i32, y: i32, inset: i32) -> bool {
    let hi = KEY_PIXELS as i32 - 1 - inset;
    if x < inset || y < inset || x > hi || y > hi {
        return false;
    }
    let r = 8 - inset;
    let dx = x - x.clamp(inset + r, hi - r);
    let dy = y - y.clamp(inset + r, hi - r);
    dx * dx + dy * dy <= r * r
}

fn background(canvas: &mut RgbImage, view: &KeyView, colors: &Palette) {
    for (x, y, pixel) in canvas.enumerate_pixels_mut() {
        let (x, y) = (x as i32, y as i32);
        if !inside(x, y, 0) {
            continue;
        }
        let mut color = if inside(x, y, 2) {
            colors.background
        } else {
            colors.border
        };
        if view.confirm != Confirm::None && !inside(x, y, 3) && ((x + y) / 5) % 2 == 0 {
            color = [248, 113, 113];
        }
        if view.blink && inside(x, y, 2) {
            color = std::array::from_fn(|i| {
                ((u16::from(color[i]) * 3 + u16::from(colors.foreground[i])) / 4) as u8
            });
        }
        if view.selected && !inside(x, y, 2) {
            color = [255, 255, 255];
        }
        *pixel = Rgb(color);
    }
}

fn draw_icon(canvas: &mut RgbImage, bytes: &[u8]) -> io::Result<()> {
    let decoder = PngDecoder::new(Cursor::new(bytes)).map_err(io::Error::other)?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Ikonen får vara högst 1024 × 1024",
        ));
    }
    let icon = image::DynamicImage::from_decoder(decoder)
        .map_err(io::Error::other)?
        .resize(36, 31, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let x0 = (KEY_PIXELS - icon.width()) / 2;
    for (x, y, src) in icon.enumerate_pixels() {
        let dst = canvas.get_pixel_mut(x + x0, y + 4);
        let alpha = u32::from(src[3]);
        for i in 0..3 {
            dst[i] = ((u32::from(src[i]) * alpha + u32::from(dst[i]) * (255 - alpha)) / 255) as u8;
        }
    }
    Ok(())
}

fn ring(canvas: &mut RgbImage, pct: u8, color: Color) {
    let arc = f32::from(pct.min(100)) * std::f32::consts::TAU / 100.0;
    for (x, y, pixel) in canvas.enumerate_pixels_mut() {
        let dx = x as f32 - 47.5;
        let dy = y as f32 - 47.5;
        let radius2 = dx * dx + dy * dy;
        let angle = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU);
        if (29.0 * 29.0..=33.0 * 33.0).contains(&radius2) && angle < arc {
            *pixel = Rgb(color);
        } else {
            for v in &mut pixel.0 {
                *v = (u16::from(*v) * 3 / 5) as u8;
            }
        }
    }
}
