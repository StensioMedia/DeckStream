use std::{fs, io, path::Path};

const KEEP: usize = 5;

pub(super) fn prune(dir: &Path, preserve: Option<&Path>) -> io::Result<()> {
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
            let path = entry.path();
            // The just-created recovery point must survive a wall-clock correction.
            backups.push((preserve == Some(path.as_path()), stamp, path));
        }
    }
    backups.sort_unstable_by(|a, b| b.cmp(a));
    for (_, _, path) in backups.into_iter().skip(KEEP) {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{empty_settings, install_settings, install_with_cleanup, uninstall};
    use serde_json::{Value, json};

    fn test_dir() -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap());
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn install_and_uninstall_keep_the_five_newest_owned_backups() {
        let dir = test_dir();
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
        install_with_cleanup(
            &dir,
            5600,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
            || Ok(()),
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

    #[test]
    fn latest_recovery_point_survives_a_backward_clock_correction() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let dir = test_dir();
        let path = dir.join("settings.json");
        let original = br#"{"theme":"current-before"}"#;
        fs::write(&path, original).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for offset in 0..KEEP {
            fs::write(
                dir.join(format!(
                    "settings.deckstream-{}.bak",
                    now + 3_600_000_000_000 + offset as u128
                )),
                b"older snapshot from pre-correction clock",
            )
            .unwrap();
        }
        let contains = |bytes: &[u8]| {
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "bak"))
                .any(|entry| fs::read(entry.path()).unwrap() == bytes)
        };
        install_with_cleanup(
            &dir,
            5600,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
            || Ok(()),
        )
        .unwrap();
        assert!(contains(original));
        let installed = fs::read(&path).unwrap();
        uninstall(&dir).unwrap();
        assert!(contains(&installed));
        assert_eq!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "bak"))
                .count(),
            KEEP
        );
    }

    #[cfg(windows)]
    #[test]
    fn pruning_failure_never_skips_legacy_cleanup_or_hides_its_error() {
        use std::{cell::Cell, os::windows::fs::OpenOptionsExt};
        for fail_cleanup in [false, true] {
            let dir = test_dir();
            let path = dir.join("settings.json");
            fs::write(&path, b"{}").unwrap();
            for stamp in 1..=7 {
                fs::write(dir.join(format!("settings.deckstream-{stamp}.bak")), b"old").unwrap();
            }
            let _reader = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.join("settings.deckstream-1.bak"))
                .unwrap();
            let cleaned = Cell::new(false);
            let error = install_with_cleanup(
                &dir,
                5600,
                Path::new("C:/test/deckstream.exe"),
                "PANE",
                false,
                || {
                    cleaned.set(true);
                    assert_eq!(
                        deckstream_adapters::windows::settings_lock(
                            &dir.join("settings.deckstream.lock")
                        )
                        .unwrap_err()
                        .kind(),
                        io::ErrorKind::WouldBlock
                    );
                    if fail_cleanup {
                        Err(io::Error::other("legacy fixture failure"))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap_err()
            .to_string();
            let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert!(saved.get("hooks").is_some());
            assert!(cleaned.get());
            assert!(error.contains("Hooks sparade") && error.contains("säkerhetskopior"));
            if fail_cleanup {
                assert!(error.contains("legacy fixture failure"));
            }
        }
    }

    #[test]
    fn uninstall_round_trip_preserves_foreign_hooks_and_backs_up_before_writing() {
        let dir = test_dir();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let original = json!({"theme":"dark","hooks":{"SessionStart":[{"matcher":"mine",
            "hooks":[{"type":"command","command":"echo mine"}]}],"Stop":[],"Custom":[],"Other":[{"hooks":[]}]}});
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        install_settings(
            &dir,
            5800,
            Path::new("C:/test/deckstream.exe"),
            "PANE",
            false,
        )
        .unwrap();
        let installed = fs::read(&path).unwrap();
        uninstall(&dir).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            original
        );
        let backups = || {
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "bak"))
                .collect::<Vec<_>>()
        };
        assert!(backups().iter().any(|p| fs::read(p).unwrap() == installed));
        uninstall(&dir).unwrap();
        assert_eq!(backups().len(), 2);
        assert!(!dir.join(empty_settings::FILE).exists());
        fs::write(&path, br#"{"hooks":{}}"#).unwrap();
        for port in [5800, 5801] {
            install_settings(
                &dir,
                port,
                Path::new("C:/test/deckstream.exe"),
                "PANE",
                false,
            )
            .unwrap();
        }
        uninstall(&dir).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
            json!({"hooks":{}})
        );
    }
}
