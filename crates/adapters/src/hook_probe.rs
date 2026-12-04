//! Kommandokrokens transport till DeckStreams lokala HTTP-mottagare.
mod deadline;
mod response;
#[cfg(test)]
mod tests;

use deadline::DeadlineStream;
use serde_json::Value;
use std::io::{self, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

const LIMIT: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(2);
pub const EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Notification",
    "Elicitation",
    "PermissionRequest",
    "Stop",
    "SessionEnd",
];

pub fn send_session_start(port: u16, token: &str, pane: &str, input: impl Read) -> io::Result<()> {
    let mut response = post(port, token, pane, "SessionStart", input, None)?;
    response::success(&mut response)
}

pub fn send_event(
    port: u16,
    token: &str,
    pane: &str,
    event: &str,
    input: impl Read,
) -> io::Result<Value> {
    let mut reader = post(port, token, pane, event, input, None)?;
    response::json(&mut reader)
}

pub fn send_event_with_role(
    port: u16,
    token: &str,
    pane: &str,
    event: &str,
    input: impl Read,
    teammate: Option<bool>,
) -> io::Result<Value> {
    let role = match teammate {
        Some(true) => "teammate",
        Some(false) => "leader",
        None => "unknown",
    };
    let mut reader = post(port, token, pane, event, input, Some(role))?;
    response::json(&mut reader)
}

fn valid_header(value: &str) -> bool {
    value.len() <= 8192 && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

fn post(
    port: u16,
    token: &str,
    pane: &str,
    event: &str,
    input: impl Read,
    role: Option<&'static str>,
) -> io::Result<BufReader<DeadlineStream>> {
    if !EVENTS.contains(&event) || token.is_empty() || !valid_header(token) || !valid_header(pane) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Ogiltig hook eller header",
        ));
    }
    let mut body = Vec::new();
    input.take((LIMIT + 1) as u64).read_to_end(&mut body)?;
    if body.is_empty() || body.len() > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Ogiltig storlek på hook",
        ));
    }
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = if event == "PermissionRequest" {
        Duration::from_secs(115)
    } else {
        TIMEOUT
    };
    let mut stream = DeadlineStream::connect(address, TIMEOUT, timeout)?;
    let mut headers = format!(
        "POST /hooks/claude/{event} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nX-DeckStream-Pane: {pane}\r\n"
    );
    if let Some(role) = role {
        headers.push_str(&format!("X-DeckStream-Session-Role: {role}\r\n"));
    }
    if let Ok(name) = std::env::var("PSMUX_SESSION")
        && !name.is_empty()
        && valid_header(&name)
    {
        headers.push_str(&format!("X-DeckStream-Psmux-Session: {name}\r\n"));
    }
    headers.push_str(&format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    stream.write_all(headers.as_bytes())?;
    stream.write_all(&body)?;
    Ok(BufReader::new(stream))
}
