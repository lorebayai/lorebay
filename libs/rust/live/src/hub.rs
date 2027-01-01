use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use lorebay_core::{EventWake, LiveBus, LiveMessage, Presence, Scope};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use self::heard::Heard;
use self::presence::{Announcements, Viewers};
use self::registry::{Registered, Registry};
use self::worker::{Worker, wait_until};
use crate::DisplayRevisions;
use crate::metrics::LiveMetrics;
use crate::revisions::poll;
use crate::stream::Mailbox;
use crate::{EndReason, LiveStream, PageScope, ScopeCheck, Settings, StreamPresence, StreamScopes};

mod heard;
mod presence;
pub(crate) mod registry;
mod worker;

/// A process's registry of open streams by scope.
#[derive(Clone)]
pub struct Hub {
    state: Arc<State>,
}

impl Hub {
    /// Returns after subscribing, or fails if stopped before the subscription is ready.
    /// Wakes local log consumers on bus wakes until stop.
    pub async fn start(
        bus: Arc<dyn LiveBus>,
        wake: EventWake,
        stop: CancellationToken,
        settings: Settings,
    ) -> Result<Self> {
        Self::subscribe(bus, wake, stop, settings).await
    }

    async fn subscribe(
        bus: Arc<dyn LiveBus>,
        wake: EventWake,
        stop: CancellationToken,
        settings: Settings,
    ) -> Result<Self> {
        let messages = tokio::select! {
            biased;
            () = stop.cancelled() => bail!("live Hub startup cancelled before the bus subscription was ready"),
            messages = async { bus.subscribe().await } => messages?,
        };
        let state = Arc::new(State {
            bus,
            registry: Mutex::new(Registry::new(
                Heard::new(settings.replay, Instant::now()),
                Viewers::new(settings.viewer_shown_for),
            )),
            settings,
            stop: stop.child_token(),
            metrics: LiveMetrics::new(),
        });
        tokio::spawn(listen(
            messages,
            Arc::downgrade(&state),
            wake,
            state.stop.clone(),
        ));
        Ok(Self { state })
    }

    /// Starts a hub that checks its streams' account revisions every `reload_at_most_every`.
    pub async fn start_with_revisions(
        bus: Arc<dyn LiveBus>,
        wake: EventWake,
        stop: CancellationToken,
        revisions: Arc<dyn DisplayRevisions>,
        settings: Settings,
    ) -> Result<Self> {
        let hub = Self::subscribe(bus, wake, stop, settings).await?;
        tokio::spawn(poll(
            Arc::downgrade(&hub.state),
            hub.state.stop.clone(),
            (revisions, settings.reload_at_most_every),
        ));
        Ok(hub)
    }

    /// Registers the page immediately. Tenant-owned scopes require a tenant ID.
    pub fn open(
        &self,
        scopes: StreamScopes,
        check: Arc<dyn ScopeCheck>,
        ends_at: DateTime<Utc>,
    ) -> LiveStream {
        let settings = self.state.settings;
        let held = held_scopes(&scopes, settings.spaces_followed);
        let id = Uuid::now_v7();
        let view = scopes.live_view.filter(|_| {
            held.contains_key(&PageScope::LiveView) && scopes.presence == StreamPresence::Announced
        });
        let mailbox = Arc::new(Mailbox::new(
            held.clone(),
            scopes.initial_display_revision,
            settings,
            self.state.metrics.clone(),
        ));
        self.state.edit(|registry| {
            registry.register(
                id,
                Registered {
                    scopes: held.into_values().collect(),
                    view: view.as_ref().map(|view| view.object_id),
                    mailbox: mailbox.clone(),
                    account: scopes.account_id,
                },
                scopes.read_age,
            )
        });
        let lifetime = Lifetime {
            closed: CancellationToken::new(),
            expires: Instant::now() + (ends_at - Utc::now()).to_std().unwrap_or_default(),
            stop: self.state.stop.clone(),
        };
        let presence = view.map(|view| {
            Announcements::start(
                self.state.bus.clone(),
                Presence::builder()
                    .stream_id(id)
                    .live_view(view.object_id)
                    .person_id(view.person_id)
                    .build(),
                lifetime.clone(),
                (mailbox.clone(), settings.viewer_shown_for),
            )
        });
        tokio::spawn(
            Worker {
                check,
                id,
                lifetime: lifetime.clone(),
                mailbox: mailbox.clone(),
                presence,
                state: Arc::downgrade(&self.state),
            }
            .serve(),
        );
        let link = Link {
            id,
            lifetime,
            mailbox,
            state: self.state.clone(),
        };
        LiveStream::new(link, &settings, &self.state.metrics)
    }

    pub(crate) fn spaces_followed(&self) -> usize {
        self.state.settings.spaces_followed
    }

    /// Returns each person present once. The trusted caller must authorize the live view first.
    pub fn viewers(&self, live_view: Uuid) -> Vec<Uuid> {
        self.state
            .edit(|registry| registry.viewers.people(live_view, Instant::now()))
    }
}

pub(crate) struct Link {
    pub(crate) mailbox: Arc<Mailbox>,
    id: Uuid,
    lifetime: Lifetime,
    state: Arc<State>,
}

impl Link {
    pub(crate) fn end_reason(&self) -> Option<EndReason> {
        self.lifetime.reason()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.lifetime.closed.cancel();
        self.state.remove(self.id);
    }
}

#[derive(Clone)]
struct Lifetime {
    closed: CancellationToken,
    expires: Instant,
    stop: CancellationToken,
}

impl Lifetime {
    async fn ended(&self) -> Option<EndReason> {
        tokio::select! {
            biased;
            () = self.closed.cancelled() => None,
            () = self.stop.cancelled() => Some(EndReason::Shutdown),
            () = sleep_until(self.expires) => Some(EndReason::TokenExpired),
        }
    }

    fn reason(&self) -> Option<EndReason> {
        if self.stop.is_cancelled() {
            Some(EndReason::Shutdown)
        } else if Instant::now() >= self.expires {
            Some(EndReason::TokenExpired)
        } else {
            None
        }
    }

    fn is_open(&self) -> bool {
        !self.closed.is_cancelled() && self.reason().is_none()
    }
}

pub(crate) struct State {
    bus: Arc<dyn LiveBus>,
    registry: Mutex<Registry>,
    settings: Settings,
    stop: CancellationToken,
    metrics: LiveMetrics,
}

impl State {
    pub(crate) fn edit<T>(&self, edit: impl FnOnce(&mut Registry) -> T) -> T {
        edit(&mut self.registry.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn remove(&self, id: Uuid) {
        self.edit(|registry| registry.remove(id));
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn held_scopes(scopes: &StreamScopes, spaces_followed: usize) -> BTreeMap<PageScope, Scope> {
    let mut held = BTreeMap::from([(
        PageScope::Person,
        Scope::Account {
            account_id: scopes.account_id,
        },
    )]);
    let Some(tenant_id) = scopes.tenant_id else {
        return held;
    };
    held.insert(PageScope::Tenant, Scope::Tenant { tenant_id });
    if let Some(space_id) = scopes.space_id {
        held.insert(
            PageScope::Space,
            Scope::Space {
                tenant_id,
                space_id,
            },
        );
    }
    if let Some(view) = &scopes.live_view {
        held.insert(
            PageScope::LiveView,
            Scope::LiveView {
                tenant_id,
                object_id: view.object_id,
            },
        );
    }
    held.extend(
        scopes
            .switcher
            .iter()
            .take(spaces_followed)
            .copied()
            .enumerate()
            .map(|(place, space_id)| {
                (
                    PageScope::Switcher { place },
                    Scope::Space {
                        tenant_id,
                        space_id,
                    },
                )
            }),
    );
    held
}

async fn listen(
    mut messages: BoxStream<'static, LiveMessage>,
    state: Weak<State>,
    wake: EventWake,
    stop: CancellationToken,
) {
    loop {
        let next_expiry = state
            .upgrade()
            .and_then(|state| state.edit(|registry| registry.viewers.next_expiry()));
        tokio::select! {
            biased;
            () = stop.cancelled() => return,
            () = wait_until(next_expiry) => {
                if let Some(state) = state.upgrade() {
                    wake_mailboxes(state.edit(Registry::expire));
                }
            }
            message = messages.next() => match message {
                Some(LiveMessage::Wake) => wake.wake_local(),
                Some(message) => {
                    if let Some(state) = state.upgrade() {
                        wake_mailboxes(state.edit(|registry| registry.dispatch(message)));
                    }
                }
                None => {
                    stop.cancel();
                    return;
                }
            }
        }
    }
}

pub(crate) fn wake_mailboxes(mailboxes: Vec<Arc<Mailbox>>) {
    // Reader wakers can reenter the Hub. Notify only after the registry edit ends.
    for mailbox in mailboxes {
        mailbox.wake();
    }
}
