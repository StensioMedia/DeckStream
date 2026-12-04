use crate::auth::{cookie, local, same, value};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

pub type HttpReply = Result<Value, String>;
pub type ConfigReply<'a> = Pin<Box<dyn Future<Output = HttpReply> + Send + 'a>>;
#[derive(Clone, Copy)]
pub enum Endpoint {
    Editor,
    Hook,
    Mcp,
}
#[derive(Default)]
pub struct HookSource {
    pub pane: Option<String>,
    pub session: Option<String>,
}
pub trait Backend: Send + Sync + 'static {
    fn call<'a>(
        &'a self,
        endpoint: Endpoint,
        op: String,
        input: Value,
        source: HookSource,
    ) -> ConfigReply<'a>;
}

#[derive(Clone)]
struct Web {
    backend: Arc<dyn Backend>,
    port: u16,
    hook: String,
    login: Arc<Mutex<Option<String>>>,
    session: String,
}
pub fn make_router(
    backend: Arc<dyn Backend>,
    port: u16,
    hook: String,
    login: String,
    session: String,
) -> Router {
    make_router_with_mcp(backend, port, hook, login, session, String::new())
}

pub fn make_router_with_mcp(
    backend: Arc<dyn Backend>,
    port: u16,
    hook: String,
    login: String,
    session: String,
    mcp_token: String,
) -> Router {
    make_router_with_login(
        backend,
        port,
        hook,
        Arc::new(Mutex::new(Some(login))),
        session,
        mcp_token,
    )
}

pub fn make_router_with_login(
    backend: Arc<dyn Backend>,
    port: u16,
    hook: String,
    login: Arc<Mutex<Option<String>>>,
    session: String,
    mcp_token: String,
) -> Router {
    let mcp = crate::mcp::router(backend.clone(), port, mcp_token);
    Router::new()
        .route("/ui", get(ui))
        .route("/ui/editor.js", get(asset))
        .route("/ui/editor.css", get(asset))
        .route("/api/{op}", post(api))
        .route("/hooks/claude/{op}", post(handle_hook))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .with_state(Web {
            backend,
            port,
            hook,
            login,
            session,
        })
        .merge(mcp)
}

async fn ui(
    State(w): State<Web>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !local(&headers, w.port) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(token) = q.get("t") {
        let Ok(mut login) = w.login.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if login
            .as_deref()
            .is_none_or(|expected| !same(token, expected))
        {
            return (
                StatusCode::UNAUTHORIZED,
                "Öppna redigeraren från DeckStream.",
            )
                .into_response();
        }
        *login = None;
        return (
            StatusCode::SEE_OTHER,
            [
                (header::LOCATION, "/ui".to_owned()),
                (
                    header::SET_COOKIE,
                    format!(
                        "deckstream={}; Path=/; HttpOnly; SameSite=Strict",
                        w.session
                    ),
                ),
                (header::CACHE_CONTROL, "no-store".into()),
                (header::REFERRER_POLICY, "no-referrer".into()),
            ],
        )
            .into_response();
    }
    if !cookie(&headers, &w.session) {
        return (
            StatusCode::UNAUTHORIZED,
            "Öppna redigeraren från DeckStream.",
        )
            .into_response();
    }
    ([(header::CACHE_CONTROL,"no-store"),(header::CONTENT_SECURITY_POLICY,"default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),(header::REFERRER_POLICY,"no-referrer")],Html(include_str!("../../../web/index.html"))).into_response()
}

async fn asset(State(w): State<Web>, headers: HeaderMap, uri: axum::http::Uri) -> Response {
    if !local(&headers, w.port) || !cookie(&headers, &w.session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (kind, data) = if uri.path().ends_with(".css") {
        ("text/css", include_str!("../../../web/editor.css"))
    } else {
        (
            "text/javascript",
            concat!(
                include_str!("../../../web/editor.js"),
                "\n",
                include_str!("../../../web/button-editor.js"),
                "\n",
                include_str!("../../../web/settings.js"),
                "\n",
                include_str!("../../../web/mcp-settings.js")
            ),
        )
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        data,
    )
        .into_response()
}

async fn api(
    State(w): State<Web>,
    Path(op): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !local(&headers, w.port)
        || !cookie(&headers, &w.session)
        || value(&headers, "x-deckstream") != Some("1")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    dispatch(&w, Endpoint::Editor, op, body, HookSource::default(), None).await
}

async fn handle_hook(
    State(w): State<Web>,
    Path(op): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !local(&headers, w.port)
        || !value(&headers, "authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some_and(|v| same(v, &w.hook))
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let pane = value(&headers, "x-deckstream-pane").map(str::to_owned);
    let session = value(&headers, "x-deckstream-psmux-session").map(str::to_owned);
    let role = value(&headers, "x-deckstream-session-role");
    dispatch(
        &w,
        Endpoint::Hook,
        op,
        body,
        HookSource { pane, session },
        role,
    )
    .await
}

async fn dispatch(
    w: &Web,
    kind: Endpoint,
    op: String,
    body: Bytes,
    pane: HookSource,
    role: Option<&str>,
) -> Response {
    let Ok(mut input) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "Ogiltig JSON").into_response();
    };
    if matches!(kind, Endpoint::Hook)
        && let Some(fields) = input.as_object_mut()
    {
        fields.remove("_deckstream_teammate");
        if let Some(role) = role {
            fields.insert(
                "_deckstream_teammate".into(),
                match role {
                    "leader" => Value::Bool(false),
                    "teammate" => Value::Bool(true),
                    _ => Value::Null,
                },
            );
        }
    }
    match w.backend.call(kind, op, input, pane).await {
        Ok(value) => ([(header::CACHE_CONTROL, "no-store")], axum::Json(value)).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, axum::Json(json!({"error":e}))).into_response(),
    }
}
