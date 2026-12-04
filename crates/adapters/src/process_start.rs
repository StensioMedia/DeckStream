//! Keep OS process creation off the async worker and transfer ownership once.
use std::io;
use tokio::{sync::oneshot, task::JoinHandle};

/// Results must own their cleanup; process callers keep kill-on-drop enabled.
/// Once the factory starts, cancellation cannot undo OS creation or its effects.
pub(crate) async fn spawn<T: Send + 'static>(
    factory: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let (send, receive) = oneshot::channel();
    let work = tokio::task::spawn_blocking(move || {
        if send.is_closed() {
            return;
        }
        // An OS creation already in progress cannot be undone. If its waiter
        // left, send returns the result for immediate drop (Child kills on drop).
        // A result buffered before receiver cancellation is dropped by oneshot.
        drop(send.send(factory()));
    });
    let _queued = AbortQueued(work);
    receive.await.map_err(io::Error::other)?
}

struct AbortQueued(JoinHandle<()>);

impl Drop for AbortQueued {
    fn drop(&mut self) {
        // This prevents work still queued in the blocking pool from starting.
        // A running factory finishes and relies on the ownership handoff above.
        self.0.abort();
    }
}

#[cfg(test)]
mod tests;
