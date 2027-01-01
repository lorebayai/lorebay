use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::mem;
use std::sync::{Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::task::AtomicWaker;
use lorebay_core::{Hint, RESYNC_KIND, Resync, Scope};
use tokio::sync::Notify;
use tokio::time::Instant;
use uuid::Uuid;

use super::{ACCESS_KIND, EndReason, Frame, PageScope};
use crate::Settings;
use crate::metrics::LiveMetrics;

pub(crate) struct Mailbox {
    queue: Mutex<Queue>,
    pub(crate) changed: Notify,
    reader: AtomicWaker,
}

impl Mailbox {
    pub(crate) fn new(
        scopes: BTreeMap<PageScope, Scope>,
        display_revision: i64,
        settings: Settings,
        metrics: LiveMetrics,
    ) -> Self {
        Self {
            queue: Mutex::new(Queue::new(scopes, display_revision, settings, metrics)),
            changed: Notify::new(),
            reader: AtomicWaker::new(),
        }
    }

    pub(crate) fn edit<T>(&self, edit: impl FnOnce(&mut Queue) -> T) -> T {
        edit(&mut self.queue.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn push(&self, edit: impl FnOnce(&mut Queue)) {
        self.edit(edit);
        self.wake();
    }

    pub(crate) fn wake(&self) {
        self.changed.notify_one();
        self.reader.wake();
    }

    pub(crate) fn poll_frame(
        &self,
        cx: &Context<'_>,
        limit: usize,
        end: Option<EndReason>,
    ) -> Poll<Option<Frame>> {
        self.reader.register(cx.waker());
        let frame = self.edit(|queue| {
            if let Some(reason) = end {
                queue.end(reason);
            }
            queue.frame(Instant::now(), limit)
        });
        // A hint can age while the reader is idle. Ask the worker to check it before delivery.
        self.changed.notify_one();
        frame.map_or(Poll::Pending, |frame| Poll::Ready(Some(frame)))
    }
}

pub(crate) struct Check {
    pub(crate) targets: Vec<(PageScope, Scope)>,
    access: BTreeSet<PageScope>,
    presence: PresenceGenerations,
    resync: BTreeSet<PageScope>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PresencePermission {
    generations: PresenceGenerations,
    valid_until: Instant,
}

impl PresencePermission {
    pub(crate) fn is_fresh(self, now: Instant) -> bool {
        now < self.valid_until
    }
}

pub(crate) struct Queue {
    access: BTreeSet<PageScope>,
    denied: BTreeSet<PageScope>,
    end: Option<EndReason>,
    held: BTreeMap<PageScope, Held>,
    hints: VecDeque<PendingHint>,
    display_revision: i64,
    recovery_revision: i64,
    // Where the poll starts: the replay covers what changed before the stream sampled it.
    sampled_revision: i64,
    next_resync: Option<Instant>,
    overflowed: bool,
    presence_required: PresenceGenerations,
    presence_verified: PresenceGenerations,
    recheck: BTreeSet<PageScope>,
    resync: BTreeSet<PageScope>,
    resync_ready: BTreeSet<PageScope>,
    retry: BTreeSet<PageScope>,
    retry_at: Option<Instant>,
    settings: Settings,
    metrics: LiveMetrics,
}

impl Queue {
    pub(crate) fn begin_check(&mut self, now: Instant, renew: bool) -> Option<Check> {
        let access = mem::take(&mut self.recheck);
        let mut pages = access.clone();
        if self.retry_at.is_none_or(|at| at <= now) {
            pages.append(&mut self.retry);
            self.retry_at = None;
        }
        let resync = if self.resync_due(now) {
            pages.extend(self.held.keys().copied());
            mem::take(&mut self.resync)
        } else {
            BTreeSet::new()
        };
        pages.extend(
            self.hints
                .iter()
                .filter_map(|hint| self.stale(hint.page, now).then_some(hint.page)),
        );
        if renew && self.stale(PageScope::LiveView, now) {
            pages.insert(PageScope::LiveView);
        }
        self.include_switcher(&mut pages);
        for &page in &pages {
            self.presence_required.invalidate(page);
        }
        let mut targets = pages
            .into_iter()
            .filter_map(|page| {
                self.held.get_mut(&page).map(|held| {
                    held.checked = None;
                    (page, held.scope)
                })
            })
            .collect::<Vec<_>>();
        targets.sort_by_key(|(page, _)| matches!(page, PageScope::Switcher { .. }));
        (!targets.is_empty()).then_some(Check {
            targets,
            access,
            presence: self.presence_required,
            resync,
        })
    }

    pub(crate) fn end(&mut self, reason: EndReason) {
        self.end.get_or_insert(reason);
        self.hints.clear();
    }

    pub(crate) fn finish_check(&mut self, check: Check, allowed: Option<Vec<bool>>, now: Instant) {
        let Some(allowed) = allowed.filter(|allowed| allowed.len() == check.targets.len()) else {
            self.retry_check(check, now);
            return;
        };
        for ((page, _), allowed) in check.targets.into_iter().zip(allowed) {
            if self.recheck.contains(&page) {
                continue;
            }
            if allowed {
                if let Some(held) = self.held.get_mut(&page) {
                    held.checked = Some(now);
                    // A check can finish after a paced resync invalidates its admission.
                    self.presence_verified.record(page, check.presence);
                }
                if check.access.contains(&page) {
                    self.access.insert(page);
                }
            } else {
                self.deny(page);
            }
        }
        self.resync_ready.extend(
            check
                .resync
                .into_iter()
                .filter(|page| self.held.contains_key(page)),
        );
    }

    pub(crate) fn hints(&mut self, hints: &[Hint]) {
        if self.end.is_some() {
            return;
        }
        let resync_person = self
            .held
            .get(&PageScope::Person)
            .map(|held| held.scope)
            .filter(|scope| {
                hints
                    .iter()
                    .any(|hint| hint.scope == *scope && hint.kinds.contains(RESYNC_KIND))
            });
        for hint in hints {
            let resync = hint.kinds.contains(RESYNC_KIND);
            if resync {
                self.resync(&Resync::Scopes(vec![hint.scope]));
            }
            let mut hint = hint.clone();
            let revision = hint.take_display_revision();
            if resync_person == Some(hint.scope) {
                self.cover_with_resync(revision);
            }
            self.push_hint(&hint, resync, revision);
        }
    }

    pub(crate) fn recover_display_revision(&mut self, revision: i64) -> bool {
        let covered = self.display_revision.max(self.recovery_revision);
        if self.end.is_some()
            || revision <= covered.max(self.sampled_revision)
            || self.hints.iter().any(|hint| {
                hint.display_revision
                    .is_some_and(|pending| pending >= revision)
            })
        {
            return false;
        }
        let Some(person) = self.held.get(&PageScope::Person) else {
            return false;
        };
        self.recovery_revision = revision;
        self.metrics.resync("gap");
        self.resync(&Resync::Scopes(vec![person.scope]));
        true
    }

    pub(crate) fn next_check(&self) -> Option<Instant> {
        let resync = self.resync_waiting().then_some(self.next_resync).flatten();
        self.retry_at.or(resync)
    }

    pub(crate) fn person_lost(&self) -> bool {
        !self.held.contains_key(&PageScope::Person)
    }

    pub(crate) fn presence(&mut self, object_id: Uuid) {
        if self.end.is_none()
            && matches!(self.held.get(&PageScope::LiveView).map(|held| held.scope),
                Some(Scope::LiveView { object_id: held, .. }) if held == object_id)
        {
            self.queue_hint(PageScope::LiveView, [PRESENCE_KIND.to_owned()].into(), None);
        }
    }

    pub(crate) fn presence_permission(&self) -> Option<PresencePermission> {
        if self.end.is_some()
            || !self.authorized(PageScope::Person)
            || self.presence_required != self.presence_verified
        {
            return None;
        }
        let checked = self.held.get(&PageScope::LiveView)?.checked?;
        Some(PresencePermission {
            generations: self.presence_verified,
            valid_until: checked + self.settings.recheck_access,
        })
    }

    /// Puts the next reload at a random moment within `reload_at_most_every`, unless a pace already
    /// lies ahead, so a resync for everyone doesn't reload every page at once.
    pub(crate) fn spread(&mut self, now: Instant) {
        if self.next_resync.is_none_or(|at| at <= now) {
            self.next_resync = Some(now + random_below(self.settings.reload_at_most_every));
        }
    }

    pub(crate) fn resync_past_replay(&mut self) {
        self.metrics.resync("gap");
        self.resync(&Resync::All);
    }

    pub(crate) fn resync(&mut self, resync: &Resync) {
        if self.end.is_some() {
            return;
        }
        self.resync
            .extend(self.held.iter().filter_map(|(page, held)| {
                let matches = match resync {
                    Resync::All => true,
                    Resync::Scopes(scopes) => {
                        scopes.contains(&Scope::All) || scopes.contains(&held.scope)
                    }
                    Resync::Tenants(tenants) => match held.scope {
                        Scope::LiveView { tenant_id, .. }
                        | Scope::Space { tenant_id, .. }
                        | Scope::Tenant { tenant_id } => tenants.contains(&tenant_id),
                        Scope::Account { .. } | Scope::All => false,
                    },
                };
                if matches {
                    self.presence_required.invalidate(*page);
                }
                matches.then_some(*page)
            }));
    }

    fn authorized(&self, page: PageScope) -> bool {
        self.held
            .get(&page)
            .is_some_and(|held| held.checked.is_some())
    }

    fn deny(&mut self, page: PageScope) {
        self.held.remove(&page);
        self.access.remove(&page);
        self.resync.remove(&page);
        self.resync_ready.remove(&page);
        self.retry.remove(&page);
        self.hints.retain(|hint| hint.page != page);
        self.denied.insert(page);
        if page == PageScope::Person {
            self.end(EndReason::ScopeLost);
        }
    }

    fn frame(&mut self, now: Instant, limit: usize) -> Option<Frame> {
        if let Some(reason) = self.end {
            return Some(Frame::End { reason });
        }
        if !self.authorized(PageScope::Person) {
            return None;
        }
        if let Some(scope) = self.denied.pop_first() {
            return Some(Frame::Access { scope });
        }
        if self.resync_due(now) {
            return None;
        }
        if !self.resync_ready.is_empty() {
            let frame = self.take_resync(now);
            if frame.is_some() || self.resync_due(now) {
                return frame;
            }
        }
        while let Some(scope) = self.access.pop_first() {
            if self.authorized(scope) && !self.stale(scope, now) {
                return Some(Frame::Hints(vec![(scope, [ACCESS_KIND.to_owned()].into())]));
            }
            self.recheck_access(scope);
        }
        self.ready_hints(now, limit)
    }

    fn include_switcher(&self, pages: &mut BTreeSet<PageScope>) {
        if pages
            .iter()
            .any(|page| matches!(page, PageScope::Switcher { .. }))
        {
            pages.extend(
                self.held
                    .keys()
                    .filter(|page| matches!(page, PageScope::Switcher { .. })),
            );
        }
    }

    fn new(
        scopes: BTreeMap<PageScope, Scope>,
        display_revision: i64,
        settings: Settings,
        metrics: LiveMetrics,
    ) -> Self {
        Self {
            access: BTreeSet::new(),
            denied: BTreeSet::new(),
            end: None,
            retry: scopes.keys().copied().collect(),
            held: scopes
                .into_iter()
                .map(|(page, scope)| {
                    (
                        page,
                        Held {
                            checked: None,
                            scope,
                        },
                    )
                })
                .collect(),
            hints: VecDeque::new(),
            display_revision: 0,
            recovery_revision: 0,
            sampled_revision: display_revision,
            next_resync: None,
            overflowed: false,
            presence_required: PresenceGenerations::default(),
            presence_verified: PresenceGenerations::default(),
            recheck: BTreeSet::new(),
            resync: BTreeSet::new(),
            resync_ready: BTreeSet::new(),
            retry_at: None,
            settings,
            metrics,
        }
    }

    fn push_hint(&mut self, hint: &Hint, resync: bool, revision: Option<i64>) {
        let access = hint.kinds.contains(ACCESS_KIND);
        if resync && !access {
            return;
        }
        let pages = self
            .held
            .iter()
            .filter_map(|(page, held)| (held.scope == hint.scope).then_some(*page))
            .collect::<Vec<_>>();
        let mut kinds = BTreeSet::new();
        if !resync {
            kinds.clone_from(&hint.kinds);
            kinds.remove(ACCESS_KIND);
        }
        for page in pages {
            if access {
                self.recheck_access(page);
                self.access.remove(&page);
                if let Some(held) = self.held.get_mut(&page) {
                    held.checked = None;
                }
            }
            if !kinds.is_empty() {
                let revision = if page == PageScope::Person {
                    revision
                } else {
                    None
                };
                self.queue_hint(page, kinds.clone(), revision);
            }
        }
    }

    fn queue_hint(&mut self, page: PageScope, kinds: BTreeSet<String>, revision: Option<i64>) {
        if revision
            .is_some_and(|revision| revision <= self.display_revision.max(self.recovery_revision))
        {
            return;
        }
        if self.overflowed || self.retry_at.is_some() && self.retry.contains(&page) {
            self.cover_with_resync(revision);
            return;
        }
        if self.hints.len() == self.settings.queued_changes {
            let queued = self
                .hints
                .drain(..)
                .filter_map(|hint| hint.display_revision)
                .max();
            self.cover_with_resync(revision.max(queued));
            self.overflowed = true;
            self.metrics.resync("overflow");
            self.resync(&Resync::All);
            return;
        }
        self.hints.push_back(PendingHint {
            page,
            kinds,
            display_revision: revision,
        });
    }

    fn cover_with_resync(&mut self, revision: Option<i64>) {
        if let Some(revision) = revision {
            self.recovery_revision = self.recovery_revision.max(revision);
        }
    }

    fn ready_hints(&mut self, now: Instant, limit: usize) -> Option<Frame> {
        let mut ready = BTreeMap::<PageScope, BTreeSet<String>>::new();
        let covered = self.display_revision.max(self.recovery_revision);
        self.hints.retain_mut(|hint| {
            if hint
                .display_revision
                .is_some_and(|revision| revision <= covered)
            {
                return false;
            }
            let fresh = self
                .held
                .get(&hint.page)
                .and_then(|held| held.checked)
                .is_some_and(|at| now.duration_since(at) < self.settings.recheck_access);
            if fresh && (ready.len() < limit || ready.contains_key(&hint.page)) {
                if let Some(revision) = hint.display_revision {
                    self.display_revision = self.display_revision.max(revision);
                }
                ready.entry(hint.page).or_default().append(&mut hint.kinds);
                return false;
            }
            true
        });
        (!ready.is_empty()).then(|| Frame::Hints(ready.into_iter().collect()))
    }

    fn recheck_access(&mut self, page: PageScope) {
        self.recheck.insert(page);
        self.presence_required.invalidate(page);
    }

    fn resync_due(&self, now: Instant) -> bool {
        self.resync_waiting()
            && self.next_resync.is_none_or(|at| at <= now)
            && self.retry_at.is_none_or(|at| at <= now)
    }

    fn resync_waiting(&self) -> bool {
        // A later request cannot invalidate a ready resync before the reader receives it.
        self.resync_ready.is_empty() && !self.resync.is_empty()
    }

    fn retry_check(&mut self, check: Check, now: Instant) {
        self.retry_at
            .get_or_insert(now + self.settings.recheck_access);
        self.retry
            .extend(check.targets.into_iter().map(|(page, _)| page));
        self.resync.extend(check.resync);
        self.resync.extend(&self.retry);
        let mut discarded = None;
        self.hints.retain(|hint| {
            if self.retry.contains(&hint.page) {
                discarded = discarded.max(hint.display_revision);
                return false;
            }
            true
        });
        self.cover_with_resync(discarded);
    }

    fn take_resync(&mut self, now: Instant) -> Option<Frame> {
        if self.held.values().any(|held| held.checked.is_none()) {
            return None;
        }
        if self.held.keys().any(|page| self.stale(*page, now)) {
            for page in [PageScope::Person, PageScope::LiveView] {
                if self.stale(page, now) {
                    self.presence_required.invalidate(page);
                }
            }
            self.resync.append(&mut self.resync_ready);
            return None;
        }
        self.next_resync = Some(now + self.settings.reload_at_most_every);
        self.overflowed = false;
        if self.resync_ready.contains(&PageScope::Person) {
            self.display_revision = self.display_revision.max(self.recovery_revision);
        }
        Some(Frame::Resync(Some(
            mem::take(&mut self.resync_ready).into_iter().collect(),
        )))
    }

    fn stale(&self, page: PageScope, now: Instant) -> bool {
        self.held
            .get(&page)
            .and_then(|held| held.checked)
            .is_some_and(|at| now.duration_since(at) >= self.settings.recheck_access)
    }
}

struct PendingHint {
    page: PageScope,
    kinds: BTreeSet<String>,
    display_revision: Option<i64>,
}

struct Held {
    checked: Option<Instant>,
    scope: Scope,
}

const PRESENCE_KIND: &str = "presence";

/// A random time shorter than `limit`; none where the system gives no random number.
fn random_below(limit: Duration) -> Duration {
    let nanos = u64::try_from(limit.as_nanos()).unwrap_or(u64::MAX).max(1);
    getrandom::u64().map_or(Duration::ZERO, |random| {
        Duration::from_nanos(random % nanos)
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct PresenceGenerations {
    person: u64,
    view: u64,
}

impl PresenceGenerations {
    fn invalidate(&mut self, page: PageScope) {
        match page {
            PageScope::LiveView => self.view = self.view.wrapping_add(1),
            PageScope::Person => self.person = self.person.wrapping_add(1),
            _ => {}
        }
    }

    fn record(&mut self, page: PageScope, admitted: Self) {
        match page {
            PageScope::LiveView => self.view = admitted.view,
            PageScope::Person => self.person = admitted.person,
            _ => {}
        }
    }
}
