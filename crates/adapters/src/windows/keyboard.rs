use deckstream_core::ports::KeyboardOutput;
use std::{io, mem};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

fn input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
fn inject(events: &[INPUT]) -> usize {
    // SAFETY: events innehåller initierade INPUT-strukturer och lever genom hela SendInput.
    unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            mem::size_of::<INPUT>() as i32,
        ) as usize
    }
}
fn incomplete() -> io::Error {
    io::Error::other("SendInput kunde inte skicka alla tangenter")
}
pub fn text(s: &str) -> io::Result<()> {
    for block in s.encode_utf16().collect::<Vec<_>>().chunks(128) {
        let events = block
            .iter()
            .flat_map(|&u| {
                [
                    input(0, u, KEYEVENTF_UNICODE),
                    input(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                ]
            })
            .collect::<Vec<_>>();
        if inject(&events) != events.len() {
            return Err(incomplete());
        }
    }
    Ok(())
}
fn code(key: &str) -> io::Result<u16> {
    let k = key.to_ascii_lowercase();
    let key = match k.as_str() {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" => VK_LWIN,
        "esc" | "escape" => VK_ESCAPE,
        "return" | "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "space" => VK_SPACE,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "backspace" => VK_BACK,
        "delete" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "volumedown" => VK_VOLUME_DOWN,
        "volumeup" => VK_VOLUME_UP,
        "volumemute" => VK_VOLUME_MUTE,
        "mediaplaypause" => VK_MEDIA_PLAY_PAUSE,
        _ if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
            u16::from(k.as_bytes()[0].to_ascii_uppercase())
        }
        _ => {
            let n = k
                .strip_prefix('f')
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|v| (1..=24).contains(v))
                .ok_or_else(|| io::Error::other(format!("Okänd tangent {key}")))?;
            VK_F1 + n - 1
        }
    };
    Ok(key)
}
pub fn hotkey(keys: &[String]) -> io::Result<()> {
    if let [key] = keys
        && let Some(result) = super::audio::hotkey(key)
    {
        return result;
    }
    let codes = keys
        .iter()
        .map(|k| code(k))
        .collect::<io::Result<Vec<_>>>()?;
    send_shortcut(&codes, inject)
}

fn send_shortcut(codes: &[u16], mut submit: impl FnMut(&[INPUT]) -> usize) -> io::Result<()> {
    if codes.is_empty() {
        return Ok(());
    }
    let events = codes
        .iter()
        .map(|&k| input(k, 0, 0))
        .chain(codes.iter().rev().map(|&k| input(k, 0, KEYEVENTF_KEYUP)))
        .collect::<Vec<_>>();
    let sent = submit(&events);
    if sent == events.len() {
        return Ok(());
    }
    // Nedtryckningarna följs av uppsläpp i omvänd ordning. Släpp de som återstår.
    let held = sent.min(events.len().saturating_sub(sent));
    let mut release = &events[events.len() - held..];
    while !release.is_empty() {
        let released = submit(release).min(release.len());
        if released == 0 {
            break;
        }
        release = &release[released..];
    }
    Err(incomplete())
}

pub struct WindowsKeyboard;

impl KeyboardOutput for WindowsKeyboard {
    fn text(&self, value: &str) -> io::Result<()> {
        text(value)
    }

    fn hotkey(&self, keys: &[String]) -> io::Result<()> {
        hotkey(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_shortcut_releases_only_the_keys_that_are_still_down() {
        let keys = [VK_CONTROL, VK_SHIFT, u16::from(b'R')];
        for (accepted, held) in [
            (0, vec![]),
            (1, vec![VK_CONTROL]),
            (2, vec![VK_SHIFT, VK_CONTROL]),
            (4, vec![VK_SHIFT, VK_CONTROL]),
            (5, vec![VK_CONTROL]),
        ] {
            let mut first = true;
            let mut released = Vec::new();
            let result = send_shortcut(&keys, |batch| {
                if first {
                    first = false;
                    return accepted;
                }
                // SAFETY: send_shortcut skapar endast INPUT_KEYBOARD med aktiv ki-medlem.
                let key = unsafe { batch[0].Anonymous.ki };
                assert_eq!(key.dwFlags, KEYEVENTF_KEYUP);
                released.push(key.wVk);
                1
            });
            assert!(result.is_err());
            assert_eq!(released, held);
        }
    }
}
