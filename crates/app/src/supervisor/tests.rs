use super::*;

#[test]
fn worker() {
    let Some(root) = std::env::var_os("DECKSTREAM_TEST_SUPERVISOR_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let count = fs::read_to_string(root.join("runs"))
        .unwrap_or_default()
        .lines()
        .count();
    let codes = std::env::var("DECKSTREAM_TEST_SUPERVISOR_CODES").unwrap();
    let code: i32 = codes.split(',').nth(count).unwrap_or("0").parse().unwrap();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("runs"))
        .unwrap();
    writeln!(file, "{code}").unwrap();
    drop(file);
    std::process::exit(code);
}

fn command(root: &Path, codes: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "supervisor::tests::worker"])
        .env("DECKSTREAM_TEST_SUPERVISOR_ROOT", root)
        .env("DECKSTREAM_TEST_SUPERVISOR_CODES", codes)
        .current_dir(root);
    command
}

#[test]
fn real_child_exit_controls_retry_and_normal_shutdown() {
    for (codes, expected_runs, expected_exit) in
        [("101,0", 2, 0), ("101,101,101,101", 4, 101), ("0", 1, 0)]
    {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(crate::secrets::token().unwrap());
        fs::create_dir_all(&root).unwrap();
        let mut child = command(&root, codes);
        let result = watch_command(&mut child, &root, 10, 60_000, 3).unwrap();
        assert_eq!(result, expected_exit);
        assert_eq!(
            fs::read_to_string(root.join("runs"))
                .unwrap()
                .lines()
                .count(),
            expected_runs
        );
        assert!(
            fs::read_to_string(root.join("supervisor.log"))
                .unwrap()
                .contains("start 1")
        );
    }
}

#[test]
fn failed_launch_exhausts_the_same_retry_budget() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-runs")
        .join(crate::secrets::token().unwrap());
    fs::create_dir_all(&root).unwrap();
    let mut child = Command::new(root.join("does-not-exist.exe"));
    assert!(watch_command(&mut child, &root, 1, 60_000, 3).is_err());
    let log = fs::read_to_string(root.join("supervisor.log")).unwrap();
    assert_eq!(
        log.lines()
            .filter(|line| line.contains(" | start "))
            .count(),
        4
    );
    assert!(log.contains("omstartsbudget förbrukad"));
}
