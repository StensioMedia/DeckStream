use super::{HttpResult, invalid};
use reqwest::{
    Client, Method,
    header::{ACCEPT, CONTENT_TYPE},
};
use std::{
    io,
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;

#[cfg(test)]
#[path = "http/tests.rs"]
mod tests;

pub(super) async fn send(
    cache: &OnceCell<Client>,
    method: &str,
    url: &str,
    bearer: Option<&str>,
    body: Option<&str>,
    deadline: Duration,
) -> io::Result<HttpResult> {
    validate(method, url, bearer, body)?;
    let start = Instant::now();
    let operation = async {
        let client = cache.get_or_try_init(build_client).await?;
        let method =
            Method::from_bytes(method.as_bytes()).map_err(|_| invalid("Ogiltig HTTP-metod"))?;
        let mut request = client.request(method, url).header(ACCEPT, "*/*");
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(body.to_owned());
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| io::Error::other("HTTP-anropet misslyckades"))?;
        let status = response.status().as_u16();
        if !(100..=599).contains(&status) {
            return Err(io::Error::other("Ogiltig HTTP-status"));
        }
        // Drain each chunk, including error responses, without retaining the body.
        while response
            .chunk()
            .await
            .map_err(|_| io::Error::other("HTTP-svaret kunde inte läsas"))?
            .is_some()
        {}
        Ok(HttpResult {
            status,
            latency_ms: start.elapsed().as_millis().try_into().unwrap_or(u64::MAX),
        })
    };
    tokio::time::timeout(deadline, operation)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Tidsgränsen passerades"))?
}

async fn build_client() -> io::Result<Client> {
    tokio::task::spawn_blocking(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .pool_max_idle_per_host(1)
            .build()
            .map_err(|_| io::Error::other("HTTP-klienten kunde inte startas"))
    })
    .await
    .map_err(|_| io::Error::other("HTTP-klienten kunde inte startas"))?
}

fn validate(method: &str, url: &str, bearer: Option<&str>, body: Option<&str>) -> io::Result<()> {
    if !matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) || !url.starts_with("http://") && !url.starts_with("https://")
        || url.chars().any(char::is_control)
    {
        return Err(invalid("Ogiltig HTTP-metod eller URL"));
    }
    if bearer.is_some_and(|s| s.is_empty() || !s.bytes().all(|b| (33..=126).contains(&b))) {
        return Err(invalid("Ogiltig HTTP-token"));
    }
    if body.is_some_and(|s| s.contains('\0') || s.len() > 1024 * 1024) {
        return Err(invalid("Ogiltig storlek eller NUL i HTTP-innehåll"));
    }
    if method == "HEAD" && body.is_some() {
        // The previous curl --head + data-raw path rejected this before sending.
        return Err(invalid("HEAD kan inte ha HTTP-innehåll"));
    }
    Ok(())
}
