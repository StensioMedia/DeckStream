use deckstream_core::model::{Metric, Thresholds};
use deckstream_core::runtime::{Level, TileState};
use serde::Deserialize;
use std::{collections::BTreeMap, io};

#[derive(Debug, Deserialize)]
pub struct Metrics {
    cpu: f64,
    mem: f64,
    disk: Vec<Disk>,
    load: [f64; 3],
    uptime_s: u64,
    failed: Vec<String>,
    apt: u32,
    services: BTreeMap<String, String>,
    timers: BTreeMap<String, Timer>,
}

#[derive(Debug, Deserialize)]
struct Disk {
    mount: String,
    pct: f64,
}
#[derive(Debug, Deserialize)]
struct Timer {
    last: String,
    result: String,
}

pub(super) fn state(level: Level, sub: impl Into<String>) -> TileState {
    TileState {
        level,
        label: None,
        sub: sub.into(),
    }
}

fn percent_level(value: f64, thresholds: &Thresholds) -> Level {
    if value >= f64::from(thresholds.error) {
        Level::Error
    } else if value >= f64::from(thresholds.warn) {
        Level::Warning
    } else {
        Level::Ok
    }
}

impl Metrics {
    pub fn parse(input: &str) -> io::Result<Self> {
        let value: Self = serde_json::from_str(input).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Felaktiga mätvärden från deck-run",
            )
        })?;
        if ![value.cpu, value.mem]
            .into_iter()
            .all(|p| (0.0..=100.0).contains(&p))
            || value.disk.iter().any(|d| d.pct < 0.0)
            || value.load.iter().any(|v| *v < 0.0)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Mätvärde utanför giltigt intervall",
            ));
        }
        Ok(value)
    }

    pub fn tile(&self, show: Metric, name: Option<&str>, limits: &Thresholds) -> TileState {
        match show {
            Metric::Cpu => state(
                percent_level(self.cpu, limits),
                format!("CPU {:.0} %", self.cpu),
            ),
            Metric::Mem => state(
                percent_level(self.mem, limits),
                format!("RAM {:.0} %", self.mem),
            ),
            Metric::Disk => self
                .disk
                .iter()
                .filter(|d| name.is_none_or(|n| d.mount == n))
                .max_by(|a, b| a.pct.total_cmp(&b.pct))
                .map_or_else(
                    || state(Level::Error, "Disk saknas"),
                    |d| {
                        state(
                            percent_level(d.pct, limits),
                            format!("{} {:.0} %", d.mount, d.pct),
                        )
                    },
                ),
            Metric::Failed => {
                if self.failed.is_empty() {
                    state(Level::Ok, "0 fel")
                } else {
                    state(Level::Error, format!("{} fel", self.failed.len()))
                }
            }
            Metric::Apt => state(
                if self.apt == 0 {
                    Level::Ok
                } else {
                    Level::Warning
                },
                format!("{} paket", self.apt),
            ),
            Metric::Uptime => state(
                Level::Ok,
                format!(
                    "{} d {} h",
                    self.uptime_s / 86400,
                    self.uptime_s / 3600 % 24
                ),
            ),
            Metric::Service => self.service(name),
            Metric::Timer => self.timer(name),
            Metric::Summary => self.summary(limits),
        }
    }

    fn service(&self, name: Option<&str>) -> TileState {
        match name.and_then(|n| self.services.get(n)).map(String::as_str) {
            Some("active") => state(Level::Ok, "aktiv"),
            Some("activating" | "reloading") => state(Level::Warning, "pågår"),
            Some(other) => state(Level::Error, other),
            None => state(Level::Error, "Tjänst saknas"),
        }
    }

    fn timer(&self, name: Option<&str>) -> TileState {
        let Some(t) = name.and_then(|n| self.timers.get(n)) else {
            return state(Level::Error, "Timer saknas");
        };
        if name
            .and_then(|n| self.services.get(n))
            .is_some_and(|s| s != "active")
        {
            return state(Level::Error, "Timer inaktiv");
        }
        if t.result != "success" {
            return state(Level::Error, &t.result);
        }
        if t.last.is_empty() || t.last == "n/a" {
            return state(Level::Warning, "Aldrig körd");
        }
        state(Level::Ok, &t.last)
    }

    fn summary(&self, limits: &Thresholds) -> TileState {
        let peak = self
            .disk
            .iter()
            .fold(self.mem.max(self.cpu), |a, d| a.max(d.pct));
        let units = self
            .services
            .keys()
            .map(|name| self.service(Some(name)).level)
            .chain(self.timers.keys().map(|name| self.timer(Some(name)).level));
        let mut level = percent_level(peak, limits);
        for status in units {
            if status == Level::Error {
                level = Level::Error;
                break;
            }
            if level == Level::Ok && status == Level::Warning {
                level = Level::Warning;
            }
        }
        if !self.failed.is_empty() {
            level = Level::Error;
        }
        state(
            level,
            format!("CPU {:.0} % RAM {:.0} %", self.cpu, self.mem),
        )
    }
}
