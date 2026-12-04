use axum::http::{HeaderMap, header};
use subtle::ConstantTimeEq;

pub(crate) fn same(left: &str, right: &str) -> bool {
    !right.is_empty() && bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}
pub(crate) fn value<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}
pub(crate) fn local(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = value(headers, "host") else {
        return false;
    };
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return false;
    }
    !headers.contains_key(header::ORIGIN)
        || value(headers, "origin") == Some(format!("http://{host}").as_str())
}
pub(crate) fn cookie(headers: &HeaderMap, expected: &str) -> bool {
    value(headers, "cookie").is_some_and(|h| {
        h.split(';')
            .filter_map(|v| v.trim().strip_prefix("deckstream="))
            .any(|v| same(v, expected))
    })
}
