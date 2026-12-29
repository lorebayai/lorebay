//! What one process knows about a renderer that is down.

use std::time::Duration;

use tokio::time::Instant;

use crate::{FileSettings, Paces};

/// Identifies a claimed recovery probe separately from the outage epoch.
#[derive(Clone, Copy, Debug)]
pub(super) struct Probe {
    epoch: u64,
    id: u64,
}

/// Up while `paused_until` is empty, down while it is ahead, and due for one exclusive try once it has passed.
#[derive(Debug)]
pub(super) struct Outage {
    pause: Duration,
    warning_gap: Duration,
    probe_limit: Duration,
    paused_until: Option<Instant>,
    /// The single active probe's ID and deadline; cleared only by that probe or its expiry.
    active_probe: Option<(u64, Instant)>,
    warned_at: Option<Instant>,
    /// Goes up with every "down", so an earlier try can't end the pause a later one set.
    epoch: u64,
    next_probe_id: u64,
}

impl Default for Outage {
    fn default() -> Self {
        let paces = Paces::default();
        Self::new(
            paces.preview_outage_pause,
            paces.preview_warning_gap,
            FileSettings::default().preview_time,
        )
    }
}

impl Outage {
    pub(super) fn new(pause: Duration, warning_gap: Duration, probe_limit: Duration) -> Self {
        Self {
            pause,
            warning_gap,
            probe_limit,
            paused_until: None,
            active_probe: None,
            warned_at: None,
            epoch: 0,
            next_probe_id: 0,
        }
    }

    pub(super) fn paused(&self, now: Instant) -> bool {
        self.paused_until.is_some_and(|until| now < until)
            || self.active_probe.is_some_and(|(_, until)| now < until)
    }

    /// The probe token, when the renderer job claimed is the one try a passed pause lets through.
    pub(super) fn claimed(&mut self, now: Instant) -> Option<Probe> {
        if self.paused_until.is_none_or(|until| now < until)
            || self.active_probe.is_some_and(|(_, until)| now < until)
        {
            return None;
        }
        self.next_probe_id += 1;
        let id = self.next_probe_id;
        self.paused_until = Some(now + self.pause);
        self.active_probe = Some((id, now + self.probe_limit));
        Some(Probe {
            epoch: self.epoch,
            id,
        })
    }

    /// Starts the pause again; true when a warning is due.
    /// Only the active probe reporting its own failure releases the exclusive probe slot.
    pub(super) fn down(&mut self, now: Instant, probe: Option<Probe>) -> bool {
        self.paused_until = Some(now + self.pause);
        if let Some(probe) = probe {
            self.release_probe(probe);
        }
        self.epoch += 1;
        let warn = self.warned_at.is_none_or(|at| now - at >= self.warning_gap);
        if warn {
            self.warned_at = Some(now);
        }
        warn
    }

    /// Ends the pause, unless the renderer was found down since `probe` was claimed.
    pub(super) fn answered(&mut self, probe: Probe) {
        self.release_probe(probe);
        if self.epoch == probe.epoch {
            self.paused_until = None;
        }
    }

    /// Releases the exclusive probe slot when `probe` ends without calling the renderer.
    pub(super) fn probe_ended(&mut self, probe: Probe) {
        self.release_probe(probe);
    }

    fn release_probe(&mut self, probe: Probe) {
        if self.active_probe.is_some_and(|(id, _)| id == probe.id) {
            self.active_probe = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;

    use super::{Outage, Probe};

    #[derive(Clone, Copy)]
    enum Call {
        /// The latest first try reports an answer.
        Answered,
        /// Whether it is the first try.
        Claimed(bool),
        /// A non-probe failure reports down; whether it warns.
        Down(bool),
        /// The latest first try ends without calling the renderer.
        Ended,
        Paused(bool),
        /// The latest first try reports down; whether it warns.
        ProbeDown(bool),
    }

    const OUTAGE_CASES: &[(Option<Duration>, &[(u64, Call)])] = {
        use Call::{Answered, Claimed, Down, Ended, Paused, ProbeDown};
        &[
            (
                None,
                &[
                    (0, Claimed(false)),
                    (0, Down(true)),
                    (1, Claimed(false)),
                    (54, Paused(true)),
                    (55, Paused(false)),
                    (55, Claimed(true)),
                    (55, Paused(true)),
                    (95, ProbeDown(true)),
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
                ],
            ),
            (
                Some(Duration::from_secs(1)),
                &[
                    (0, Down(true)),
                    (2, Claimed(true)),
                    // A late failure from a non-probe must not release the active probe.
                    (2, Down(false)),
                    (4, Claimed(false)),
                    (51, Paused(true)),
                    (52, Paused(false)),
                    (52, Claimed(true)),
                    (53, Claimed(false)),
                    (53, Ended),
                    (53, Claimed(true)),
                ],
            ),
        ]
    };

    #[test]
    fn outage_pauses_and_lets_one_job_try() {
        use Call::{Answered, Claimed, Down, Ended, Paused, ProbeDown};
        let start = Instant::now();
        for (pause, steps) in OUTAGE_CASES {
            let mut outage = match pause {
                None => Outage::default(),
                Some(pause) => {
                    Outage::new(*pause, Duration::from_secs(60), Duration::from_secs(50))
                }
            };
            let mut first_try: Option<Probe> = None;
            for &(second, call) in *steps {
                let now = start + Duration::from_secs(second);
                match call {
                    Answered => outage.answered(first_try.unwrap()),
                    Claimed(first) => {
                        let probe = outage.claimed(now);
                        assert_eq!(probe.is_some(), first, "claimed at {second}");
                        first_try = probe.or(first_try);
                    }
                    Down(warns) => assert_eq!(outage.down(now, None), warns, "down at {second}"),
                    Ended => outage.probe_ended(first_try.unwrap()),
                    Paused(paused) => assert_eq!(outage.paused(now), paused, "paused at {second}"),
                    ProbeDown(warns) => {
                        assert_eq!(outage.down(now, first_try), warns, "probe down at {second}");
                    }
                }
            }
        }
    }
}
