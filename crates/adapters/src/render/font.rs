//! Textmätning och blandning av glyftäckning med samma font och kerning.
use super::Color;
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use image::RgbImage;
use std::{io, sync::OnceLock};

#[derive(Clone, Copy)]
pub(super) enum Face {
    Mono,
    Label,
    Sub,
}

struct Fonts {
    mono: FontArc,
    label: FontArc,
    sub: FontArc,
}

fn fonts() -> io::Result<&'static Fonts> {
    static FONTS: OnceLock<Result<Fonts, ab_glyph::InvalidFont>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            Ok(Fonts {
                mono: FontArc::try_from_slice(include_bytes!(
                    "../../../../assets/fonts/JetBrainsMono-Bold.ttf"
                ))?,
                label: FontArc::try_from_slice(include_bytes!(
                    "../../../../assets/fonts/Inter-Bold.ttf"
                ))?,
                sub: FontArc::try_from_slice(include_bytes!(
                    "../../../../assets/fonts/Inter-SemiBold.ttf"
                ))?,
            })
        })
        .as_ref()
        .map_err(|_| io::Error::other("Ogiltigt inbäddat typsnitt"))
}

pub(super) struct Surface<'a> {
    image: &'a mut RgbImage,
    fonts: &'static Fonts,
    face: Face,
    size: PxScale,
}

impl<'a> Surface<'a> {
    pub(super) fn new(image: &'a mut RgbImage) -> io::Result<Self> {
        Ok(Self {
            image,
            fonts: fonts()?,
            face: Face::Label,
            size: 16.0.into(),
        })
    }

    pub(super) fn font(&mut self, face: Face, size: i32) {
        self.face = face;
        self.size = (size as f32).into();
    }

    fn current(&self, text: &str) -> &'static FontArc {
        let primary = match self.face {
            Face::Mono => &self.fonts.mono,
            Face::Label => &self.fonts.label,
            Face::Sub => &self.fonts.sub,
        };
        if text.chars().all(|c| primary.glyph_id(c).0 != 0) {
            return primary;
        }
        if text.chars().all(|c| self.fonts.label.glyph_id(c).0 != 0) {
            return &self.fonts.label;
        }
        system_symbols()
            .filter(|font| text.chars().all(|c| font.glyph_id(c).0 != 0))
            .unwrap_or(primary)
    }

    pub(super) fn width(&self, text: &str) -> i32 {
        let font = self.current(text).as_scaled(self.size);
        let mut last = None;
        let mut width = 0.0;
        for c in text.chars() {
            let id = glyph(&font, c);
            if let Some(prev) = last {
                width += font.kern(prev, id);
            }
            width += font.h_advance(id);
            last = Some(id);
        }
        width.ceil() as i32
    }

    pub(super) fn line_height(&self) -> i32 {
        self.size.y.ceil() as i32
    }

    pub(super) fn center(&mut self, text: &str, y: i32, color: Color) {
        let font = self.current(text).as_scaled(self.size);
        let mut x = (96 - self.width(text)) as f32 / 2.0;
        let baseline = y as f32 + font.ascent();
        let mut last = None;
        for c in text.chars() {
            let id = glyph(&font, c);
            if let Some(prev) = last {
                x += font.kern(prev, id);
            }
            if let Some(outline) =
                font.outline_glyph(id.with_scale_and_position(self.size, point(x, baseline)))
            {
                let min = outline.px_bounds().min;
                outline.draw(|gx, gy, coverage| {
                    let (px, py) = (min.x as i32 + gx as i32, min.y as i32 + gy as i32);
                    if let Some(dst) = self.image.get_pixel_mut_checked(px as u32, py as u32) {
                        for (v, fg) in dst.0.iter_mut().zip(color) {
                            *v = (f32::from(*v) * (1.0 - coverage) + f32::from(fg) * coverage)
                                .round() as u8;
                        }
                    }
                });
            }
            x += font.h_advance(id);
            last = Some(id);
        }
    }
}

fn glyph<F: Font>(font: &impl ScaleFont<F>, c: char) -> ab_glyph::GlyphId {
    let id = font.glyph_id(c);
    if id.0 == 0 { font.glyph_id('?') } else { id }
}

/// Reserv för symboler som saknas i båda inbäddade familjerna, exempelvis strömknappen.
fn system_symbols() -> Option<&'static FontArc> {
    static SYMBOLS: OnceLock<Option<FontArc>> = OnceLock::new();
    SYMBOLS
        .get_or_init(|| {
            let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot")?);
            let bytes = std::fs::read(windows.join("Fonts/seguisym.ttf")).ok()?;
            FontArc::try_from_vec(bytes).ok()
        })
        .as_ref()
}
