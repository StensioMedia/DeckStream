use super::*;
use std::{
    future::{Future, poll_fn},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::Poll,
    time::Duration,
};

struct Release(Option<mpsc::Sender<()>>);

impl Release {
    fn open(&mut self) {
        if let Some(send) = self.0.take() {
            let _ = send.send(());
        }
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        self.open();
    }
}

fn gate() -> (Release, mpsc::Receiver<()>) {
    let (send, receive) = mpsc::channel();
    (Release(Some(send)), receive)
}

fn wait(receive: &mpsc::Receiver<()>) {
    // Deadlock guard only; test ordering is established by channels, never time.
    receive.recv_timeout(Duration::from_secs(10)).unwrap();
}

struct Owned {
    drops: Arc<AtomicUsize>,
    dropped: Option<oneshot::Sender<()>>,
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        if let Some(send) = self.dropped.take() {
            let _ = send.send(());
        }
    }
}

fn owned() -> (Owned, oneshot::Receiver<()>, Arc<AtomicUsize>) {
    let (send, receive) = oneshot::channel();
    let drops = Arc::new(AtomicUsize::new(0));
    (
        Owned {
            drops: drops.clone(),
            dropped: Some(send),
        },
        receive,
        drops,
    )
}

#[test]
fn cancelled_queued_factory_never_starts() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut release, receive) = gate();
        let (entered, started) = oneshot::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            entered.send(()).unwrap();
            wait(&receive);
        });
        started.await.unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let (value, dropped, drops) = owned();
        let mut pending = Box::pin(spawn(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(value)
        }));
        poll_fn(|cx| {
            assert!(pending.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(pending);
        release.open();
        blocker.await.unwrap();
        dropped.await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    });
}

#[tokio::test]
async fn cancellation_during_factory_drops_late_result_and_runtime_keeps_running() {
    let (mut release, receive) = gate();
    let (entered, started) = oneshot::channel();
    let (value, dropped, drops) = owned();
    let pending = tokio::spawn(spawn(move || {
        entered.send(()).unwrap();
        wait(&receive);
        Ok(value)
    }));
    started.await.unwrap();
    // This test uses one async worker. It can run this task while creation is blocked.
    assert_eq!(tokio::spawn(async { 42 }).await.unwrap(), 42);
    pending.abort();
    assert!(pending.await.err().unwrap().is_cancelled());
    release.open();
    dropped.await.unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn deadline_during_factory_drops_late_result() {
    let (mut release, receive) = gate();
    let (entered, started) = oneshot::channel();
    let (value, dropped, drops) = owned();
    let mut pending = Box::pin(spawn(move || {
        entered.send(()).unwrap();
        wait(&receive);
        Ok(value)
    }));
    poll_fn(|cx| {
        assert!(pending.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    started.await.unwrap();
    // The factory cannot finish until explicitly released, so no timing race.
    assert!(tokio::time::timeout(Duration::ZERO, pending).await.is_err());
    release.open();
    dropped.await.unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn success_transfers_ownership_once_until_caller_drops_it() {
    let (value, dropped, drops) = owned();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let result = spawn(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(value)
    })
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    drop(result);
    dropped.await.unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn cancellation_after_factory_completion_drops_the_buffered_result() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut release, receive) = gate();
        let (entered, started) = oneshot::channel();
        let (value, dropped, drops) = owned();
        let mut pending = Box::pin(spawn(move || {
            entered.send(()).unwrap();
            wait(&receive);
            Ok(value)
        }));
        poll_fn(|cx| {
            assert!(pending.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        started.await.unwrap();
        // The sole blocking worker must finish the handoff before this can run.
        let finished = tokio::task::spawn_blocking(|| ());
        release.open();
        finished.await.unwrap();
        // The receiver has deliberately never been polled again.
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(pending);
        dropped.await.unwrap();
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    });
}
