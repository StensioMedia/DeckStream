use super::Color;
use super::font::{Face, Surface};
use deckstream_core::{model::Confirm, runtime::KeyView};
use image::RgbImage;
use std::io;

pub(super) fn draw(
    image: &mut RgbImage,
    view: &KeyView,
    fg: Color,
    has_icon: bool,
) -> io::Result<()> {
    let has_icon =
        has_icon || (view.style != "v2" && super::pictograms::draw(image, &view.glyph, fg));
    let mut surface = Surface::new(image)?;
    let danger = view.confirm != Confirm::None;
    if !has_icon {
        let glyph: String = view.glyph.chars().take(5).collect();
        one_line(&mut surface, &glyph, Face::Mono, 31, 13, 3, fg);
    }
    let (label_y, label_height, sub_y) = if danger { (35, 29, 65) } else { (37, 34, 74) };
    label(&mut surface, &view.label, label_y, label_height, fg);
    let subdued = if view.style == "v2" {
        [92, 98, 108]
    } else {
        [190, 194, 201]
    };
    one_line(&mut surface, &view.sub, Face::Sub, 11, 9, sub_y, subdued);
    let badge = match view.confirm {
        Confirm::Hold => "HÅLL",
        Confirm::Hold2 => "HÅLL+2×",
        Confirm::None => "",
    };
    if !badge.is_empty() {
        one_line(
            &mut surface,
            badge,
            Face::Label,
            10,
            10,
            80,
            [248, 113, 113],
        );
    }
    Ok(())
}

fn one_line(s: &mut Surface, text: &str, face: Face, max: i32, min: i32, y: i32, color: Color) {
    let text: String = text
        .chars()
        .take(256)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.is_empty() {
        return;
    }
    for size in (min..=max).rev() {
        s.font(face, size);
        if s.width(&text) <= 86 {
            return s.center(&text, y, color);
        }
    }
    let fit = truncate(s, &text, 86);
    s.center(&fit, y, color)
}

fn truncate(s: &Surface, text: &str, max: i32) -> String {
    let mut line = text.to_owned();
    if s.width(&line) <= max {
        return line;
    }
    while line.pop().is_some() {
        if s.width(&format!("{line}…")) <= max {
            break;
        }
    }
    line.push('…');
    line
}

fn label(s: &mut Surface, text: &str, y: i32, h: i32, color: Color) {
    if text.is_empty() {
        return;
    }
    let text: String = text.chars().take(256).collect();
    for size in (9..=17).rev() {
        s.font(Face::Label, size);
        let width = s.width(&text);
        if width <= 86 && !text.contains(['\r', '\n']) {
            return s.center(&text, y + (h - size) / 2, color);
        }
        let line_h = s.line_height();
        if line_h * 2 > h || (size > 9 && !text.contains(char::is_whitespace)) {
            continue;
        }
        let (first, second) = split_label(s, &text);
        if s.width(&second) <= 86 || size == 9 {
            s.center(&first, y + (h - line_h * 2) / 2, color);
            return s.center(
                &truncate(s, &second, 86),
                y + (h - line_h * 2) / 2 + line_h,
                color,
            );
        }
    }
    one_line(s, &text, Face::Label, 9, 9, y, color)
}

fn split_label(s: &Surface, text: &str) -> (String, String) {
    let mut end = 0;
    let mut space = None;
    for (idx, c) in text.char_indices() {
        if c == '\n' || c == '\r' {
            end = idx;
            space = Some(idx);
            break;
        }
        let next = idx + c.len_utf8();
        if s.width(&text[..next]) > 86 {
            break;
        }
        if c.is_whitespace() && idx > 0 {
            space = Some(idx);
        }
        end = next;
    }
    let at = space.unwrap_or(end);
    (
        text[..at].trim_end().into(),
        text[at..].trim_start().replace(['\r', '\n'], " "),
    )
}
