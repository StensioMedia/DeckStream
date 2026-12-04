use deckstream_core::ports::PaneTarget;
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};
use tokio::sync::{Mutex, OwnedMutexGuard};

type PanelKey = (Option<String>, String);
type GateRegistry = BTreeMap<PanelKey, Weak<Mutex<()>>>;

#[derive(Default)]
pub struct PanelGates(Mutex<GateRegistry>);

impl PanelGates {
    pub async fn acquire(&self, target: &PaneTarget) -> OwnedMutexGuard<()> {
        // The adapter accepts session-prefixed and dot-prefixed spellings of a stable pane id.
        let pane = target
            .id
            .split_once(':')
            .map_or(target.id.as_str(), |(_, pane)| pane);
        let key = (
            target.session.clone(),
            pane.strip_prefix('.').unwrap_or(pane).into(),
        );
        let mut gates = self.0.lock().await;
        gates.retain(|_, gate| gate.strong_count() > 0);
        let gate = gates.get(&key).and_then(Weak::upgrade).unwrap_or_default();
        gates.insert(key, Arc::downgrade(&gate));
        drop(gates);
        gate.lock_owned().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::oneshot;

    fn target(session: &str, pane: &str) -> PaneTarget {
        PaneTarget {
            id: pane.into(),
            session: Some(session.into()),
        }
    }

    #[tokio::test]
    async fn a_waiting_panel_does_not_block_other_panels_or_sessions() {
        let gates = Arc::new(PanelGates::default());
        let first = target("alpha", "%1");
        let held = gates.acquire(&first).await;
        let (started_tx, started_rx) = oneshot::channel();
        let (entered_tx, mut entered_rx) = oneshot::channel();
        let waiting_gates = gates.clone();
        let waiter = tokio::spawn(async move {
            started_tx.send(()).unwrap();
            let guard = waiting_gates.acquire(&first).await;
            entered_tx.send(()).unwrap();
            guard
        });
        started_rx.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(30), &mut entered_rx)
                .await
                .is_err()
        );
        for independent in [target("alpha", "%2"), target("beta", "%1")] {
            let guard = tokio::time::timeout(Duration::from_secs(1), gates.acquire(&independent))
                .await
                .expect("En väntande panel låste en annan panel eller session");
            drop(guard);
        }
        assert!(entered_rx.try_recv().is_err());
        drop(held);
        tokio::time::timeout(Duration::from_secs(1), entered_rx)
            .await
            .unwrap()
            .unwrap();
        drop(waiter.await.unwrap());
    }

    #[tokio::test]
    async fn a_queued_job_keeps_its_gate_alive_when_the_previous_job_finishes() {
        let gates = Arc::new(PanelGates::default());
        let pane = target("alpha", "%1");
        let first = gates.acquire(&pane).await;
        let waiting_gates = gates.clone();
        let waiting_pane = pane.clone();
        let (started_tx, started_rx) = oneshot::channel();
        let queued = tokio::spawn(async move {
            started_tx.send(()).unwrap();
            waiting_gates.acquire(&waiting_pane).await
        });
        started_rx.await.unwrap();
        drop(first);
        let second = queued.await.unwrap();
        // Acquiring another target triggers stale-entry cleanup in the register.
        drop(gates.acquire(&target("beta", "%1")).await);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), gates.acquire(&pane))
                .await
                .is_err()
        );
        drop(second);
        drop(
            tokio::time::timeout(Duration::from_secs(1), gates.acquire(&pane))
                .await
                .unwrap(),
        );
    }

    #[tokio::test]
    async fn alternate_spellings_of_one_stable_panel_share_the_same_gate() {
        let gates = PanelGates::default();
        let first = gates.acquire(&target("alpha", "%1")).await;
        for id in [".%1", "alpha:%1", "alpha:.%1"] {
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(30),
                    gates.acquire(&target("alpha", id))
                )
                .await
                .is_err(),
                "Samma panel fick ett separat lås för {id}"
            );
        }
        drop(first);
    }
}
