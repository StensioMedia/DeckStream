use std::collections::VecDeque;

/// Räknar planerade omstarter inom ett rullande tidsfönster.
pub struct RestartBudget {
    attempts: VecDeque<u64>,
    limit: usize,
    window_ms: u64,
    delay_ms: u64,
}

impl RestartBudget {
    pub fn new(limit: usize, window_ms: u64, delay_ms: u64) -> Self {
        Self {
            attempts: VecDeque::new(),
            limit,
            window_ms,
            delay_ms,
        }
    }

    pub fn next_restart(&mut self, now_ms: u64) -> Option<u64> {
        self.attempts
            .retain(|time| now_ms.saturating_sub(*time) < self.window_ms);
        if self.attempts.len() >= self.limit {
            return None;
        }
        let next = now_ms.saturating_add(self.delay_ms);
        self.attempts.push_back(next);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_retries_stop_a_continuous_crash_loop() {
        let mut budget = RestartBudget::new(3, 600_000, 180_000);
        assert_eq!(budget.next_restart(0), Some(180_000));
        assert_eq!(budget.next_restart(180_000), Some(360_000));
        assert_eq!(budget.next_restart(360_000), Some(540_000));
        assert_eq!(budget.next_restart(540_000), None);
    }

    #[test]
    fn old_attempts_expire_after_a_healthy_period() {
        let mut budget = RestartBudget::new(3, 600_000, 180_000);
        for now in [0, 180_000, 360_000] {
            assert!(budget.next_restart(now).is_some());
        }
        assert_eq!(budget.next_restart(1_200_000), Some(1_380_000));
        assert_eq!(budget.next_restart(1_380_000), Some(1_560_000));
        assert_eq!(budget.next_restart(1_560_000), Some(1_740_000));
        assert_eq!(budget.next_restart(1_740_000), None);
    }
}
