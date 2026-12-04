use super::metrics::state;
use super::{HttpResult, Metrics, ServerIo};
use deckstream_core::model::{Config, Layout, Tile};
use deckstream_core::ports::{CommandRunner, HttpClient, SshClient};
use deckstream_core::runtime::{Level, TileState};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq)]
enum Source {
    Http(String),
    Metrics(String),
    Cmd(String),
}

enum Sample {
    Http(HttpResult),
    Metrics(Metrics),
    Cmd(String),
}

impl Source {
    fn deadline(&self, config: &Config) -> Duration {
        let seconds = match self {
            Self::Http(_) => 10,
            Self::Metrics(_) => config.ssh.timeout_s,
            Self::Cmd(id) => config.commands.get(id).map_or(1, |cmd| cmd.timeout_s),
        };
        Duration::from_secs(seconds)
    }

    async fn poll(
        &self,
        config: &Config,
        io: &(impl HttpClient + CommandRunner + SshClient),
    ) -> io::Result<Sample> {
        let limit = self.deadline(config);
        tokio::time::timeout(limit, self.sample(config, io, limit))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Tidsgränsen passerades"))?
    }

    fn from_tile(tile: &Tile) -> Option<Self> {
        match tile {
            Tile::Http { server, .. } => Some(Self::Http(server.clone())),
            Tile::SshMetrics { server, .. } => Some(Self::Metrics(server.clone())),
            Tile::Cmd { id } => Some(Self::Cmd(id.clone())),
            _ => None,
        }
    }

    fn period(&self, config: &Config) -> Duration {
        let secs = match self {
            Self::Http(_) => config.poll_s.http,
            Self::Metrics(_) => config.poll_s.ssh_metrics,
            Self::Cmd(_) => config.poll_s.cmd,
        };
        Duration::from_secs(secs.max(1))
    }

    async fn sample(
        &self,
        config: &Config,
        io: &(impl HttpClient + CommandRunner + SshClient),
        deadline: Duration,
    ) -> io::Result<Sample> {
        let server = |id: &String| {
            config
                .servers
                .get(id)
                .ok_or_else(|| io::Error::other("Server saknas"))
        };
        match self {
            Self::Http(id) => io
                .request("GET", &server(id)?.url, None, None, deadline)
                .await
                .map(Sample::Http),
            Self::Metrics(id) => io
                .remote(&server(id)?.ssh_alias, "metrics", deadline)
                .await
                .and_then(|json| Metrics::parse(&json))
                .map(Sample::Metrics),
            Self::Cmd(id) => {
                let cmd = config
                    .commands
                    .get(id)
                    .ok_or_else(|| io::Error::other("Kommando saknas"))?;
                if cmd.detached || cmd.confirm != Default::default() {
                    return Err(io::Error::other(
                        "Statuskommando måste kunna köras utan bekräftelse i förgrunden",
                    ));
                }
                let output = io.run(&cmd.run, cmd.cwd.as_deref(), deadline).await?;
                let line = String::from_utf8_lossy(&output)
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("OK")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect();
                Ok(Sample::Cmd(line))
            }
        }
    }
}

fn collect_sources(layout: &Layout) -> BTreeMap<Source, BTreeSet<Tile>> {
    let mut groups: BTreeMap<Source, BTreeSet<Tile>> = BTreeMap::new();
    for key in layout
        .pages
        .iter()
        .flat_map(|p| p.keys.values())
        .filter(|b| !b.v2)
    {
        if let Some(tile) = &key.tile
            && let Some(source) = Source::from_tile(tile)
        {
            groups.entry(source).or_default().insert(tile.clone());
        }
    }
    groups
}

fn project(tile: &Tile, value: &io::Result<Sample>, config: &Config) -> TileState {
    match (tile, value) {
        (_, Err(error)) => state(Level::Error, error.to_string()),
        (
            Tile::Http {
                expect, warn_ms, ..
            },
            Ok(Sample::Http(h)),
        ) => {
            let level = if h.status != *expect {
                Level::Error
            } else if h.latency_ms > *warn_ms {
                Level::Warning
            } else {
                Level::Ok
            };
            state(level, format!("{} · {} ms", h.status, h.latency_ms))
        }
        (Tile::SshMetrics { show, name, .. }, Ok(Sample::Metrics(m))) => {
            m.tile(*show, name.as_deref(), &config.thresholds)
        }
        (Tile::Cmd { .. }, Ok(Sample::Cmd(s))) => state(Level::Ok, s),
        _ => state(Level::Unknown, "Väntar"),
    }
}

#[cfg(test)]
#[path = "poll_io_tests.rs"]
mod io_tests;

type Updates = Vec<(Tile, TileState)>;

pub struct Poller {
    worker: JoinHandle<()>,
    updates: Vec<watch::Receiver<Updates>>,
}

impl Poller {
    /// Anropas från appens Tokio-runtime. Varje källa körs oberoende med en aktiv fråga åt gången.
    pub fn start(layout: &Layout, config: &Config) -> Self {
        let io = ServerIo::with_ssh(&config.ssh.executable, config.ssh.connect_timeout_s);
        Self::with_io(layout, config, io)
    }

    fn with_io(
        layout: &Layout,
        config: &Config,
        io: impl HttpClient + CommandRunner + SshClient + 'static,
    ) -> Self {
        let mut updates = Vec::new();
        let config = Arc::new(config.clone());
        let io = Arc::new(io);
        let mut tasks = JoinSet::new();
        for (source, tiles) in collect_sources(layout) {
            let (tx, rx) = watch::channel(Vec::new());
            updates.push(rx);
            let config = Arc::clone(&config);
            let io = io.clone();
            tasks.spawn(async move {
                loop {
                    let sample = source.poll(&config, io.as_ref()).await;
                    let update = tiles
                        .iter()
                        .map(|t| (t.clone(), project(t, &sample, &config)))
                        .collect();
                    if tx.send(update).is_err() {
                        break;
                    }
                    tokio::time::sleep(source.period(&config)).await;
                }
            });
        }
        let worker = tokio::spawn(async move { while tasks.join_next().await.is_some() {} });
        Self { worker, updates }
    }

    /// Hämtar endast nya resultat och blockerar aldrig USB-läsaren.
    pub fn drain(&mut self) -> Vec<(Tile, TileState)> {
        let mut out = Vec::new();
        for rx in &mut self.updates {
            if rx.has_changed().unwrap_or(false) {
                out.extend(rx.borrow_and_update().iter().cloned());
            }
        }
        out
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deckstream_core::model::{Button, Metric, Page};

    #[test]
    fn all_ssh_views_for_one_server_share_one_source() {
        let cpu = Tile::SshMetrics {
            server: "a".into(),
            show: Metric::Cpu,
            name: None,
        };
        let mem = Tile::SshMetrics {
            server: "a".into(),
            show: Metric::Mem,
            name: None,
        };
        let keys = [cpu.clone(), mem.clone(), cpu]
            .into_iter()
            .enumerate()
            .map(|(i, tile)| {
                (
                    i as u8,
                    Button {
                        tile: Some(tile),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let page = Page {
            id: "s".into(),
            name: "Servrar".into(),
            keys,
        };
        let layout = Layout {
            home: "s".into(),
            pages: vec![page.clone(), page],
        };
        let sources = collect_sources(&layout);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources.values().next().unwrap().len(), 2);
    }
}
