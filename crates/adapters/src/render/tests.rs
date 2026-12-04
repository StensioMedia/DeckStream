use super::*;
use std::collections::BTreeSet;

fn bitmap(view: &KeyView, icon: Option<&[u8]>) -> RgbImage {
    let png = png(view, icon).unwrap();
    image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .unwrap()
        .to_rgb8()
}

#[test]
fn explicit_label_line_breaks_preserve_the_same_pixels_as_natural_wrapping() {
    let view = KeyView {
        glyph: "CC".into(),
        label: "Första andra".into(),
        style: "idle".into(),
        ..Default::default()
    };
    let expected = bitmap(&view, None);
    for label in ["Första\nandra", "Första\randra", "Första\r\nandra"] {
        let multiline = KeyView {
            label: label.into(),
            ..view.clone()
        };
        assert_eq!(bitmap(&multiline, None), expected, "{label:?}");
    }
}

#[test]
fn shared_png_renders_blank_colored_and_armed_keys_at_xl_size() {
    let black = bitmap(
        &KeyView {
            blank: true,
            ..Default::default()
        },
        None,
    );
    assert_eq!(black.dimensions(), (96, 96));
    assert!(black.pixels().all(|p| p.0 == [0, 0, 0]));
    let mut view = KeyView {
        glyph: "★".into(),
        label: "Granska".into(),
        sub: "Tre ändringar".into(),
        style: "work".into(),
        ..KeyView::default()
    };
    let normal = bitmap(&view, None);
    assert_eq!(normal.get_pixel(0, 0).0, [0, 0, 0]);
    assert_ne!(normal.get_pixel(48, 2), black.get_pixel(48, 2));
    view.selected = true;
    view.confirm = Confirm::Hold2;
    view.progress = Some(65);
    let active = bitmap(&view, None);
    assert_ne!(normal, active);
    assert!(active.pixels().map(|p| p.0).collect::<BTreeSet<_>>().len() > 8);
}

#[test]
fn icon_is_composited_with_alpha() {
    let view = KeyView {
        style: "work".into(),
        ..KeyView::default()
    };
    let mut icon = Vec::new();
    PngEncoder::new(&mut icon)
        .write_image(&[255, 0, 0, 128], 1, 1, image::ExtendedColorType::Rgba8)
        .unwrap();
    let image = bitmap(&view, Some(&icon));
    assert!(image.get_pixel(48, 10)[0] > 100);
    assert!(image.get_pixel(48, 10)[2] > 0);
}

#[test]
fn corrupt_icon_falls_back_to_glyph_with_visible_hold_badge() {
    let view = KeyView {
        glyph: "!".into(),
        label: "Starta om".into(),
        style: "err".into(),
        confirm: Confirm::Hold2,
        ..KeyView::default()
    };
    let fallback = bitmap(&view, Some(b"inte PNG"));
    assert_eq!(fallback, bitmap(&view, None));
    let normal = KeyView {
        confirm: Confirm::None,
        ..view
    };
    assert_ne!(fallback, bitmap(&normal, None));
}

#[test]
fn spacing_and_symbol_fallback_differ_from_placeholder() {
    let q = KeyView {
        glyph: "?".into(),
        style: "srv".into(),
        ..KeyView::default()
    };
    let star = KeyView {
        glyph: "★".into(),
        ..q.clone()
    };
    let long = KeyView {
        label: "a very long label over two lines".into(),
        ..star.clone()
    };
    assert_ne!(bitmap(&star, None), bitmap(&q, None));
    assert_ne!(bitmap(&long, None), bitmap(&star, None));
}

#[test]
fn built_in_pictograms_preserve_labels_and_yield_to_valid_custom_png() {
    let button = KeyView {
        glyph: "▥".into(),
        label: "Servrar".into(),
        sub: "drift".into(),
        style: "srv".into(),
        ..Default::default()
    };
    let text_only = KeyView {
        glyph: String::new(),
        ..button.clone()
    };
    let server = bitmap(&button, None);
    assert_eq!(bitmap(&button, Some(b"ogiltig")), server);
    let empty = bitmap(&text_only, None);
    assert!(
        server
            .enumerate_pixels()
            .any(|(_, y, p)| y < 35 && p.0 == palette("srv").foreground)
    );
    assert!(
        server
            .enumerate_pixels()
            .all(|(x, y, p)| y < 35 || p == empty.get_pixel(x, y))
    );
    let mut icon = Vec::new();
    PngEncoder::new(&mut icon)
        .write_image(&[255, 128, 40, 128], 1, 1, image::ExtendedColorType::Rgba8)
        .unwrap();
    assert_eq!(
        bitmap(&button, Some(&icon)),
        bitmap(&text_only, Some(&icon))
    );
}

#[test]
fn v2_terminal_keeps_its_font_glyph() {
    let mut view = KeyView {
        glyph: ">_".into(),
        style: "sys".into(),
        ..Default::default()
    };
    let active = bitmap(&view, None);
    view.style = "v2".into();
    let pending = bitmap(&view, None);
    let header = |image: &RgbImage, color: Color| {
        image
            .enumerate_pixels()
            .filter_map(|(x, y, p)| (y < 35 && p.0 == color).then_some((x, y)))
            .collect::<BTreeSet<_>>()
    };
    let icon = header(&active, palette("sys").foreground);
    let font = header(&pending, palette("v2").foreground);
    assert!(!icon.is_empty() && !font.is_empty());
    assert_ne!(icon, font);
}

#[test]
fn inactive_permissions_preserve_their_hue_at_reduced_brightness() {
    for style in ["ok", "err"] {
        let mut view = KeyView {
            style: style.into(),
            glyph: "!".into(),
            label: "Beslut".into(),
            ..Default::default()
        };
        let active = bitmap(&view, None);
        view.dimmed = true;
        let inactive = bitmap(&view, None);
        assert_ne!(active, inactive);
        assert_eq!(active.get_pixel(48, 2).0, palette(style).background);
        for (bright, dark) in active.pixels().zip(inactive.pixels()) {
            assert_eq!(
                dark.0,
                bright.0.map(|channel| (u16::from(channel) * 2 / 3) as u8)
            );
        }
    }
}
