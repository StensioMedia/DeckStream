//! Windowsintegration. FFI hanteras endast i dessa moduler.
#![allow(unsafe_code)]
mod audio;
pub mod claude_team;
pub mod credentials;
pub mod desktop;
pub mod keyboard;
pub mod shell;
pub mod user_env;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
