use crate::service::Service;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::time::Duration;
use tokio::sync::mpsc;
pub fn watch(service: Service) -> notify::Result<RecommendedWatcher> {
    let (tx, mut rx) = mpsc::channel(1);
    let mut watcher = notify::recommended_watcher(move |e: notify::Result<Event>| {
        if let Ok(ev) = e
            && !matches!(ev.kind, EventKind::Access(_))
            && ev
                .paths
                .iter()
                .filter_map(|p| p.file_name()?.to_str())
                .any(|n| matches!(n, "config.json" | "layout.json"))
        {
            let _ = tx.try_send(());
        }
    })?;
    watcher.watch(&service.files.root, RecursiveMode::NonRecursive)?;
    tokio::spawn(async move {
        while rx.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            while rx.try_recv().is_ok() {}
            if let Err(e) = service.reload(false).await {
                service.audit.record(None, "omladdning", &e)
            }
        }
    });
    Ok(watcher)
}
