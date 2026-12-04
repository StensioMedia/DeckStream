use deckstream_core::ports::SecretStore;
use std::{
    collections::BTreeMap,
    io,
    sync::{Mutex, MutexGuard},
};

type Entries = BTreeMap<String, (String, String)>;

#[derive(Default)]
pub(super) struct Memory(Mutex<Entries>);

impl Memory {
    fn entries(&self) -> io::Result<MutexGuard<'_, Entries>> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("Hemlighetslagret låst"))
    }
}

impl SecretStore for Memory {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self
            .entries()?
            .get(&name.to_ascii_lowercase())
            .map(|(_, value)| value.clone()))
    }
    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        self.entries()?
            .insert(name.to_ascii_lowercase(), (name.into(), value.into()));
        Ok(())
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.entries()?.remove(&name.to_ascii_lowercase());
        Ok(())
    }
    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self
            .entries()?
            .values()
            .map(|(name, _)| name.clone())
            .collect())
    }
}
