use super::LIMIT;
use serde_json::Value;
use std::io::{self, BufRead, Read};

const HEADER_LIMIT: usize = 32 * 1024;
const LINE_LIMIT: usize = 8192;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Ogiltigt HTTP-svar från hookmottagaren",
    )
}

fn line(reader: &mut impl BufRead, budget: &mut usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    let size = reader
        .take((*budget).min(LINE_LIMIT) as u64)
        .read_until(b'\n', &mut bytes)?;
    *budget -= size;
    if !bytes.ends_with(b"\r\n") {
        return Err(invalid());
    }
    bytes.truncate(size - 2);
    String::from_utf8(bytes).map_err(|_| invalid())
}

pub(super) fn success(reader: &mut impl BufRead) -> io::Result<()> {
    let mut budget = LINE_LIMIT;
    let status = line(reader, &mut budget)?;
    let mut parts = status.split_ascii_whitespace();
    let version = parts.next();
    let code = parts
        .next()
        .filter(|v| v.len() == 3)
        .and_then(|v| v.parse::<u16>().ok());
    if !matches!(version, Some("HTTP/1.0" | "HTTP/1.1")) {
        return Err(invalid());
    }
    if code == Some(401) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Hook-token avvisades",
        ));
    }
    if matches!(code, Some(200..=299)) {
        Ok(())
    } else {
        Err(io::Error::other("Hookmottagaren bekräftade inte eventet"))
    }
}

pub(super) fn json(reader: &mut impl BufRead) -> io::Result<Value> {
    success(reader)?;
    let mut body = Vec::new();
    match framing(reader)? {
        Framing::Length(size) => append(reader, &mut body, size)?,
        Framing::Chunks => chunks(reader, &mut body)?,
        Framing::Close => {
            reader.take((LIMIT + 1) as u64).read_to_end(&mut body)?;
            if body.len() > LIMIT {
                return Err(invalid());
            }
        }
    }
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    Ok(value)
}

enum Framing {
    Length(usize),
    Chunks,
    Close,
}

fn framing(reader: &mut impl BufRead) -> io::Result<Framing> {
    let mut mode = Framing::Close;
    let mut budget = HEADER_LIMIT;
    loop {
        let header = line(reader, &mut budget)?;
        if header.is_empty() {
            return Ok(mode);
        }
        let (name, value) = field(&header)?;
        if name.eq_ignore_ascii_case("Content-Length") {
            if !matches!(mode, Framing::Close) || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            mode = Framing::Length(value.parse().map_err(|_| invalid())?);
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            if !matches!(mode, Framing::Close) || !value.eq_ignore_ascii_case("chunked") {
                return Err(invalid());
            }
            mode = Framing::Chunks;
        }
    }
}

fn field(header: &str) -> io::Result<(&str, &str)> {
    let (name, value) = header.split_once(':').ok_or_else(invalid)?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(invalid());
    }
    Ok((name, value.trim_matches([' ', '\t'])))
}

fn append(reader: &mut impl Read, body: &mut Vec<u8>, size: usize) -> io::Result<()> {
    let old = body.len();
    let end = old
        .checked_add(size)
        .filter(|&n| n <= LIMIT)
        .ok_or_else(invalid)?;
    body.resize(end, 0);
    reader.read_exact(&mut body[old..])
}

fn chunks(reader: &mut impl BufRead, body: &mut Vec<u8>) -> io::Result<()> {
    loop {
        let mut budget = LINE_LIMIT;
        let header = line(reader, &mut budget)?;
        let size = header.split(';').next().ok_or_else(invalid)?;
        if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let size = usize::from_str_radix(size, 16).map_err(|_| invalid())?;
        if size == 0 {
            return trailers(reader);
        }
        append(reader, body, size)?;
        let mut end = [0; 2];
        reader.read_exact(&mut end)?;
        if end != *b"\r\n" {
            return Err(invalid());
        }
    }
}

fn trailers(reader: &mut impl BufRead) -> io::Result<()> {
    let mut budget = HEADER_LIMIT;
    loop {
        let header = line(reader, &mut budget)?;
        if header.is_empty() {
            return Ok(());
        }
        let (name, _) = field(&header)?;
        if name.eq_ignore_ascii_case("Content-Length")
            || name.eq_ignore_ascii_case("Transfer-Encoding")
        {
            return Err(invalid());
        }
    }
}
