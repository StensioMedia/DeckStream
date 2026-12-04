use super::*;
use std::{cell::Cell, path::PathBuf};

fn directory() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-runs")
        .join(crate::secrets::token().unwrap());
    fs::create_dir_all(&path).unwrap();
    path
}

#[cfg(windows)]
#[test]
fn failed_file_commit_preserves_legacy_token_and_previous_hooks() {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    let root = directory();
    let path = root.join("settings.json");
    let old = br#"{"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo mine"}]}]}}"#;
    fs::write(&path, old).unwrap();
    // Permit the initial read, but deny replacing the destination at final rename.
    let _locked = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let legacy = Cell::new(Some("synthetic-legacy-token"));
    let result = install_with_cleanup(
        &root,
        5200,
        &root.join("deckstream.exe"),
        "PANE",
        false,
        || {
            legacy.set(None);
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(legacy.get(), Some("synthetic-legacy-token"));
    assert_eq!(fs::read(path).unwrap(), old);
    assert!(root.join("settings.deckstream-new").is_file());
    let backups: Vec<_> = fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "bak"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(backups[0].path()).unwrap(), old);
}

#[test]
fn successful_commit_preserves_other_hooks_before_legacy_cleanup() {
    let root = directory();
    let path = root.join("settings.json");
    let mine = json!({"type":"command","command":"echo mine"});
    let settings = json!({"theme":"dark","hooks":{"SessionStart":[{"hooks":[mine]}]}});
    fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
    let legacy = Cell::new(Some("synthetic-legacy-token"));
    install_with_cleanup(
        &root,
        5200,
        &root.join("deckstream.exe"),
        "PANE",
        false,
        || {
            let saved: Value = serde_json::from_slice(&fs::read(&path)?).unwrap();
            assert_eq!(saved["theme"], "dark");
            assert_eq!(saved["hooks"]["SessionStart"][0]["hooks"][0], mine);
            assert!(
                saved["hooks"]["SessionStart"][1]["hooks"][0]["command"]
                    .as_str()
                    .unwrap()
                    .contains("--claude-hook 5200 PANE SessionStart")
            );
            legacy.set(None);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(legacy.get(), None);
}
