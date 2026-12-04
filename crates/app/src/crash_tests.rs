use std::{env, fs, path::PathBuf, time::Duration};

#[test]
fn worker_process() {
    let Some(dir) = env::var_os("DECKSTREAM_TEST_PANIC_FOLDER") else {
        return;
    };
    crate::install_panic_handler(&PathBuf::from(dir));
    let _ = std::thread::spawn(|| panic!("kontrollerat arbetsprov")).join();
}
#[tokio::test]
async fn worker_panic_exits_process_and_writes_backtrace() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-runs")
        .join(crate::secrets::token().unwrap());
    fs::create_dir_all(&dir).unwrap();
    let mut cmd = tokio::process::Command::new(env::current_exe().unwrap());
    let child = cmd
        .args(["--exact", "crash_tests::worker_process"])
        .env("DECKSTREAM_TEST_PANIC_FOLDER", &dir)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let out = tokio::time::timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out.status.code(), Some(101));
    let log = fs::read_to_string(dir.join("panic.log")).unwrap();
    assert!(log.contains("kontrollerat arbetsprov") && log.lines().count() > 3);
}
