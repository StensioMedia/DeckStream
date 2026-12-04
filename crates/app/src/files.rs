use deckstream_core::model::{Config, Layout, validate};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

mod factory_colors;

const FACTORY_LAYOUT: &str = include_str!("../../../assets/defaults/layout.json");

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub layout: Layout,
    pub config: Config,
}

impl Settings {
    pub fn checked(self) -> io::Result<Self> {
        validate(&self.layout, &self.config).map_err(io::Error::other)?;
        Ok(self)
    }
}

pub struct Files {
    pub root: PathBuf,
}

impl Files {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(root.join("icons"))?;
        let files = Self { root };
        if let Some(prior) = files.snapshot("pending.json")? {
            files.write_pair(&prior.checked()?)?;
            fs::remove_file(files.root.join("pending.json"))?;
        }
        for (name, default) in [
            (
                "config.json",
                include_str!("../../../assets/defaults/config.json"),
            ),
            ("layout.json", FACTORY_LAYOUT),
        ] {
            let dest = files.root.join(name);
            if !dest.try_exists()? {
                atomic_write(&dest, default.as_bytes())?;
            }
        }
        factory_colors::migrate(&files.root)?;
        Ok(files)
    }

    pub fn load(&self) -> io::Result<Settings> {
        let layout = serde_json::from_slice(&fs::read(self.root.join("layout.json"))?)?;
        let config = serde_json::from_slice(&fs::read(self.root.join("config.json"))?)?;
        Settings { layout, config }.checked()
    }

    pub fn save(&self, expected: &Settings, next: &Settings) -> io::Result<()> {
        validate(&next.layout, &next.config).map_err(io::Error::other)?;
        let previous = self.load()?;
        if &previous != expected {
            return Err(io::Error::other(
                "Filerna har ändrats på disk. Läs in igen.",
            ));
        }
        let snapshot = serde_json::to_vec_pretty(&previous)?;
        atomic_write(&self.root.join("backup.json"), &snapshot)?;
        atomic_write(&self.root.join("pending.json"), &snapshot)?;
        if let Err(error) = self.write_pair(next) {
            self.write_pair(&previous)?;
            fs::remove_file(self.root.join("pending.json"))?;
            return Err(error);
        }
        fs::remove_file(self.root.join("pending.json"))
    }

    pub fn previous(&self) -> io::Result<Settings> {
        self.snapshot("backup.json")?
            .ok_or_else(|| io::Error::other("Ingen sparning att ångra"))?
            .checked()
    }
    fn snapshot(&self, name: &str) -> io::Result<Option<Settings>> {
        match fs::read(self.root.join(name)) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_pair(&self, data: &Settings) -> io::Result<()> {
        atomic_write(
            &self.root.join("config.json"),
            &serde_json::to_vec_pretty(&data.config)?,
        )?;
        atomic_write(
            &self.root.join("layout.json"),
            &serde_json::to_vec_pretty(&data.layout)?,
        )
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let staging = path.with_extension("deckstream-new");
    let mut file = fs::File::create(&staging)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(staging, path)
}

pub fn icon_path(root: &Path, name: &str) -> io::Result<PathBuf> {
    if !deckstream_core::model::valid_icon_name(name) {
        return Err(io::Error::other(
            "Ikonen behöver ett enkelt filnamn med ändelsen .png",
        ));
    }
    Ok(root.join("icons").join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_codex_launchers_load_from_config_backup_and_interrupted_save() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap());
        let files = Files::new(root.clone()).unwrap();
        let path = root.join("config.json");
        let mut config: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let call = "& (Get-Command codex.exe,codex.cmd -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source";
        let new_launch = json!([
            "wt.exe",
            "new-tab",
            "powershell.exe",
            "-NoProfile",
            "-Command",
            call
        ]);
        let new_review = json!([
            "wt.exe",
            "new-tab",
            "powershell.exe",
            "-NoProfile",
            "-Command",
            format!("{call} review")
        ]);
        assert_eq!(config["commands"]["ny-codex"]["run"], new_launch);
        assert_eq!(config["commands"]["codex-review"]["run"], new_review);
        let old_launch = json!(["wt.exe", "new-tab", "codex"]);
        let old_review = json!(["wt.exe", "new-tab", "codex", "review"]);
        config["commands"]["ny-codex"]["run"] = old_launch.clone();
        config["commands"]["codex-review"]["run"] = old_review;
        config["commands"]["ny-codex"]["cwd"] = json!("H:/dev/eget");
        config["commands"]["eget"] = json!({"run":old_launch});
        let old_bytes = serde_json::to_vec(&config).unwrap();
        fs::write(&path, &old_bytes).unwrap();
        let normalized = files.load().unwrap();
        let commands = &normalized.config.commands;
        assert_eq!(json!(commands["ny-codex"].run), new_launch);
        assert_eq!(json!(commands["codex-review"].run), new_review);
        assert_eq!(commands["ny-codex"].cwd.as_deref(), Some("H:/dev/eget"));
        assert_eq!(json!(commands["eget"].run), old_launch);
        assert_eq!(fs::read(&path).unwrap(), old_bytes);
        let snapshot =
            serde_json::to_vec(&json!({"layout":normalized.layout, "config":config})).unwrap();
        fs::write(root.join("backup.json"), &snapshot).unwrap();
        assert!(files.previous().unwrap() == normalized);
        fs::write(root.join("pending.json"), snapshot).unwrap();
        fs::write(&path, b"{").unwrap();
        let recovered = Files::new(root).unwrap();
        assert!(recovered.load().unwrap() == normalized);
        config["commands"]["codex-review"]["run"] =
            json!(["wt.exe", "new-tab", "codex", "review", "--uncommitted"]);
        fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(
            json!(recovered.load().unwrap().config.commands["codex-review"].run),
            config["commands"]["codex-review"]["run"]
        );
    }

    #[test]
    fn interrupted_save_checks_snapshot_and_preserves_external_change() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap());
        let files = Files::new(root.clone()).unwrap();
        let first = files.load().unwrap();
        let mut hand = first.clone();
        hand.layout.pages[0].name = "För hand".into();
        files.write_pair(&hand).unwrap();
        assert!(files.save(&first, &first).is_err());
        assert!(files.load().unwrap() == hand);
        let mut corrupt = first.clone();
        corrupt.layout.pages.clear();
        atomic_write(
            &root.join("pending.json"),
            &serde_json::to_vec(&corrupt).unwrap(),
        )
        .unwrap();
        assert!(Files::new(root.clone()).is_err());
        assert!(files.load().unwrap() == hand);
        atomic_write(
            &root.join("pending.json"),
            &serde_json::to_vec(&first).unwrap(),
        )
        .unwrap();
        assert!(Files::new(root).unwrap().load().unwrap() == first);
    }
}
