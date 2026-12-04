//! En tom hooks-karta eller uttryckligen tom händelselista går inte att skilja från en som
//! installationen skapade efter att kommandona lagts till. Spara bara den informationen.
use super::{EVENTS, atomic_write};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io, path::Path};

pub(super) const FILE: &str = "settings.deckstream-empty-hooks.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmptySettings {
    #[serde(default)]
    pub missing_file: bool,
    empty_hooks: bool,
    events: BTreeSet<String>,
}

impl EmptySettings {
    pub fn from(settings: &Value, missing_file: bool) -> Self {
        let hooks = settings["hooks"].as_object();
        Self {
            missing_file,
            empty_hooks: hooks.is_some_and(|h| h.is_empty()),
            events: EVENTS
                .into_iter()
                .filter(|e| {
                    settings["hooks"][e]
                        .as_array()
                        .is_some_and(|arr| arr.is_empty())
                })
                .map(str::to_owned)
                .collect(),
        }
    }

    pub fn load(dir: &Path) -> io::Result<Option<Self>> {
        match fs::read(dir.join(FILE)) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn remember(mut self, dir: &Path) -> io::Result<Option<Option<Self>>> {
        if !self.missing_file && !self.empty_hooks && self.events.is_empty() {
            return Ok(None);
        }
        let previous = Self::load(dir)?;
        if let Some(previous) = &previous {
            self.missing_file |= previous.missing_file;
            self.empty_hooks |= previous.empty_hooks;
            self.events.extend(previous.events.iter().cloned());
        }
        self.write(dir)?;
        Ok(Some(previous))
    }

    pub fn write(&self, dir: &Path) -> io::Result<()> {
        atomic_write(&dir.join(FILE), &serde_json::to_vec(self)?)
    }

    pub fn restore(&self, settings: &mut Value) {
        if !self.empty_hooks && !self.events.iter().any(|e| EVENTS.contains(&e.as_str())) {
            return;
        }
        let Some(root) = settings.as_object_mut() else {
            return;
        };
        let hooks = root.entry("hooks").or_insert_with(|| json!({}));
        if let Some(map) = hooks.as_object_mut() {
            for event in &self.events {
                if EVENTS.contains(&event.as_str()) {
                    map.entry(event.clone()).or_insert_with(|| json!([]));
                }
            }
        }
    }
}
