use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use lorebay_core::{Hint, LiveMessage, Presence, RESYNC_KIND, Resync, Scope};
use tokio::time::Instant;
use uuid::Uuid;

use super::heard::Heard;
use super::presence::Viewers;
use crate::stream::{Mailbox, Queue};

pub(crate) struct Registry {
    by_scope: HashMap<Scope, BTreeSet<Uuid>>,
    by_view: HashMap<Uuid, BTreeSet<Uuid>>,
    heard: Heard,
    streams: HashMap<Uuid, Registered>,
    pub(super) viewers: Viewers,
}

impl Registry {
    pub(super) fn new(heard: Heard, viewers: Viewers) -> Self {
        Self {
            by_scope: HashMap::new(),
            by_view: HashMap::new(),
            heard,
            streams: HashMap::new(),
            viewers,
        }
    }

    pub(super) fn dispatch(&mut self, message: LiveMessage) -> Vec<Arc<Mailbox>> {
        match message {
            LiveMessage::Hints(hints) => {
                self.heard.hints(&hints, Instant::now());
                let receivers = self.matching(hints.iter().map(|hint| hint.scope));
                self.hint(receivers, &hints)
            }
            LiveMessage::Presence(presence) => self.hear(presence),
            LiveMessage::Resync(resync) => {
                self.heard.resync(&resync, Instant::now());
                self.resync(&resync)
            }
            LiveMessage::Wake => Vec::new(),
        }
    }

    pub(super) fn expire(&mut self) -> Vec<Arc<Mailbox>> {
        self.viewers
            .expire(Instant::now())
            .into_iter()
            .flat_map(|view| self.presence_changed(view))
            .collect()
    }

    pub(super) fn remove(&mut self, id: Uuid) {
        let Some(stream) = self.streams.remove(&id) else {
            return;
        };
        for scope in stream.scopes {
            unindex(&mut self.by_scope, scope, id);
        }
        if let Some(view) = stream.view {
            unindex(&mut self.by_view, view, id);
        }
    }

    pub(super) fn register(&mut self, id: Uuid, stream: Registered, read_age: Option<Duration>) {
        // One lock covers this and `dispatch`, so nothing falls between the replay and delivery.
        if let Some(age) = read_age {
            let missed = self.heard.since(&stream.scopes, age, Instant::now());
            stream.mailbox.edit(|queue| match missed {
                Some(hints) => queue.hints(&hints),
                None => queue.resync(&Resync::All),
            });
        }
        for scope in &stream.scopes {
            self.by_scope.entry(*scope).or_default().insert(id);
        }
        if let Some(view) = stream.view {
            self.by_view.entry(view).or_default().insert(id);
        }
        self.streams.insert(id, stream);
    }

    pub(crate) fn accounts(&self) -> Vec<Uuid> {
        self.by_scope
            .keys()
            .filter_map(|scope| match scope {
                Scope::Account { account_id } => Some(*account_id),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn advance(&self, revisions: &HashMap<Uuid, i64>) -> Vec<Arc<Mailbox>> {
        self.streams
            .values()
            .filter_map(|stream| {
                let &revision = revisions.get(&stream.account)?;
                let changed = stream
                    .mailbox
                    .edit(|queue| queue.recover_display_revision(revision));
                changed.then(|| stream.mailbox.clone())
            })
            .collect()
    }

    fn hear(&mut self, presence: Presence) -> Vec<Arc<Mailbox>> {
        self.viewers
            .hear(presence, Instant::now())
            .map(|view| self.presence_changed(view))
            .unwrap_or_default()
    }

    fn hint(&self, receivers: BTreeSet<Uuid>, hints: &[Hint]) -> Vec<Arc<Mailbox>> {
        let everyone = hints
            .iter()
            .any(|hint| hint.scope == Scope::All && hint.kinds.contains(RESYNC_KIND));
        let now = Instant::now();
        self.update(receivers, |queue| {
            if everyone {
                queue.spread(now);
            }
            queue.hints(hints);
        })
    }

    fn matching(&self, scopes: impl IntoIterator<Item = Scope>) -> BTreeSet<Uuid> {
        let mut ids = BTreeSet::new();
        for scope in scopes {
            if scope == Scope::All {
                return self.streams.keys().copied().collect();
            }
            if let Some(matching) = self.by_scope.get(&scope) {
                ids.extend(matching);
            }
        }
        ids
    }

    fn presence_changed(&self, view: Uuid) -> Vec<Arc<Mailbox>> {
        let ids = self.by_view.get(&view).into_iter().flatten().copied();
        self.update(ids, |queue| queue.presence(view))
    }

    fn resync(&self, resync: &Resync) -> Vec<Arc<Mailbox>> {
        let ids = match resync {
            Resync::All => self.matching([Scope::All]),
            Resync::Scopes(scopes) => self.matching(scopes.iter().copied()),
            Resync::Tenants(tenants) => {
                self.matching(tenants.iter().map(|tenant_id| Scope::Tenant {
                    tenant_id: *tenant_id,
                }))
            }
        };
        // One page's own resync goes at once; one that reaches many pages is spread.
        let many = match resync {
            Resync::All | Resync::Tenants(_) => true,
            Resync::Scopes(scopes) => scopes.contains(&Scope::All),
        };
        let now = Instant::now();
        self.update(ids, |queue| {
            if many {
                queue.spread(now);
            }
            queue.resync(resync);
        })
    }

    fn update(
        &self,
        ids: impl IntoIterator<Item = Uuid>,
        edit: impl Fn(&mut Queue),
    ) -> Vec<Arc<Mailbox>> {
        ids.into_iter()
            .filter_map(|id| self.streams.get(&id))
            .map(|stream| {
                stream.mailbox.edit(&edit);
                stream.mailbox.clone()
            })
            .collect()
    }
}

pub(super) struct Registered {
    pub(super) mailbox: Arc<Mailbox>,
    pub(super) scopes: BTreeSet<Scope>,
    pub(super) view: Option<Uuid>,
    pub(super) account: Uuid,
}

fn unindex<K: Eq + Hash + Copy>(index: &mut HashMap<K, BTreeSet<Uuid>>, key: K, id: Uuid) {
    if let Some(ids) = index.get_mut(&key) {
        ids.remove(&id);
        if ids.is_empty() {
            index.remove(&key);
        }
    }
}
