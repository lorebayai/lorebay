use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use lorebay_core::{LiveBus, Presence, PresenceState};
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::warn;
use uuid::Uuid;

use super::Lifetime;
use crate::stream::{Mailbox, PresencePermission};

pub(super) struct Announcements {
    next: Option<Instant>,
    renew_every: Duration,
    desired: watch::Sender<Intent>,
}

impl Announcements {
    pub(super) fn start(
        bus: Arc<dyn LiveBus>,
        presence: Presence,
        lifetime: Lifetime,
        (mailbox, shown_for): (Arc<Mailbox>, Duration),
    ) -> Self {
        let (desired, changes) = watch::channel(Intent::default());
        tokio::spawn(announce(bus, presence, changes, lifetime, mailbox));
        Self {
            next: None,
            // Two renewals can be lost before a viewer goes.
            renew_every: shown_for / 3,
            desired,
        }
    }

    pub(super) fn due(&self, now: Instant) -> bool {
        self.next.is_none_or(|next| next <= now)
    }

    pub(super) fn next(&self) -> Option<Instant> {
        self.next
    }

    pub(super) fn update(&mut self, permission: Option<PresencePermission>, now: Instant) {
        match permission {
            Some(permission) if self.due(now) && permission.is_fresh(now) => {
                self.desired
                    .send_modify(|intent| intent.permission = Some(permission));
                self.next = Some(now + self.renew_every);
            }
            None if self.next.take().is_some() => {
                self.desired.send_modify(|intent| {
                    intent.permission = None;
                    intent.withdrawal = intent.withdrawal.wrapping_add(1);
                });
            }
            _ => {}
        }
    }
}

pub(super) struct Viewers {
    shown_for: Duration,
    streams: HashMap<Uuid, Heard>,
}

impl Viewers {
    pub(super) fn new(shown_for: Duration) -> Self {
        Self {
            shown_for,
            streams: HashMap::new(),
        }
    }

    pub(super) fn expire(&mut self, now: Instant) -> BTreeSet<Uuid> {
        let mut changed = BTreeSet::new();
        self.streams.retain(|_, heard| {
            if heard.expires > now {
                return true;
            }
            changed.insert(heard.presence.live_view);
            false
        });
        changed
    }

    pub(super) fn hear(&mut self, presence: Presence, now: Instant) -> Option<Uuid> {
        match presence.state {
            PresenceState::Here => {
                let object_id = presence.live_view;
                self.streams.insert(
                    presence.stream_id,
                    Heard {
                        expires: now + self.shown_for,
                        presence,
                    },
                );
                Some(object_id)
            }
            PresenceState::Leaving => self
                .streams
                .remove(&presence.stream_id)
                .map(|heard| heard.presence.live_view),
        }
    }

    pub(super) fn next_expiry(&self) -> Option<Instant> {
        self.streams.values().map(|heard| heard.expires).min()
    }

    pub(super) fn people(&self, object_id: Uuid, now: Instant) -> Vec<Uuid> {
        self.streams
            .values()
            .filter(|heard| heard.expires > now && heard.presence.live_view == object_id)
            .map(|heard| heard.presence.person_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

struct Heard {
    expires: Instant,
    presence: Presence,
}

#[derive(Clone, Copy, Default)]
struct Intent {
    permission: Option<PresencePermission>,
    withdrawal: u64,
}

async fn announce(
    bus: Arc<dyn LiveBus>,
    mut presence: Presence,
    mut desired: watch::Receiver<Intent>,
    lifetime: Lifetime,
    mailbox: Arc<Mailbox>,
) {
    let mut announced = None;
    while desired.changed().await.is_ok() {
        let intent = *desired.borrow_and_update();
        let open = !desired.is_closed() && lifetime.is_open();
        if announced.is_some_and(|withdrawal| {
            withdrawal != intent.withdrawal || intent.permission.is_none() || !open
        }) {
            presence.state = PresenceState::Leaving;
            report(bus.announce(presence.clone()).await);
            announced = None;
            drop(desired.borrow_and_update());
        }
        if let Some(withdrawal) = select_here(&desired, &lifetime, &mailbox) {
            // Keep ownership through commit so a started Here cannot overtake Leaving.
            presence.state = PresenceState::Here;
            report(bus.announce(presence.clone()).await);
            announced = Some(withdrawal);
        }
    }
    if announced.is_some() {
        presence.state = PresenceState::Leaving;
        report(bus.announce(presence).await);
    }
}

fn report(result: Result<()>) {
    if let Err(cause) = result {
        warn!(%cause, "could not announce live presence");
    }
}

fn select_here(
    desired: &watch::Receiver<Intent>,
    lifetime: &Lifetime,
    mailbox: &Mailbox,
) -> Option<u64> {
    // Select under the same lock that invalidates permission. The adapter may reenter the Hub.
    mailbox.edit(|queue| {
        let intent = desired.borrow();
        let permission = intent.permission?;
        (queue.presence_permission() == Some(permission)
            && permission.is_fresh(Instant::now())
            && lifetime.is_open()
            && matches!(desired.has_changed(), Ok(false)))
        .then_some(intent.withdrawal)
    })
}
