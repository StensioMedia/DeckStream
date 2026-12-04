use std::{fs, io, path::Path};

const KEEP: usize = 5;

pub(super) fn prune(dir: &Path) -> io::Result<()> {
    let mut backups = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stamp) = name
            .to_str()
            .and_then(|s| s.strip_prefix("settings.deckstream-"))
            .and_then(|s| s.strip_suffix(".bak"))
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u128>().ok())
        else {
            continue;
        };
        if entry.file_type()?.is_file() {
            backups.push((stamp, entry.path()));
        }
    }
    backups.sort_unstable_by(|a, b| b.cmp(a));
    for (_, path) in backups.into_iter().skip(KEEP) {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{install_settings, uninstall};

    #[test]
    fn install_and_uninstall_keep_the_five_newest_owned_backups() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), b"{}").unwrap();
        let backup = |stamp| dir.join(format!("settings.deckstream-{stamp}.bak"));
        for stamp in [3, 5, 9, 10, 11, 100] {
            fs::write(backup(stamp), [0]).unwrap();
        }
        let foreign = [
            "settings.deckstream-manual.bak",
            "other-1.bak",
            "settings.deckstream-7.bak.old",
        ];
        for name in foreign {
            fs::write(dir.join(name), [0]).unwrap();
        }
        fs::create_dir(backup(1)).unwrap();
        install_settings(
            &dir,
            5600,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
        )
        .unwrap();
        assert!(!backup(3).exists() && !backup(5).exists());
        assert!(backup(9).is_file());
        uninstall(&dir).unwrap();
        assert!(!backup(9).exists());
        for stamp in [10, 11, 100] {
            assert!(backup(stamp).is_file());
        }
        for name in foreign {
            assert!(dir.join(name).is_file());
        }
        assert!(backup(1).is_dir());
        let count = fs::read_dir(&dir).unwrap().count();
        assert_eq!(count, KEEP + foreign.len() + 2);
    }
}
