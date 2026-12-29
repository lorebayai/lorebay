//! What one process knows about a renderer that is down.

use std::time::Duration;

use tokio::time::Instant;

/// Up while `paused_until` is empty, down while it is ahead, and due for one try once it has passed.
#[derive(Debug)]
pub(super) struct Outage {
    pause: Duration,
    warning_gap: Duration,
    paused_until: Option<Instant>,
    warned_at: Option<Instant>,
    /// Goes up with every "down", so an earlier try can't end the pause a later one set.
    epoch: u64,
}

impl Default for Outage {
    fn default() -> Self {
        Self::new(DEFAULT_PAUSE, DEFAULT_WARNING_GAP)
    }
}

impl Outage {
    pub(super) fn new(pause: Duration, warning_gap: Duration) -> Self {
        Self {
            pause,
            warning_gap,
            paused_until: None,
            warned_at: None,
            epoch: 0,
        }
    }

    pub(super) fn paused(&self, now: Instant) -> bool {
        self.paused_until.is_some_and(|until| now < until)
    }

    /// The epoch, when the renderer job claimed is the one try a passed pause lets through.
    pub(super) fn claimed(&mut self, now: Instant) -> Option<u64> {
        if self.paused_until.is_none_or(|until| now < until) {
            return None;
        }
        self.paused_until = Some(now + self.pause);
        Some(self.epoch)
    }

    /// Starts the pause again; true when a warning is due.
    pub(super) fn down(&mut self, now: Instant) -> bool {
        self.paused_until = Some(now + self.pause);
        self.epoch += 1;
        let warn = self.warned_at.is_none_or(|at| now - at >= self.warning_gap);
        if warn {
            self.warned_at = Some(now);
        }
        warn
    }

    /// Ends the pause, unless the renderer was found down since the try of `epoch` was claimed.
    pub(super) fn answered(&mut self, epoch: u64) {
        if self.epoch == epoch {
            self.paused_until = None;
        }
    }
}

// Defaults outlast an attempt, so two first tries don't overlap, and end before the job just tried is due again.
const DEFAULT_PAUSE: Duration = Duration::from_secs(55);
const DEFAULT_WARNING_GAP: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;

    use super::Outage;

    #[derive(Clone, Copy)]
    enum Call {
        /// The latest first try reports an answer.
        Answered,
        /// Whether it is the first try.
        Claimed(bool),
        /// Whether it warns.
        Down(bool),
        Paused(bool),
    }

    #[test]
    fn outage_pauses_and_lets_one_job_try() {
        use Call::{Answered, Claimed, Down, Paused};
        let start = Instant::now();
        let mut outage = Outage::default();
        let mut first_try = 0;
        for (second, call) in [
            (0, Claimed(false)),
            (0, Down(true)),
            (1, Claimed(false)),
            (54, Paused(true)),
            (55, Paused(false)),
            (55, Claimed(true)),
            (55, Paused(true)),
            (95, Down(true)),
            (96, Answered),
            (149, Paused(true)),
            (150, Paused(false)),
            (150, Claimed(true)),
            (152, Answered),
            (152, Paused(false)),
            (153, Claimed(false)),
            (153, Down(false)),
            (208, Claimed(true)),
            (262, Paused(true)),
            (263, Paused(false)),
        ] {
            let now = start + Duration::from_secs(second);
            match call {
                Answered => outage.answered(first_try),
                Claimed(first) => {
                    let epoch = outage.claimed(now);
                    assert_eq!(epoch.is_some(), first, "claimed at {second}");
                    first_try = epoch.unwrap_or(first_try);
                }
                Down(warns) => assert_eq!(outage.down(now), warns, "down at {second}"),
                Paused(paused) => assert_eq!(outage.paused(now), paused, "paused at {second}"),
            }
        }
    }
}
