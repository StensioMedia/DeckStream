pub(super) type Color = [u8; 3];

pub(super) struct Palette {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
}

fn rgb(value: u32) -> Color {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

pub(super) fn palette(style: &str) -> Palette {
    let (background, foreground, border) = match style {
        "ok" => (0x0f3320, 0x4ade80, 0x1f6b40),
        "work" => (0x0e2a4a, 0x60a5fa, 0x1e4f86),
        "wait" => (0x3d2e05, 0xfbbf24, 0x7a5a0a),
        "ask" => (0x2e1a4a, 0xc084fc, 0x5b3592),
        "err" => (0x3f1111, 0xf87171, 0x7f1d1d),
        "claude" => (0x3a1f12, 0xf0915c, 0x6e3a20),
        "codex" => (0x202653, 0xb6c4ff, 0x5266ae),
        "brain" => (0x2a1a40, 0xa78bfa, 0x4c3478),
        "srv" => (0x0c3131, 0x2dd4bf, 0x17605c),
        "git" => (0x3e2031, 0xffa7c5, 0x83435f),
        "skript" => (0x36300a, 0xfacc15, 0x6b5e12),
        "sys" => (0x1a2433, 0x93c5fd, 0x2f4562),
        "nav" => (0x111317, 0xe5e7eb, 0x3a3f48),
        "v2" => (0x141619, 0x4b5058, 0x22262c),
        _ => (0x1c1f25, 0x9ca3af, 0x2c313a),
    };
    Palette {
        background: rgb(background),
        foreground: rgb(foreground),
        border: rgb(border),
    }
}
