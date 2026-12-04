//! Äger lyssnaren så att en ändrad port kan kontrolleras före sparning och bytas i drift.
use crate::{secrets::token, service::Service};
use std::{
    io,
    net::Ipv4Addr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU16, Ordering},
    },
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

pub struct HttpHost {
    port: AtomicU16,
    hook: String,
    login: Arc<Mutex<Option<String>>>,
    cookie: String,
    rebind: mpsc::UnboundedSender<TcpListener>,
}
impl HttpHost {
    pub fn new(
        port: u16,
        hook: String,
    ) -> io::Result<(Self, mpsc::UnboundedReceiver<TcpListener>)> {
        let (rebind, rx) = mpsc::unbounded_channel();
        Ok((
            Self {
                port: AtomicU16::new(port),
                hook,
                login: Arc::new(Mutex::new(None)),
                cookie: token()?,
                rebind,
            },
            rx,
        ))
    }
    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Acquire)
    }
    pub fn url(&self) -> io::Result<String> {
        let token = token()?;
        let url = format!("http://127.0.0.1:{}/ui?t={token}", self.port());
        *self
            .login
            .lock()
            .map_err(|_| io::Error::other("Redigerarens inloggning är låst"))? = Some(token);
        Ok(url)
    }
    pub async fn prepare(old: u16, new: u16) -> io::Result<Option<TcpListener>> {
        if old == new {
            return Ok(None);
        }
        TcpListener::bind((Ipv4Addr::LOCALHOST, new))
            .await
            .map(Some)
    }
    pub fn switch(&self, listener: TcpListener) -> io::Result<()> {
        let port = listener.local_addr()?.port();
        self.rebind
            .send(listener)
            .map_err(|_| io::Error::other("Webbservern har stängts"))?;
        self.port.store(port, Ordering::Release);
        Ok(())
    }
}
pub fn run(
    svc: Service,
    first: TcpListener,
    mut changes: mpsc::UnboundedReceiver<TcpListener>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut socket = first;
        loop {
            let Ok(addr) = socket.local_addr() else {
                return;
            };
            let h = &svc.http;
            let mcp_token = match svc.secrets.mcp_token() {
                Ok(token) => token,
                Err(_) => {
                    tracing::warn!(
                        "MCP är otillgängligt: Windows Credential Manager kunde inte läsas."
                    );
                    String::new()
                }
            };
            let router = deckstream_server::make_router_with_login(
                Arc::new(svc.clone()),
                addr.port(),
                h.hook.clone(),
                h.login.clone(),
                h.cookie.clone(),
                mcp_token,
            );
            let (stop, stopping) = oneshot::channel();
            tokio::spawn(async move {
                if let Err(e) = deckstream_server::serve_until(socket, router, async {
                    let _ = stopping.await;
                })
                .await
                {
                    tracing::error!("Webbserver: {e}")
                }
            });
            let replacement = changes.recv().await;
            let _ = stop.send(());
            let Some(next) = replacement else { return };
            socket = next;
        }
    })
}
