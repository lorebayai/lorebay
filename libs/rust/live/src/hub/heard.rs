use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use lorebay_core::{Hint, RESYNC_KIND, Resync, Scope};
use tokio::time::Instant;

use crate::Config;
use crate::stream::ACCESS_KIND;

/// What the process heard lately, for a stream that opens after its page's read.
pub(super) struct Heard {
    /// Before this, something heard may be missing from `kinds`.
    complete_since: Instant,
    kinds: HashMap<Scope, HashMap<String, Instant>>,
    margin: Duration,
    pruned: Instant,
    window: Duration,
}

impl Heard {
    pub(super) fn new(config: &Config, now: Instant) -> Self {
        Self {
            complete_since: now,
            kinds: HashMap::new(),
            margin: Duration::from_millis(config.replay_margin_ms),
            pruned: now,
            window: Duration::from_secs(config.replay_seconds),
        }
    }

    pub(super) fn hints(&mut self, hints: &[Hint], now: Instant) {
        self.prune(now);
        for hint in hints {
            let mut hint = hint.clone();
            hint.take_display_revision();
            if hint.kinds.is_empty() {
                continue;
            }
            let kinds = self.kinds.entry(hint.scope).or_default();
            kinds.extend(hint.kinds.into_iter().map(|kind| (kind, now)));
        }
    }

    pub(super) fn resync(&mut self, resync: &Resync, now: Instant) {
        self.prune(now);
        match resync {
            // Which streams a tenant covers is known only from their scopes, not from these.
            Resync::All | Resync::Tenants(_) => {
                self.complete_since = now;
                self.kinds.clear();
            }
            Resync::Scopes(scopes) => {
                for scope in scopes {
                    let kinds = self.kinds.entry(*scope).or_default();
                    kinds.insert(RESYNC_KIND.to_owned(), now);
                }
            }
        }
    }

    /// The hints a stream holding `held` missed since a read `age` old began, or `None` when
    /// that reaches further back than what is remembered.
    pub(super) fn since(
        &self,
        held: &BTreeSet<Scope>,
        age: Duration,
        now: Instant,
    ) -> Option<Vec<Hint>> {
        let age = age.saturating_add(self.margin);
        let began = (age <= self.window)
            .then(|| now.checked_sub(age))
            .flatten()
            .filter(|began| *began > self.complete_since)?;
        let everything = self.kinds_since(Scope::All, began).contains(RESYNC_KIND);
        let mut missed = held
            .iter()
            .filter_map(|&scope| {
                let mut kinds = self.kinds_since(scope, began);
                if everything {
                    kinds.retain(|kind| kind == ACCESS_KIND);
                }
                (!kinds.is_empty()).then_some(Hint { scope, kinds })
            })
            .collect::<Vec<_>>();
        if everything {
            missed.push(Hint {
                scope: Scope::All,
                kinds: [RESYNC_KIND.to_owned()].into(),
            });
        }
        Some(missed)
    }

    fn kinds_since(&self, scope: Scope, began: Instant) -> BTreeSet<String> {
        self.kinds
            .get(&scope)
            .into_iter()
            .flatten()
            .filter(|&(_, &at)| at >= began)
            .map(|(kind, _)| kind.clone())
            .collect()
    }

    /// Once a window, drops what no stream can ask for any more.
    fn prune(&mut self, now: Instant) {
        if now.saturating_duration_since(self.pruned) < self.window {
            return;
        }
        let Some(cutoff) = now.checked_sub(self.window) else {
            return;
        };
        self.pruned = now;
        self.kinds.retain(|_, kinds| {
            kinds.retain(|_, at| *at >= cutoff);
            !kinds.is_empty()
        });
    }
}
