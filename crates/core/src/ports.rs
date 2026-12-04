//! Kontrakt för extern I/O. Implementationerna ligger i adapters.
use crate::model::PsmuxConfig;
use std::{future::Future, io, time::Duration};

#[derive(Clone, Copy, Debug)]
pub struct HttpResult {
    pub status: u16,
    pub latency_ms: u64,
}

pub trait HttpClient: Send + Sync {
    fn request(
        &self,
        method: &str,
        url: &str,
        bearer: Option<&str>,
        body: Option<&str>,
        deadline: Duration,
    ) -> impl Future<Output = io::Result<HttpResult>> + Send;
}

pub trait CommandRunner: Send + Sync {
    fn run(
        &self,
        argv: &[String],
        cwd: Option<&str>,
        deadline: Duration,
    ) -> impl Future<Output = io::Result<Vec<u8>>> + Send;
}

pub trait SshClient: Send + Sync {
    fn remote(
        &self,
        alias: &str,
        command: &str,
        deadline: Duration,
    ) -> impl Future<Output = io::Result<String>> + Send;
}

pub trait KeyboardOutput: Send + Sync {
    fn text(&self, value: &str) -> io::Result<()>;
    fn hotkey(&self, keys: &[String]) -> io::Result<()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneTarget {
    pub id: String,
    pub session: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum PaneCommand<'a> {
    Focus,
    Text(&'a str),
    Key(&'a str),
}

pub trait PaneSender: Send + Sync {
    fn send(
        &self,
        config: &PsmuxConfig,
        target: &PaneTarget,
        command: PaneCommand<'_>,
    ) -> impl Future<Output = io::Result<()>> + Send;
}

pub trait DeckDevice {
    fn brightness(&mut self, level: u8) -> io::Result<()>;
    fn image(&mut self, key: u8, png: &[u8]) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
}

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> io::Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> io::Result<()>;
    fn remove(&self, name: &str) -> io::Result<()>;
    fn names(&self) -> io::Result<Vec<String>>;
}
