use super::*;
use deckstream_core::model::McpTransport;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::Stdio;
use std::{fs, path::PathBuf, time::SystemTime};

mod http;

fn temporary() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let suffix = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-runs")
        .join(format!("mcp-{stamp}-{suffix}"));
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap()
}

#[cfg(windows)]
fn stdio() -> (McpServerConfig, BTreeMap<String, String>, PathBuf) {
    let directory = temporary();
    let marker = directory.join("processes.txt");
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/mcp/fixture.ps1");
    let command = [
        "powershell.exe",
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        script.to_str().unwrap(),
    ]
    .map(String::from)
    .to_vec();
    let definition = McpServerConfig {
        timeout_s: 10,
        transport: McpTransport::Stdio {
            command,
            cwd: Some(directory.to_string_lossy().into()),
            env_secrets: BTreeMap::from([
                ("DECKSTREAM_MCP_TEST_MARKER".into(), "marker".into()),
                ("DECKSTREAM_MCP_TEST_VALUE".into(), "credential".into()),
            ]),
        },
    };
    let secrets = BTreeMap::from([
        ("marker".into(), marker.to_string_lossy().into()),
        ("credential".into(), "test-one".into()),
    ]);
    (definition, secrets, marker)
}

#[cfg(windows)]
fn assert_stopped(pid: u32) {
    assert!(
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                &format!("if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ exit 1 }}")
            ])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}

#[cfg(windows)]
fn starts(marker: &std::path::Path) -> Vec<u32> {
    fs::read_to_string(marker)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("start:"))
        .map(|pid| pid.parse().unwrap())
        .collect()
}

#[cfg(windows)]
#[tokio::test]
async fn stdio_reuses_connections_and_replaces_them_when_credentials_change() {
    let (definition, mut secrets, marker) = stdio();
    let clients = McpClients::default();
    let args = Map::new();
    let first = clients
        .call("local", &definition, &secrets, "echo", &args)
        .await
        .unwrap();
    assert_eq!(first["structuredContent"]["value"], "test-one");
    let tools = clients.tools("local", &definition, &secrets).await.unwrap();
    assert_eq!(tools["tools"][0]["name"], "echo");
    assert_eq!(starts(&marker).len(), 1);
    secrets.insert("credential".into(), "test-two".into());
    let next = clients
        .call("local", &definition, &secrets, "echo", &args)
        .await
        .unwrap();
    assert_eq!(next["structuredContent"]["value"], "test-two");
    assert_ne!(
        first["structuredContent"]["pid"],
        next["structuredContent"]["pid"]
    );
    secrets.remove("credential");
    assert!(clients.tools("local", &definition, &secrets).await.is_err());
    tokio::time::sleep(Duration::from_secs(4)).await;
    clients.clear().await;
    assert_eq!(starts(&marker).len(), 2);
    for reply in [first, next] {
        let pid = reply["structuredContent"]["pid"].as_u64().unwrap() as u32;
        assert_stopped(pid);
    }
}

#[cfg(windows)]
#[tokio::test]
async fn stdio_timeout_does_not_repeat_the_tool_and_kills_the_child() {
    let (mut definition, secrets, marker) = stdio();
    let clients = McpClients::default();
    clients.tools("local", &definition, &secrets).await.unwrap();
    // Keep the definition unchanged after the handshake so only the call times out.
    definition.timeout_s = 2;
    clients.tools("local", &definition, &secrets).await.unwrap();
    let result = clients
        .call("local", &definition, &secrets, "hang", &Map::new())
        .await;
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    tokio::time::sleep(Duration::from_secs(4)).await;
    clients.clear().await;
    let log = fs::read_to_string(&marker).unwrap();
    assert_eq!(log.lines().filter(|line| *line == "call").count(), 1);
    for pid in starts(&marker) {
        assert_stopped(pid);
    }
}

#[cfg(windows)]
#[tokio::test]
async fn stdio_shutdown_kills_descendant_processes_too() {
    let (definition, secrets, marker) = stdio();
    let clients = McpClients::default();
    clients
        .call("local", &definition, &secrets, "child", &Map::new())
        .await
        .unwrap();
    clients.clear().await;
    let log = fs::read_to_string(marker).unwrap();
    for pid in log.lines().filter_map(|line| {
        line.strip_prefix("start:")
            .or_else(|| line.strip_prefix("child:"))
    }) {
        assert_stopped(pid.parse().unwrap());
    }
}

#[tokio::test]
async fn missing_credentials_fail_before_starting_a_transport() {
    let clients = McpClients::default();
    let definition = McpServerConfig {
        timeout_s: 1,
        transport: McpTransport::Http {
            url: "http://127.0.0.1:1/mcp".into(),
            secret: Some("missing".into()),
        },
    };
    let error = clients
        .tools("local", &definition, &BTreeMap::new())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("hemlighet saknas"));
}
