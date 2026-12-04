//! Autentiserad lokal HTTP-yta för DeckStream.
mod auth;
pub mod mcp;
mod routes;
pub use routes::{Backend, ConfigReply, Endpoint, HookSource, HttpReply, make_router};
pub use routes::{make_router_with_login, make_router_with_mcp};

pub async fn serve(listener: tokio::net::TcpListener, router: axum::Router) -> std::io::Result<()> {
    axum::serve(listener, router).await
}

pub async fn serve_until(
    listener: tokio::net::TcpListener,
    router: axum::Router,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(stop)
        .await
}
