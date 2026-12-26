use std::collections::{BTreeSet, HashMap};
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc as sync_channel};
use std::task::{Context as PollContext, Poll};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use axum::response::IntoResponse;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::{BoxFuture, join_all, ready};
use futures_util::stream::{self, BoxStream};
use futures_util::task::{ArcWake, waker};
use futures_util::{FutureExt, Stream, StreamExt, poll};
use lorebay_core::{
    EventWake, Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence, PresenceState, Resync,
    Scope,
};
use lorebay_database::Database;
use lorebay_live::{
    DisplayRevisions, EndReason, Frame, Hub, InProcessLiveBus, LiveStream, LiveViewScope,
    PageScope, ScopeCheck, Settings, StreamPresence, StreamScopes,
};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use tokio::task::yield_now;
use tokio::time::{Instant, advance, sleep, timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{AllowAll, WAIT, assert_no_frame, message, next_frame, sse_event, sse_frame};

#[tokio::test(start_paused = true)]
async fn hub_recovers_missed_display_write_without_repeating_a_delivered_hint() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let revisions = Arc::new(TestRevisions {
        value: AtomicI64::new(8),
        polled: Notify::new(),
    });
    let stop = CancellationToken::new();
    let hub = Hub::start_with_revisions(
        bus.clone(),
        EventWake::default(),
        stop.clone(),
        revisions.clone(),
        Settings::default(),
    )
    .await?;
    let account = Uuid::now_v7();
    let scopes = StreamScopes::builder()
        .account_id(account)
        .initial_display_revision(8)
        .build();
    let mut existing = hub.open(scopes, Arc::new(AllowAll), expiry());
    advance(Duration::from_secs(5)).await;
    revisions.polled.notified().await;
    assert_no_frame(&mut existing).await;
    revisions.value.store(9, Ordering::Release);
    let scope = Scope::Account {
        account_id: account,
    };
    bus.send(LiveMessage::Hints(vec![
        hint(scope, "display").with_display_revision(Some(9)),
        hint(scope, "inbox"),
    ]))?;
    let kinds = ["display", "inbox"].map(str::to_owned);
    assert_eq!(
        next_frame(&mut existing).await,
        Frame::Hints(vec![(PageScope::Person, kinds.into())])
    );
    advance(Duration::from_secs(5)).await;
    revisions.polled.notified().await;
    assert!(existing.next().now_or_never().is_none());
    assert_merged_resync(&bus, &mut existing, scope, &revisions).await?;

    revisions.value.store(12, Ordering::Release);
    let scopes = StreamScopes::builder()
        .account_id(account)
        .initial_display_revision(12)
        .build();
    let mut fresh = hub.open(scopes, Arc::new(AllowAll), expiry());
    let connected = Instant::now();
    assert_eq!(
        next_frame(&mut existing).await,
        Frame::Resync(Some(vec![PageScope::Person]))
    );
    assert_timer(connected, Duration::from_secs(5));
    assert_no_frame(&mut fresh).await;
    assert_delayed_inbox(&bus, &mut existing, account).await?;
    stop.cancel();
    Ok(())
}

async fn assert_merged_resync(
    bus: &SignalBus,
    stream: &mut LiveStream,
    scope: Scope,
    revisions: &TestRevisions,
) -> Result<()> {
    let other = Scope::Account {
        account_id: Uuid::now_v7(),
    };
    let mut combined = hint(scope, "resync").with_display_revision(Some(10));
    combined.kinds.insert("display".into());
    bus.send(LiveMessage::Hints(vec![
        hint(other, "resync").with_display_revision(Some(12)),
        hint(scope, "display").with_display_revision(Some(11)),
        combined,
    ]))?;
    assert_eq!(
        next_frame(stream).await,
        Frame::Resync(Some(vec![PageScope::Person]))
    );
    revisions.value.store(11, Ordering::Release);
    advance(Duration::from_secs(5)).await;
    revisions.polled.notified().await;
    bus.send(LiveMessage::Hints(vec![hint(scope, "inbox")]))?;
    assert_eq!(
        next_frame(stream).await,
        Frame::Hints(vec![named(PageScope::Person, "inbox")])
    );
    Ok(())
}

async fn assert_delayed_inbox(
    bus: &SignalBus,
    stream: &mut LiveStream,
    account: Uuid,
) -> Result<()> {
    let scope = Scope::Account {
        account_id: account,
    };
    bus.send(LiveMessage::Hints(vec![
        hint(scope, "display").with_display_revision(Some(12)),
        hint(scope, "inbox"),
    ]))?;
    assert_eq!(
        next_frame(stream).await,
        Frame::Hints(vec![named(PageScope::Person, "inbox")])
    );
    Ok(())
}

struct TestRevisions {
    value: AtomicI64,
    polled: Notify,
}

impl DisplayRevisions for TestRevisions {
    fn read<'a>(&'a self, accounts: &'a [Uuid]) -> BoxFuture<'a, Result<HashMap<Uuid, i64>>> {
        let revision = self.value.load(Ordering::Acquire);
        self.polled.notify_one();
        ready(Ok(accounts.iter().map(|&id| (id, revision)).collect())).boxed()
    }
}

#[tokio::test(start_paused = true)]
async fn open_replays_hint_heard_since_page_was_read() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    advance(Duration::from_secs(10)).await;
    let feed = hint(space_scope(tenant, space), "feed");
    bus.send(LiveMessage::Hints(vec![feed]))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    advance(Duration::from_secs(3)).await;

    let scopes = StreamScopes::builder()
        .account_id(Uuid::now_v7())
        .tenant_id(tenant)
        .space_id(space)
        .read_age(Some(Duration::from_secs(4)))
        .build();
    let mut page = hub.open(scopes, Arc::new(AllowAll), expiry());

    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Space, "feed")])
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn open_sends_nothing_when_page_was_read_after_last_hint() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let account = Uuid::now_v7();
    advance(Duration::from_secs(10)).await;
    let inbox = hint(
        Scope::Account {
            account_id: account,
        },
        "inbox",
    );
    bus.send(LiveMessage::Hints(vec![inbox]))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    advance(Duration::from_secs(5)).await;

    let scopes = StreamScopes::builder()
        .account_id(account)
        .initial_display_revision(3)
        .read_age(Some(Duration::from_secs(1)))
        .build();
    let (check, mut calls) = check_calls();
    let mut page = hub.open(scopes, check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true]))?;
    yield_now().await;

    assert!(page.next().now_or_never().is_none());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn streams_spread_a_resync_for_everyone() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let mut pages: Vec<_> = (0..100)
        .map(|_| {
            let scopes = StreamScopes::builder().account_id(Uuid::now_v7()).build();
            hub.open(scopes, Arc::new(AllowAll), expiry())
        })
        .collect();
    let sent = Instant::now();

    bus.send(LiveMessage::Resync(Resync::All))?;
    let reloads = join_all(pages.iter_mut().map(async |page| {
        let frame = next_frame(page).await;
        (frame, sent.elapsed())
    }))
    .await;

    let resync = Frame::Resync(Some(vec![PageScope::Person]));
    let spread = Duration::from_secs(5);
    assert!(
        reloads
            .iter()
            .all(|(frame, after)| *frame == resync && *after <= spread)
    );
    for second in 0..spread.as_secs() {
        let pages_in_it = reloads
            .iter()
            .filter(|(_, after)| after.as_secs() == second)
            .count();
        assert!(pages_in_it <= 50, "{pages_in_it} pages in second {second}");
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn open_resyncs_when_page_was_read_before_what_hub_remembers() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let scopes = StreamScopes::builder()
        .account_id(Uuid::now_v7())
        .read_age(Some(Duration::from_secs(1)))
        .build();
    let resync = Frame::Resync(Some(vec![PageScope::Person]));

    let mut before_start = hub.open(scopes.clone(), Arc::new(AllowAll), expiry());
    assert_eq!(next_frame(&mut before_start).await, resync);

    advance(Duration::from_secs(10)).await;
    bus.send(LiveMessage::Resync(Resync::All))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    // The read's age and the 2 s margin reach exactly back to the resync.
    advance(Duration::from_secs(3)).await;
    let mut at_resync = hub.open(scopes, Arc::new(AllowAll), expiry());
    assert_eq!(next_frame(&mut at_resync).await, resync);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn stream_rechecks_access_and_drops_scopes_in_switcher_order() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let other = Uuid::now_v7();
    let account = Uuid::now_v7();
    let (check, mut calls) = check_calls();
    let mut page = hub.open(
        StreamScopes::builder()
            .account_id(account)
            .tenant_id(tenant)
            .space_id(space)
            .switcher(vec![space, other])
            .build(),
        check,
        expiry(),
    );
    let initial = check_call(&mut calls).await?;
    let switcher_scopes = [space_scope(tenant, space), space_scope(tenant, other)];
    assert!(initial.scopes.ends_with(&switcher_scopes));
    initial.answer(Ok(vec![true; 5]))?;
    bus.send(LiveMessage::Hints(vec![
        hint(Scope::All, "invalid_global"),
        hint(space_scope(Uuid::now_v7(), space), "wrong_tenant"),
        hint(space_scope(tenant, space), "host_kind"),
    ]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![
            named(PageScope::Space, "host_kind"),
            named(PageScope::Switcher { place: 0 }, "host_kind"),
        ])
    );

    bus.send(LiveMessage::Hints(vec![hint(
        space_scope(tenant, space),
        "access",
    )]))?;
    deny_switcher_space(&mut calls, &mut page, switcher_scopes).await?;
    advance(Duration::from_secs(2)).await;
    bus.send(LiveMessage::Hints(vec![
        hint(space_scope(tenant, space), "stale"),
        hint(space_scope(tenant, other), "current"),
    ]))?;
    let stale = check_call(&mut calls).await?;
    assert_eq!(stale.scopes, vec![switcher_scopes[1]]);
    assert!(page.next().now_or_never().is_none());
    stale.answer(Ok(vec![true]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Switcher { place: 1 }, "current")])
    );
    finish_after_person_denial(&bus, &mut calls, &mut page, account).await
}

#[tokio::test(start_paused = true)]
async fn stream_retries_failed_checks_before_hints_and_presence() -> Result<()> {
    let (bus, hub, stop) = start().await?;
    let mut heard = bus.subscribe().await?;
    let (check, mut calls) = check_calls();
    let tenant = Uuid::now_v7();
    let view = Uuid::now_v7();
    let person = Uuid::now_v7();
    let scope = Scope::LiveView {
        tenant_id: tenant,
        object_id: view,
    };
    let mut page = hub.open(view_scopes(tenant, view, person), check, expiry());
    let initial = check_call(&mut calls).await?;
    let update = LiveMessage::Hints(vec![hint(scope, "hidden_during_outage")]);
    bus.send(update.clone())?;
    assert_eq!(message(&mut heard).await?, update);
    initial.answer(Err(anyhow!("scope upstream unavailable")))?;
    let malformed = check_call(&mut calls).await?;
    assert!(heard.next().now_or_never().is_none());
    malformed.answer(Ok(vec![true]))?;
    let recovery = check_call(&mut calls).await?;
    assert!(heard.next().now_or_never().is_none());
    assert!(page.next().now_or_never().is_none());
    recovery.answer(Ok(vec![true; 3]))?;

    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![
            PageScope::LiveView,
            PageScope::Person,
            PageScope::Tenant
        ]))
    );
    let LiveMessage::Presence(here) = message(&mut heard).await? else {
        return Err(anyhow!("the authorized view did not announce presence"));
    };
    assert_eq!(
        (here.live_view, here.person_id, here.state),
        (view, person, PresenceState::Here)
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );
    assert_eq!(hub.viewers(view), vec![person]);

    recover_after_failed_renewal(&mut calls, &mut heard, &mut page, here, scope).await?;
    stop.cancel();
    assert_eq!(
        next_frame(&mut page).await,
        Frame::End {
            reason: EndReason::Shutdown
        }
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn hub_isolates_slow_scope_checks_and_flushes_overflow_resyncs() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let account = Uuid::now_v7();
    let (check, mut calls) = check_calls();
    let mut slow = hub.open(
        StreamScopes::builder()
            .account_id(account)
            .tenant_id(tenant)
            .space_id(space)
            .switcher(vec![space])
            .build(),
        check,
        expiry(),
    );
    let initial = check_call(&mut calls).await?;
    let mut fast = hub.open(
        StreamScopes::builder().account_id(account).build(),
        Arc::new(AllowAll),
        expiry(),
    );
    let mut burst = vec![hint(space_scope(tenant, space), "queued"); 51];
    burst.push(hint(
        Scope::Account {
            account_id: account,
        },
        "fast",
    ));
    bus.send(LiveMessage::Hints(burst))?;
    assert_eq!(
        next_frame(&mut fast).await,
        Frame::Hints(vec![named(PageScope::Person, "fast")])
    );
    initial.answer(Ok(vec![true; 4]))?;
    let recheck = check_call(&mut calls).await?;
    recheck.answer(Ok(vec![true; 4]))?;
    assert_eq!(
        next_frame(&mut slow).await,
        Frame::Resync(Some(vec![
            PageScope::Person,
            PageScope::Space,
            PageScope::Switcher { place: 0 },
            PageScope::Tenant,
        ]))
    );

    assert_timed_resync(&bus, &mut calls, &mut slow, account, tenant).await
}

#[tokio::test(start_paused = true)]
async fn stream_rechecks_access_in_coalesced_resync_before_cached_hint() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let stop = CancellationToken::new();
    let hub = Hub::start(bus.clone(), wake.clone(), stop, Settings::default()).await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let (check, mut calls) = check_calls();
    let scopes = StreamScopes::builder()
        .account_id(Uuid::now_v7())
        .tenant_id(tenant)
        .space_id(space)
        .build();
    let mut page = hub.open(scopes.clone(), check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    bus.send(own_resync(&scopes))?;
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![
            PageScope::Person,
            PageScope::Space,
            PageScope::Tenant
        ])),
    );
    let resynced = Instant::now();

    let space = space_scope(tenant, space);
    let tenant = Scope::Tenant { tenant_id: tenant };
    bus.send(LiveMessage::Hints(vec![
        hint(space, "queued"),
        access_and_resync(space),
        access_and_resync(tenant),
        hint(space, "after_access"),
    ]))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    assert!(page.next().now_or_never().is_none());
    let access = check_call(&mut calls).await?;
    assert_eq!(access.scopes, vec![space, tenant]);
    assert_timer(resynced, Duration::ZERO);
    access.answer(Ok(vec![false, true]))?;

    assert_eq!(
        next_frame(&mut page).await,
        Frame::Access {
            scope: PageScope::Space
        }
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Tenant, "access")])
    );
    let resync = check_call(&mut calls).await?;
    assert_timer(resynced, Duration::from_secs(5));
    resync.answer(Ok(vec![true; 2]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![PageScope::Tenant]))
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn stream_delivers_authorized_resync_when_new_request_arrives_during_check() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let account = Uuid::now_v7();
    let tenant = Uuid::now_v7();
    let (check, mut calls) = check_calls();
    let scopes = StreamScopes::builder()
        .account_id(account)
        .tenant_id(tenant)
        .build();
    let mut page = hub.open(scopes.clone(), check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 2]))?;
    bus.send(LiveMessage::Resync(Resync::Scopes(vec![Scope::Account {
        account_id: account,
    }])))?;
    let first = check_call(&mut calls).await?;
    bus.send(LiveMessage::Resync(Resync::Scopes(vec![Scope::Tenant {
        tenant_id: tenant,
    }])))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    first.answer(Ok(vec![true; 2]))?;

    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![PageScope::Person]))
    );
    let first_emitted = Instant::now();
    let next = check_call(&mut calls).await?;
    assert_timer(first_emitted, Duration::from_secs(5));
    bus.send(own_resync(&scopes))?;
    bus_barrier(bus.as_ref(), &wake).await?;
    next.answer(Ok(vec![true; 2]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![PageScope::Tenant]))
    );
    let second_emitted = Instant::now();
    check_call(&mut calls).await?.answer(Ok(vec![true; 2]))?;
    assert_timer(second_emitted, Duration::from_secs(5));
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Resync(Some(vec![PageScope::Person, PageScope::Tenant]))
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn stream_rechecks_view_when_unrelated_check_delays_presence_renewal() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let (started, mut announcements) = mpsc::unbounded_channel();
    bus.announcements.lock().unwrap().replace(started);
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let object_id = Uuid::now_v7();
    let view = Scope::LiveView {
        tenant_id: tenant,
        object_id,
    };
    let (check, mut calls) = check_calls();
    let mut scopes = view_scopes(tenant, object_id, Uuid::now_v7());
    scopes.space_id = Some(space);
    let mut page = hub.open(scopes, check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 4]))?;
    let (here, send_here) = expect_announcement(&mut announcements).await?;
    assert_eq!(here.state, PresenceState::Here);

    advance(Duration::from_secs(9)).await;
    let space = space_scope(tenant, space);
    bus.send(LiveMessage::Hints(vec![hint(space, "space_changed")]))?;
    let unrelated = check_call(&mut calls).await?;
    assert_eq!(unrelated.scopes, vec![space]);
    advance(Duration::from_secs(2)).await;
    let overdue = Instant::now();
    unrelated.answer(Ok(vec![true]))?;
    let renewal = check_call(&mut calls).await?;
    assert_timer(overdue, Duration::ZERO);
    assert_eq!(renewal.scopes, vec![view]);
    renewal.answer(Ok(vec![true]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Space, "space_changed")])
    );

    bus.send(LiveMessage::Hints(vec![hint(view, "access")]))?;
    check_call(&mut calls).await?.answer(Ok(vec![false]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Access {
            scope: PageScope::LiveView
        }
    );
    finish_committed_presence(&mut announcements, (here, send_here)).await
}

#[tokio::test(start_paused = true)]
async fn hub_withholds_queued_renewal_during_access_check() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let (started, mut announcements) = mpsc::unbounded_channel();
    bus.announcements.lock().unwrap().replace(started);
    let tenant_id = Uuid::now_v7();
    let object_id = Uuid::now_v7();
    let person = Uuid::now_v7();
    let view = Scope::LiveView {
        tenant_id,
        object_id,
    };
    let (check, mut calls) = check_calls();
    let mut page = hub.open(view_scopes(tenant_id, object_id, person), check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    let (here, complete_here) = expect_announcement(&mut announcements).await?;
    assert_eq!(here.state, PresenceState::Here);
    let renewal = check_call(&mut calls).await?;
    assert_eq!(renewal.scopes, vec![view]);
    renewal.answer(Ok(vec![true]))?;
    yield_now().await;

    bus.send(LiveMessage::Hints(vec![hint(view, "access")]))?;
    let access = check_call(&mut calls).await?;
    assert_eq!(access.scopes, vec![view]);
    complete_here
        .send(())
        .map_err(|()| anyhow!("the opening Here was cancelled"))?;
    await_viewers(&hub, object_id, 1).await?;
    bus_barrier(bus.as_ref(), &wake).await?;
    assert!(
        announcements.try_recv().is_err(),
        "the queued renewal cannot start while permission is unknown"
    );
    assert_eq!(hub.viewers(object_id), vec![person]);
    access.answer(Ok(vec![false]))?;

    assert_eq!(
        next_frame(&mut page).await,
        Frame::Access {
            scope: PageScope::LiveView
        }
    );
    let (leaving, complete_leave) = expect_announcement(&mut announcements).await?;
    assert_eq!(
        leaving,
        Presence {
            state: PresenceState::Leaving,
            ..here
        }
    );
    complete_leave
        .send(())
        .map_err(|()| anyhow!("Leaving was cancelled"))?;
    await_viewers(&hub, object_id, 0).await
}

#[tokio::test(start_paused = true)]
async fn hub_withholds_renewal_from_cached_view_check_after_resync() -> Result<()> {
    let mut live = PacedPresence::open().await?;
    live.check_files().await?.answer(Ok(vec![true]))?;
    live.receive_files().await;
    live.request_resync().await?;
    live.deny_view_after_paced_resync().await
}

#[tokio::test(start_paused = true)]
async fn hub_withholds_renewal_from_inflight_view_check_after_resync() -> Result<()> {
    let mut live = PacedPresence::open().await?;
    let inflight = live.check_files().await?;
    live.request_resync().await?;
    inflight.answer(Ok(vec![true]))?;
    live.receive_files().await;
    live.deny_view_after_paced_resync().await
}

#[tokio::test(start_paused = true)]
async fn stream_releases_presence_when_pending_view_check_succeeds() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let wake = EventWake::default();
    let hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let tenant_id = Uuid::now_v7();
    let object_id = Uuid::now_v7();
    let view = Scope::LiveView {
        tenant_id,
        object_id,
    };
    let (check, mut calls) = check_calls();
    let local_person = Uuid::now_v7();
    let remote_person = Uuid::now_v7();
    let remote = Presence::builder()
        .stream_id(Uuid::now_v7())
        .live_view(object_id)
        .person_id(remote_person)
        .build();
    let mut page = hub.open(
        view_scopes(tenant_id, object_id, local_person),
        check,
        expiry(),
    );
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );

    advance(Duration::from_secs(2)).await;
    bus.send(LiveMessage::Hints(vec![hint(view, "files")]))?;
    let refresh = check_call(&mut calls).await?;
    assert_eq!(refresh.scopes, vec![view]);
    bus.announce(remote.clone()).await?;
    bus_barrier(bus.as_ref(), &wake).await?;
    assert!(hub.viewers(object_id).contains(&remote_person));
    assert!(page.next().now_or_never().is_none());
    refresh.answer(Ok(vec![true]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![(
            PageScope::LiveView,
            ["files".to_owned(), "presence".to_owned()].into()
        )]),
        "a successful check releases every change held for that view"
    );

    bus.send(LiveMessage::Hints(vec![hint(view, "access")]))?;
    let access = check_call(&mut calls).await?;
    assert_denied_presence(&bus, &wake, &mut page, access, remote).await?;
    assert!(!hub.viewers(object_id).contains(&remote_person));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn stream_sends_keepalive_and_terminal_sse_while_check_is_blocked() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let stop = CancellationToken::new();
    let wake = EventWake::default();
    let hub = Hub::start(bus.clone(), wake.clone(), stop.clone(), Settings::default()).await?;
    let (check, mut calls) = check_calls();
    let page = hub.open(
        StreamScopes::builder().account_id(Uuid::now_v7()).build(),
        check,
        Utc::now() + TimeDelta::seconds(20),
    );
    let mut blocked = check_call(&mut calls).await?;
    let mut body = page.into_sse().into_response().into_body();
    let idle_since = Instant::now();
    assert_eq!(
        sse_frame(&mut body).await?.as_deref(),
        Some(": keep-alive\n\n")
    );
    assert_timer(idle_since, Duration::from_secs(15));
    assert_eq!(
        sse_event(&mut body).await?,
        ("end".to_owned(), json!({"reason":"token_expired"}))
    );
    assert!(sse_frame(&mut body).await?.is_none());
    timeout(WAIT, blocked.reply.closed()).await?;

    let (check, mut calls) = check_calls();
    let abandoned = hub.open(
        StreamScopes::builder().account_id(Uuid::now_v7()).build(),
        check,
        expiry(),
    );
    let mut blocked = check_call(&mut calls).await?;
    drop(abandoned);
    timeout(WAIT, blocked.reply.closed()).await?;

    assert_revoked_sse_scope(&bus, &hub, &wake, &stop).await
}

#[tokio::test(start_paused = true)]
async fn hub_viewers_deduplicates_people_until_last_stream_leaves_or_expires() -> Result<()> {
    let bus = Arc::new(InProcessLiveBus::new(100));
    let stop = CancellationToken::new();
    let wake = EventWake::default();
    let hub = Hub::start(bus.clone(), wake.clone(), stop, Settings::default()).await?;
    let tenant = Uuid::now_v7();
    let view = Uuid::now_v7();
    let person = Uuid::now_v7();
    let mut page = hub.open(
        view_scopes(tenant, view, person),
        Arc::new(AllowAll),
        expiry(),
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );
    let second = hub.open(
        view_scopes(tenant, view, person),
        Arc::new(AllowAll),
        expiry(),
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );
    assert_eq!(hub.viewers(view), vec![person]);
    drop(second);
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );
    assert_eq!(hub.viewers(view), vec![person]);

    let remote = Presence::builder()
        .stream_id(Uuid::now_v7())
        .person_id(Uuid::now_v7())
        .live_view(view)
        .build();
    bus.announce(remote.clone()).await?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "presence")])
    );
    advance(Duration::from_secs(25)).await;
    bus.announce(remote.clone()).await?;
    bus_barrier(bus.as_ref(), &wake).await?;
    advance(Duration::from_secs(29)).await;
    assert!(hub.viewers(view).contains(&remote.person_id));
    advance(Duration::from_secs(1)).await;
    assert_eq!(hub.viewers(view), vec![person]);
    drop(page);
    await_viewers(&hub, view, 0).await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn hub_finishes_started_presence_before_announcing_drop() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let (started, mut announcements) = mpsc::unbounded_channel();
    bus.announcements.lock().unwrap().replace(started);
    let view = Uuid::now_v7();
    let page = hub.open(
        view_scopes(Uuid::now_v7(), view, Uuid::now_v7()),
        Arc::new(AllowAll),
        expiry(),
    );
    let (here, send_here) = timeout(WAIT, announcements.recv())
        .await?
        .context("presence did not start")?;
    assert_eq!(here.state, PresenceState::Here);
    drop(page);
    yield_now().await;
    assert!(
        announcements.try_recv().is_err(),
        "Leaving waits for the started Here"
    );
    send_here
        .send(())
        .map_err(|()| anyhow!("the in-flight Here was cancelled"))?;
    let (leave, send_leave) = timeout(WAIT, announcements.recv())
        .await?
        .context("the closed stream did not leave")?;
    assert_eq!(
        leave,
        Presence {
            state: PresenceState::Leaving,
            ..here
        }
    );
    await_viewers(&hub, view, 1).await?;
    send_leave
        .send(())
        .map_err(|()| anyhow!("the in-flight Leaving was cancelled"))?;
    await_viewers(&hub, view, 0).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hub_checks_access_while_host_announce_reenters_viewers() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let tenant = Uuid::now_v7();
    let view = Uuid::now_v7();
    let person = Uuid::now_v7();
    let scopes = view_scopes(tenant, view, person);
    let account = Scope::Account {
        account_id: scopes.account_id,
    };
    let (started, did_start) = oneshot::channel();
    let (completed, mut did_complete) = oneshot::channel();
    let (resume, permit) = sync_channel::channel();
    let callback_hub = hub.clone();
    bus.on_announce.lock().unwrap().replace(Box::new(move || {
        let _ = started.send(callback_hub.viewers(view));
        // A broken callback must release the runtime workers instead of hanging the suite.
        let result = permit
            .recv_timeout(Duration::from_secs(5))
            .map(|()| callback_hub.viewers(view));
        let _ = completed.send(result);
    }));

    let (check, mut calls) = check_calls();
    let mut page = hub.open(scopes, check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    assert_eq!(timeout(WAIT, did_start).await??, Vec::<Uuid>::new());

    bus.send(LiveMessage::Hints(vec![hint(
        Scope::LiveView {
            tenant_id: tenant,
            object_id: view,
        },
        "access",
    )]))?;
    check_call(&mut calls).await?.answer(Ok(vec![false]))?;
    bus.send(LiveMessage::Hints(vec![hint(account, "access")]))?;
    let next = tokio::select! {
        result = &mut did_complete => {
            result?.context("the synchronous Host callback stalled authorization")?;
            return Err(anyhow!("the callback completed before authorization advanced"));
        }
        next = check_call(&mut calls) => next?,
    };
    assert_eq!(next.scopes, vec![account]);
    next.answer(Ok(vec![true]))?;
    resume.send(())?;
    assert_eq!(timeout(WAIT, did_complete).await???, Vec::<Uuid>::new());
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Access {
            scope: PageScope::LiveView
        }
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Person, "access")])
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn hub_wakes_local_consumers_without_republishing() -> Result<()> {
    let bus = Arc::new(InProcessLiveBus::new(100));
    let wake = EventWake::default().with_bus(bus.clone());
    let _hub = Hub::start(
        bus.clone(),
        wake.clone(),
        CancellationToken::new(),
        Settings::default(),
    )
    .await?;
    let mut heard = bus.subscribe().await?;
    bus_barrier(bus.as_ref(), &wake).await?;
    assert_eq!(message(&mut heard).await?, LiveMessage::Wake);
    let marker = Presence::builder()
        .stream_id(Uuid::now_v7())
        .person_id(Uuid::now_v7())
        .live_view(Uuid::now_v7())
        .build();
    bus.announce(marker.clone()).await?;
    assert_eq!(message(&mut heard).await?, LiveMessage::Presence(marker));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hub_releases_registry_before_notifying_reader() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let account_id = Uuid::now_v7();
    let account = Scope::Account { account_id };
    let mut page = hub.open(
        StreamScopes::builder().account_id(account_id).build(),
        Arc::new(AllowAll),
        expiry(),
    );
    bus.send(LiveMessage::Hints(vec![hint(account, "first")]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Person, "first")])
    );

    let (report, completed) = oneshot::channel();
    let reader = waker(Arc::new(ViewersOnWake {
        hub,
        report: Mutex::new(Some(report)),
    }));
    assert!(
        Pin::new(&mut page)
            .poll_next(&mut PollContext::from_waker(&reader))
            .is_pending()
    );
    bus.send(LiveMessage::Hints(vec![hint(account, "second")]))?;
    assert!(
        timeout(WAIT, completed).await??,
        "a reader wake must allow a reentrant registry read"
    );
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::Person, "second")])
    );
    Ok(())
}

#[tokio::test]
async fn hub_cancels_pending_subscription_when_stopped() -> Result<()> {
    let bus = Arc::new(SignalBus::new());
    let stop = CancellationToken::new();
    let (ready, readiness) = oneshot::channel();
    bus.subscribe_ready.lock().unwrap().replace(readiness);
    let mut startup = pin!(Hub::start(
        bus.clone(),
        EventWake::default(),
        stop.clone(),
        Settings::default()
    ));
    assert!(poll!(&mut startup).is_pending());
    stop.cancel();
    let Poll::Ready(result) = poll!(&mut startup) else {
        anyhow::bail!("stopping the Hub must release its pending subscription");
    };
    assert!(matches!(result, Err(error) if error.to_string().contains("startup cancelled")));
    assert!(
        ready.is_closed(),
        "startup drops the Host's pending readiness future"
    );

    let (ready, readiness) = oneshot::channel();
    bus.subscribe_ready.lock().unwrap().replace(readiness);
    let result = Hub::start(bus.clone(), EventWake::default(), stop, Settings::default()).await;
    assert!(matches!(result, Err(error) if error.to_string().contains("startup cancelled")));
    assert!(
        bus.subscribe_ready.lock().unwrap().is_some(),
        "an already stopped Hub does not call subscribe"
    );
    drop(ready);
    Ok(())
}

type AnnounceCall = (Presence, oneshot::Sender<()>);

struct ViewersOnWake {
    hub: Hub,
    report: Mutex<Option<oneshot::Sender<bool>>>,
}

impl ArcWake for ViewersOnWake {
    fn wake_by_ref(this: &Arc<Self>) {
        let Some(report) = this
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return;
        };
        let hub = this.hub.clone();
        let (done, finished) = sync_channel::channel();
        // Bound the reentrant read so a registry regression cannot hang the test runtime.
        thread::spawn(move || {
            hub.viewers(Uuid::nil());
            let _ = done.send(());
        });
        let _ = report.send(finished.recv_timeout(Duration::from_secs(2)).is_ok());
    }
}

struct SignalBus {
    announcements: Mutex<Option<mpsc::UnboundedSender<AnnounceCall>>>,
    on_announce: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    sender: broadcast::Sender<LiveMessage>,
    subscribe_ready: Mutex<Option<oneshot::Receiver<()>>>,
}

impl SignalBus {
    fn new() -> Self {
        Self {
            announcements: Mutex::default(),
            on_announce: Mutex::default(),
            sender: broadcast::channel(16).0,
            subscribe_ready: Mutex::default(),
        }
    }

    fn send(&self, message: LiveMessage) -> Result<()> {
        self.sender.send(message)?;
        Ok(())
    }
}

impl LiveBus for SignalBus {
    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        let on_announce = self
            .on_announce
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(on_announce) = on_announce {
            on_announce();
        }
        Box::pin(async move {
            let handler = self
                .announcements
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(handler) = handler {
                let (send, ready) = oneshot::channel();
                handler.send((presence.clone(), send))?;
                ready.await?;
            }
            self.send(LiveMessage::Presence(presence))
        })
    }

    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
    }

    fn drain<'a>(&'a self, _: &'a Database, _: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Err(anyhow!(
            "this scenario sends its signal directly"
        ))))
    }

    fn publish<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Err(anyhow!(
            "this scenario sends its signal directly"
        ))))
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        let readiness = self
            .subscribe_ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let subscription = stream::unfold(self.sender.subscribe(), |mut receiver| async move {
            let next = receiver.recv().await.ok()?;
            Some((next, receiver))
        })
        .boxed();
        Box::pin(async move {
            if let Some(readiness) = readiness {
                readiness.await?;
            }
            Ok(subscription)
        })
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(ready(self.send(LiveMessage::Wake)))
    }
}

struct CheckCall {
    reply: oneshot::Sender<Result<Vec<bool>>>,
    scopes: Vec<Scope>,
}

impl CheckCall {
    fn answer(self, result: Result<Vec<bool>>) -> Result<()> {
        self.reply
            .send(result)
            .map_err(|_| anyhow!("the scope check stopped before its answer"))
    }
}

struct CheckCalls(mpsc::UnboundedSender<CheckCall>);

impl ScopeCheck for CheckCalls {
    fn check<'a>(&'a self, scopes: &'a [Scope]) -> BoxFuture<'a, Result<Vec<bool>>> {
        Box::pin(async move {
            let (reply, result) = oneshot::channel();
            self.0.send(CheckCall {
                reply,
                scopes: scopes.to_vec(),
            })?;
            result.await?
        })
    }
}

struct PacedPresence {
    announcements: mpsc::UnboundedReceiver<AnnounceCall>,
    bus: Arc<SignalBus>,
    calls: mpsc::UnboundedReceiver<CheckCall>,
    page: LiveStream,
    resynced_at: Instant,
    scopes: StreamScopes,
    view: Scope,
    wake: EventWake,
}

impl PacedPresence {
    async fn open() -> Result<Self> {
        let bus = Arc::new(SignalBus::new());
        let wake = EventWake::default();
        let hub = Hub::start(
            bus.clone(),
            wake.clone(),
            CancellationToken::new(),
            Settings::default(),
        )
        .await?;
        let (started, mut announcements) = mpsc::unbounded_channel();
        bus.announcements
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(started);
        let tenant_id = Uuid::now_v7();
        let object_id = Uuid::now_v7();
        let view = Scope::LiveView {
            tenant_id,
            object_id,
        };
        let (check, mut calls) = check_calls();
        let scopes = view_scopes(tenant_id, object_id, Uuid::now_v7());
        let mut page = hub.open(scopes.clone(), check, expiry());
        check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
        let (opening, complete) = expect_announcement(&mut announcements).await?;
        assert_eq!(opening.state, PresenceState::Here);
        complete
            .send(())
            .map_err(|()| anyhow!("the opening Here was cancelled"))?;
        assert_eq!(
            next_frame(&mut page).await,
            Frame::Hints(vec![named(PageScope::LiveView, "presence")])
        );

        advance(Duration::from_millis(8_500)).await;
        bus.send(own_resync(&scopes))?;
        check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
        assert_eq!(
            next_frame(&mut page).await,
            Frame::Resync(Some(vec![
                PageScope::LiveView,
                PageScope::Person,
                PageScope::Tenant,
            ]))
        );
        Ok(Self {
            announcements,
            bus,
            calls,
            page,
            resynced_at: Instant::now(),
            scopes,
            view,
            wake,
        })
    }

    async fn check_files(&mut self) -> Result<CheckCall> {
        advance(Duration::from_millis(1_250)).await;
        self.bus
            .send(LiveMessage::Hints(vec![hint(self.view, "files")]))?;
        let check = check_call(&mut self.calls).await?;
        assert_eq!(check.scopes, vec![self.view]);
        Ok(check)
    }

    async fn receive_files(&mut self) {
        assert_eq!(
            next_frame(&mut self.page).await,
            Frame::Hints(vec![named(PageScope::LiveView, "files")])
        );
    }

    async fn request_resync(&self) -> Result<()> {
        self.bus.send(own_resync(&self.scopes))?;
        bus_barrier(self.bus.as_ref(), &self.wake).await?;
        assert!(self.calls.is_empty(), "the second resync remains paced");
        Ok(())
    }

    async fn deny_view_after_paced_resync(&mut self) -> Result<()> {
        // Cross the renewal deadline while the ordinary view check is still within its cache window.
        advance(Duration::from_millis(300)).await;
        let refresh = loop {
            tokio::select! {
                biased;
                announcement = expect_announcement(&mut self.announcements) => {
                    let (sent, complete) = announcement?;
                    assert_eq!(sent.state, PresenceState::Leaving, "a view check admitted before the resync cannot renew presence");
                    complete.send(()).map_err(|()| anyhow!("Leaving was cancelled"))?;
                }
                call = check_call(&mut self.calls) => break call?,
            }
        };
        assert_timer(self.resynced_at, Duration::from_secs(5));
        assert_eq!(refresh.scopes.len(), 3);
        let allowed = refresh
            .scopes
            .iter()
            .map(|scope| *scope != self.view)
            .collect::<Vec<_>>();
        assert!(allowed.contains(&false));
        refresh.answer(Ok(allowed))?;
        assert_eq!(
            next_frame(&mut self.page).await,
            Frame::Access {
                scope: PageScope::LiveView
            }
        );
        Ok(())
    }
}

fn access_and_resync(scope: Scope) -> Hint {
    Hint {
        scope,
        kinds: ["access".to_owned(), "resync".to_owned()].into(),
    }
}

async fn assert_denied_presence(
    bus: &SignalBus,
    wake: &EventWake,
    page: &mut LiveStream,
    access: CheckCall,
    remote: Presence,
) -> Result<()> {
    bus.announce(Presence {
        state: PresenceState::Leaving,
        ..remote
    })
    .await?;
    bus_barrier(bus, wake).await?;
    assert!(page.next().now_or_never().is_none());
    access.answer(Ok(vec![false]))?;
    assert_eq!(
        next_frame(page).await,
        Frame::Access {
            scope: PageScope::LiveView
        }
    );
    assert!(
        page.next().now_or_never().is_none(),
        "a denied view cannot receive queued presence"
    );
    Ok(())
}

async fn expect_announcement(
    announcements: &mut mpsc::UnboundedReceiver<AnnounceCall>,
) -> Result<AnnounceCall> {
    timeout(WAIT, announcements.recv())
        .await?
        .context("presence did not announce")
}

async fn finish_committed_presence(
    announcements: &mut mpsc::UnboundedReceiver<AnnounceCall>,
    started: AnnounceCall,
) -> Result<()> {
    let (here, send_here) = started;
    send_here
        .send(())
        .map_err(|()| anyhow!("the in-flight Here was cancelled"))?;
    let (leave, send_leave) = expect_announcement(announcements).await?;
    assert_eq!(
        leave,
        Presence {
            state: PresenceState::Leaving,
            ..here
        }
    );
    send_leave
        .send(())
        .map_err(|()| anyhow!("the in-flight Leaving was cancelled"))?;
    Ok(())
}

fn assert_timer(started: Instant, delay: Duration) {
    let elapsed = started.elapsed();
    assert!(
        (delay..=delay + Duration::from_millis(2)).contains(&elapsed),
        "The timer fired after {elapsed:?} with a {delay:?} deadline"
    );
}

async fn recover_after_failed_renewal(
    calls: &mut mpsc::UnboundedReceiver<CheckCall>,
    heard: &mut BoxStream<'static, LiveMessage>,
    page: &mut LiveStream,
    here: Presence,
    scope: Scope,
) -> Result<()> {
    let renewed_at = Instant::now();
    let renewal = check_call(calls).await?;
    assert_timer(renewed_at, Duration::from_secs(10));
    assert_eq!(renewal.scopes, vec![scope]);
    renewal.answer(Err(anyhow!("scope upstream unavailable")))?;
    let leaving = Presence {
        state: PresenceState::Leaving,
        ..here.clone()
    };
    assert_eq!(message(heard).await?, LiveMessage::Presence(leaving));
    let recovery = check_call(calls).await?;
    recovery.answer(Ok(vec![true; 3]))?;
    assert_eq!(
        next_frame(page).await,
        Frame::Resync(Some(vec![PageScope::LiveView]))
    );
    assert_eq!(message(heard).await?, LiveMessage::Presence(here));
    Ok(())
}

async fn assert_revoked_sse_scope(
    bus: &SignalBus,
    hub: &Hub,
    wake: &EventWake,
    stop: &CancellationToken,
) -> Result<()> {
    let account = Uuid::now_v7();
    let tenant = Uuid::now_v7();
    let second_space = Uuid::now_v7();
    let (check, mut calls) = check_calls();
    let scopes = StreamScopes::builder()
        .account_id(account)
        .tenant_id(tenant)
        .switcher([Uuid::now_v7(), second_space])
        .build();
    let page = hub.open(scopes.clone(), check, expiry());
    check_call(&mut calls).await?.answer(Ok(vec![true; 4]))?;
    let mut body = page.into_sse().into_response().into_body();
    bus.send(LiveMessage::Hints(vec![hint(
        Scope::Tenant { tenant_id: tenant },
        "access",
    )]))?;
    check_call(&mut calls).await?.answer(Ok(vec![false]))?;
    assert_eq!(
        sse_event(&mut body).await?,
        (
            "hint".to_owned(),
            json!({"scope":"tenant","kinds":["access"]})
        )
    );
    let files = hint(space_scope(tenant, second_space), "files");
    bus.send(LiveMessage::Hints(vec![files]))?;
    assert_eq!(
        sse_event(&mut body).await?,
        (
            "hint".to_owned(),
            json!({"scope":"switcher","at":1,"kinds":["files"]})
        )
    );
    bus.send(own_resync(&scopes))?;
    check_call(&mut calls).await?.answer(Ok(vec![true; 3]))?;
    assert_eq!(
        sse_event(&mut body).await?,
        ("resync".to_owned(), json!({"scopes":["person","switcher"]}))
    );
    let queued = hint(
        Scope::Account {
            account_id: account,
        },
        "queued",
    );
    bus.send(LiveMessage::Hints(vec![
        queued;
        Settings::default().queued_changes
            + 1
    ]))?;
    bus_barrier(bus, wake).await?;
    stop.cancel();
    assert_eq!(
        sse_event(&mut body).await?,
        ("end".to_owned(), json!({"reason":"shutdown"}))
    );
    assert!(sse_frame(&mut body).await?.is_none());
    Ok(())
}

async fn assert_timed_resync(
    bus: &SignalBus,
    calls: &mut mpsc::UnboundedReceiver<CheckCall>,
    slow: &mut LiveStream,
    account: Uuid,
    tenant: Uuid,
) -> Result<()> {
    let first_resync = Instant::now();
    bus.send(LiveMessage::Resync(Resync::Scopes(vec![Scope::Account {
        account_id: account,
    }])))?;
    bus.send(LiveMessage::Resync(Resync::Tenants(vec![tenant])))?;
    advance(Duration::from_millis(4_999)).await;
    assert!(slow.next().now_or_never().is_none());
    assert!(
        calls.try_recv().is_err(),
        "Resync stays within its five-second rate limit"
    );
    let due = check_call(calls).await?;
    assert_timer(first_resync, Duration::from_secs(5));
    due.answer(Ok(vec![true, false, true, true]))?;
    assert_eq!(
        next_frame(slow).await,
        Frame::Access {
            scope: PageScope::Space
        }
    );
    assert_eq!(
        next_frame(slow).await,
        Frame::Resync(Some(vec![
            PageScope::Person,
            PageScope::Switcher { place: 0 },
            PageScope::Tenant,
        ]))
    );
    Ok(())
}

async fn finish_after_person_denial(
    bus: &SignalBus,
    calls: &mut mpsc::UnboundedReceiver<CheckCall>,
    page: &mut LiveStream,
    account: Uuid,
) -> Result<()> {
    bus.send(LiveMessage::Hints(vec![hint(
        Scope::Account {
            account_id: account,
        },
        "access",
    )]))?;
    let person = check_call(calls).await?;
    assert_eq!(
        person.scopes,
        vec![Scope::Account {
            account_id: account
        }]
    );
    person.answer(Ok(vec![false]))?;
    assert_eq!(
        next_frame(page).await,
        Frame::End {
            reason: EndReason::ScopeLost
        }
    );
    assert!(page.next().await.is_none());
    Ok(())
}

async fn await_viewers(hub: &Hub, view: Uuid, count: usize) -> Result<()> {
    timeout(WAIT, async {
        while hub.viewers(view).len() != count {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .context("the viewer list did not reach the expected size")
}

async fn bus_barrier(bus: &dyn LiveBus, wake: &EventWake) -> Result<()> {
    let woken = wake.woken();
    tokio::pin!(woken);
    assert!(poll!(&mut woken).is_pending());
    bus.wake().await?;
    timeout(WAIT, woken).await?;
    Ok(())
}

async fn check_call(calls: &mut mpsc::UnboundedReceiver<CheckCall>) -> Result<CheckCall> {
    timeout(WAIT, calls.recv())
        .await?
        .context("the checker closed before it received its next request")
}

fn check_calls() -> (Arc<CheckCalls>, mpsc::UnboundedReceiver<CheckCall>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (Arc::new(CheckCalls(sender)), receiver)
}

async fn deny_switcher_space(
    calls: &mut mpsc::UnboundedReceiver<CheckCall>,
    page: &mut LiveStream,
    scopes: [Scope; 2],
) -> Result<()> {
    let access = check_call(calls).await?;
    assert_eq!(access.scopes, vec![scopes[0], scopes[0], scopes[1]]);
    access.answer(Ok(vec![false, false, true]))?;
    for scope in [PageScope::Space, PageScope::Switcher { place: 0 }] {
        assert_eq!(next_frame(page).await, Frame::Access { scope });
    }
    Ok(())
}

fn expiry() -> DateTime<Utc> {
    Utc::now() + TimeDelta::minutes(5)
}

fn hint(scope: Scope, kind: &str) -> Hint {
    Hint {
        scope,
        kinds: [kind.to_owned()].into(),
    }
}

fn named(scope: PageScope, kind: &str) -> (PageScope, BTreeSet<String>) {
    (scope, [kind.to_owned()].into())
}

fn space_scope(tenant_id: Uuid, space_id: Uuid) -> Scope {
    Scope::Space {
        tenant_id,
        space_id,
    }
}

async fn start() -> Result<(Arc<SignalBus>, Hub, CancellationToken)> {
    let stop = CancellationToken::new();
    let bus = Arc::new(SignalBus::new());
    let hub = Hub::start(
        bus.clone(),
        EventWake::default(),
        stop.clone(),
        Settings::default(),
    )
    .await?;
    Ok((bus, hub, stop))
}

/// A resync of a page's own scopes goes out at once; one for everyone waits out its spread.
fn own_resync(scopes: &StreamScopes) -> LiveMessage {
    let account_id = scopes.account_id;
    let mut own = vec![Scope::Account { account_id }];
    if let Some(tenant_id) = scopes.tenant_id {
        own.push(Scope::Tenant { tenant_id });
        let spaces = scopes.space_id.iter().chain(&scopes.switcher);
        own.extend(spaces.map(|&space_id| space_scope(tenant_id, space_id)));
        own.extend(scopes.live_view.as_ref().map(|view| Scope::LiveView {
            tenant_id,
            object_id: view.object_id,
        }));
    }
    LiveMessage::Resync(Resync::Scopes(own))
}

fn view_scopes(tenant: Uuid, view: Uuid, person: Uuid) -> StreamScopes {
    StreamScopes::builder()
        .account_id(Uuid::now_v7())
        .tenant_id(tenant)
        .live_view(LiveViewScope {
            object_id: view,
            person_id: person,
        })
        .build()
}

#[tokio::test(start_paused = true)]
async fn stream_suppresses_presence_when_disabled() -> Result<()> {
    let (bus, hub, _stop) = start().await?;
    let mut heard = bus.subscribe().await?;
    let tenant = Uuid::now_v7();
    let view = Uuid::now_v7();
    let mut scopes = view_scopes(tenant, view, Uuid::now_v7());
    scopes.presence = StreamPresence::Withheld;
    let mut page = hub.open(scopes, Arc::new(AllowAll), expiry());
    for _ in 0..10 {
        yield_now().await;
    }
    assert!(
        heard.next().now_or_never().is_none(),
        "withheld streams announce no presence"
    );
    bus.send(LiveMessage::Presence(Presence {
        stream_id: Uuid::now_v7(),
        live_view: view,
        person_id: Uuid::now_v7(),
        state: PresenceState::Here,
    }))?;
    bus.send(LiveMessage::Hints(vec![hint(
        Scope::LiveView {
            tenant_id: tenant,
            object_id: view,
        },
        "tasks",
    )]))?;
    assert_eq!(
        next_frame(&mut page).await,
        Frame::Hints(vec![named(PageScope::LiveView, "tasks")])
    );
    Ok(())
}
