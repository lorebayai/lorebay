use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt, StreamExt, poll};
use lorebay_core::{EventWake, Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence, Scope};
use lorebay_database::Database;
use lorebay_live::{
    EndReason, Frame, Hub, InProcessLiveBus, LiveStream, LiveViewScope, PageScope, ScopeCheck,
    Settings, StreamScopes,
};
use sea_orm::DatabaseTransaction;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::{advance, sleep, timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{AllowAll, WAIT, next_frame};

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

type AnnounceCall = (Presence, oneshot::Sender<()>);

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
