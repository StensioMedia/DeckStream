use super::*;
use deckstream_core::model::{parse_config, parse_layout};
use std::sync::atomic::{AtomicUsize, Ordering};

struct TestIo(Arc<AtomicUsize>);

impl HttpClient for TestIo {
    async fn request(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: Duration,
    ) -> io::Result<HttpResult> {
        Ok(HttpResult {
            status: 200,
            latency_ms: 16,
        })
    }
}
impl CommandRunner for TestIo {
    async fn run(&self, _: &[String], _: Option<&str>, _: Duration) -> io::Result<Vec<u8>> {
        Ok(b"process klar\n".to_vec())
    }
}
impl SshClient for TestIo {
    async fn remote(&self, _: &str, _: &str, _: Duration) -> io::Result<String> {
        self.0.fetch_add(1, Ordering::Relaxed);
        std::future::pending().await
    }
}

#[tokio::test]
async fn hung_ssh_still_updates_other_sources_and_turns_red() {
    let config = parse_config(
        r#"{"servers":{"a":{"url":"https://x","ssh_alias":"a"}},
        "ssh":{"timeout_s":1},"commands":{"ok":{"run":["unused"]}}}"#,
    )
    .unwrap();
    let layout = parse_layout(
        r#"{"home":"h","pages":[{"id":"h","name":"h","keys":{
        "0":{"tile":{"type":"http","server":"a"}},
        "1":{"tile":{"type":"cmd","id":"ok"}},
        "2":{"tile":{"type":"ssh_metrics","show":"cpu","server":"a"}},
        "3":{"tile":{"type":"ssh_metrics","show":"mem","server":"a"}}}}]}"#,
    )
    .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let mut poller = Poller::with_io(&layout, &config, TestIo(count.clone()));
    let mut states = BTreeMap::new();
    tokio::time::timeout(Duration::from_millis(600), async {
        while states.len() < 2 {
            states.extend(poller.drain());
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(states.values().all(|s| s.level == Level::Ok));
    tokio::time::timeout(Duration::from_secs(3), async {
        while states.len() < 4 {
            states.extend(poller.drain());
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        states.values().filter(|s| s.level == Level::Error).count(),
        2
    );
    assert_eq!(count.load(Ordering::Relaxed), 1);
}
