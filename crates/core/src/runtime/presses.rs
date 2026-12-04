use crate::KEY_COUNT;
use crate::model::{Action, Button, Config, Confirm};

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub key: u8,
    pub action: Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Holding(u8),
    AwaitingSecond,
}

#[derive(Debug)]
struct Hold {
    start: u64,
    confirm: Confirm,
    tap: Option<Action>,
    long: Option<Action>,
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Holding(Hold),
    Armed {
        until: u64,
        action: Action,
    },
}

#[derive(Debug, Default)]
struct Key {
    down: bool,
    phase: Phase,
}

#[derive(Debug)]
pub struct PressEngine {
    keys: [Key; KEY_COUNT],
    hold_ms: u64,
    double_ms: u64,
    dim_after_ms: u64,
    last_activity: u64,
    dimmed: bool,
}

impl PressEngine {
    pub fn new(hold_ms: u64, double_ms: u64, dim_after_ms: u64, now: u64) -> Self {
        Self {
            keys: std::array::from_fn(|_| Key::default()),
            hold_ms: hold_ms.max(1),
            double_ms,
            dim_after_ms,
            last_activity: now,
            dimmed: false,
        }
    }

    pub fn dimmed(&self) -> bool {
        self.dimmed
    }

    pub fn wake(&mut self, now: u64) {
        self.last_activity = now;
        self.dimmed = false;
    }

    /// Anropas före sidbyte eller konfigurationsbyte. Nedtryckta tangenter måste släppas.
    pub fn cancel_gestures(&mut self) {
        for key in &mut self.keys {
            key.phase = Phase::Idle;
        }
    }

    pub fn gesture(&self, key: u8, now: u64) -> Gesture {
        match self.keys.get(usize::from(key)).map(|key| &key.phase) {
            Some(Phase::Holding(hold)) => {
                let elapsed = now.saturating_sub(hold.start);
                Gesture::Holding((elapsed.saturating_mul(100) / self.hold_ms).min(100) as u8)
            }
            Some(Phase::Armed { until, .. }) if now <= *until => Gesture::AwaitingSecond,
            _ => Gesture::Idle,
        }
    }

    pub fn down(
        &mut self,
        key: u8,
        button: Option<&Button>,
        config: &Config,
        pane_available: bool,
        now: u64,
    ) -> Option<Trigger> {
        let idx = usize::from(key);
        if self.keys.get(idx)?.down {
            return None;
        }
        self.cancel_other_confirmations(idx);
        let waking = self.dimmed || self.should_dim(now);
        self.wake(now);
        let state = &mut self.keys[idx];
        state.down = true;
        if waking {
            return None;
        }
        let available = |a: &Action| (config.psmux.enabled && pane_available) || !a.requires_pane();
        if let Phase::Armed { until, action } = std::mem::take(&mut state.phase)
            && now <= until
        {
            return available(&action).then_some(Trigger { key, action });
        }
        let button = button.filter(|b| !b.v2)?;
        let primary = button.action.as_ref();
        let confirm = button.effective_confirm(config);
        if button.hold_action.is_none() && confirm == Confirm::None {
            return primary.filter(|a| available(a)).map(|action| Trigger {
                key,
                action: action.clone(),
            });
        }
        let long = button
            .hold_action
            .as_ref()
            .or(primary)
            .filter(|a| available(a))
            .cloned();
        let tap = primary
            .filter(|action| {
                button.hold_action.is_some()
                    && available(action)
                    && button.confirm == Confirm::None
                    && action.minimum_confirm(config) == Confirm::None
            })
            .cloned();
        if tap.is_none() && long.is_none() {
            return None;
        }
        state.phase = Phase::Holding(Hold {
            start: now,
            confirm,
            tap,
            long,
        });
        None
    }

    fn cancel_other_confirmations(&mut self, idx: usize) {
        for (i, other) in self.keys.iter_mut().enumerate() {
            let competing = matches!(other.phase, Phase::Armed { .. })
                || matches!(&other.phase, Phase::Holding(hold) if hold.confirm == Confirm::Hold2);
            if i != idx && competing {
                other.phase = Phase::Idle;
            }
        }
    }

    pub fn up(&mut self, key: u8, now: u64) -> Option<Trigger> {
        let state = self.keys.get_mut(usize::from(key))?;
        if !state.down {
            return None;
        }
        state.down = false;
        self.last_activity = now;
        let action = advance(state, self.hold_ms, self.double_ms, now);
        let action = action.or_else(|| match &mut state.phase {
            Phase::Holding(hold) => hold.tap.take(),
            _ => None,
        });
        if matches!(state.phase, Phase::Holding(_)) {
            state.phase = Phase::Idle;
        }
        action.map(|action| Trigger { key, action })
    }

    pub fn tick(&mut self, now: u64) -> Vec<Trigger> {
        let mut fired = Vec::new();
        for (key, state) in self.keys.iter_mut().enumerate() {
            if let Some(action) = advance(state, self.hold_ms, self.double_ms, now) {
                fired.push(Trigger {
                    key: key as u8,
                    action,
                });
            }
        }
        if self.should_dim(now) {
            self.dimmed = true;
        }
        fired
    }

    fn should_dim(&self, now: u64) -> bool {
        self.dim_after_ms > 0
            && now.saturating_sub(self.last_activity) >= self.dim_after_ms
            && self
                .keys
                .iter()
                .all(|key| !key.down && matches!(key.phase, Phase::Idle))
    }
}

fn advance(state: &mut Key, hold_ms: u64, double_ms: u64, now: u64) -> Option<Action> {
    match &state.phase {
        Phase::Holding(hold) if now.saturating_sub(hold.start) >= hold_ms => {}
        Phase::Armed { until, .. } if now > *until => {
            state.phase = Phase::Idle;
            return None;
        }
        _ => return None,
    }
    let Phase::Holding(hold) = std::mem::take(&mut state.phase) else {
        return None;
    };
    let long = hold.long?;
    if hold.confirm == Confirm::Hold2 {
        let until = hold.start.saturating_add(hold_ms).saturating_add(double_ms);
        if now <= until {
            state.phase = Phase::Armed {
                until,
                action: long,
            };
        }
        None
    } else {
        Some(long)
    }
}
