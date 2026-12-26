use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
#[cfg(feature = "postgres")]
use axum::response::IntoResponse;
use chrono::{TimeDelta, Utc};
use lorebay_core::{EventWake, Hint, LiveMessage, RecordRef, Scope};
#[cfg(feature = "postgres")]
use lorebay_database::Backend;
use lorebay_live::{Frame, Hub, LiveStream, LiveViewScope, PageScope, Settings, StreamScopes};
#[cfg(feature = "postgres")]
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{AllowAll, PublishError, commit, message, next_frame, test_database};
#[cfg(feature = "postgres")]
use super::helpers::{backend, sse_event, sse_frame};
use super::hints::{append, backlog_event, event, run_hints};

#[cfg(feature = "postgres")]
#[tokio::test]
async fn hint_reaches_a_stream_on_another_process() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }

    let db = test_database().await?;
    let publisher = db.bus();
    let stop = CancellationToken::new();
    let origin = Hub::start(
        publisher.clone(),
        EventWake::default(),
        stop.clone(),
        Settings::default(),
    )
    .await?;
    let hub = Hub::start(
        db.bus(),
        EventWake::default(),
        stop.clone(),
        Settings::default(),
    )
    .await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let stream = hub.open(
        StreamScopes::builder()
            .account_id(Uuid::now_v7())
            .tenant_id(tenant)
            .space_id(space)
            .switcher(vec![space])
            .build(),
        Arc::new(AllowAll),
        Utc::now() + TimeDelta::minutes(5),
    );
    let response = stream.into_sse().into_response();
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let mut body = response.into_body();

    let hint = space_hint(tenant, space, "tasks");
    commit(&db.database, publisher.as_ref(), &[hint]).await?;
    publisher.drain(&db.database, Duration::ZERO).await?;

    for scope in [
        json!({"scope": "space", "kinds": ["tasks"]}),
        json!({"scope": "switcher", "at": 0, "kinds": ["tasks"]}),
    ] {
        assert_eq!(sse_event(&mut body).await?, ("hint".to_owned(), scope));
    }
    confirm_remote_presence(&origin, &hub, tenant, space).await;
    stop.cancel();
    assert_eq!(
        sse_event(&mut body).await?,
        ("end".to_owned(), json!({"reason": "shutdown"}))
    );
    assert!(sse_frame(&mut body).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn rolled_back_write_publishes_no_hint() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let stop = CancellationToken::new();
    let hub = Hub::start(
        bus.clone(),
        EventWake::default(),
        stop.clone(),
        Settings::default(),
    )
    .await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let mut stream = hub.open(
        StreamScopes::builder()
            .account_id(Uuid::now_v7())
            .tenant_id(tenant)
            .space_id(space)
            .build(),
        Arc::new(AllowAll),
        Utc::now() + TimeDelta::minutes(5),
    );
    let rolled_back = db
        .database
        .write(async |transaction| {
            bus.publish(transaction, &[space_hint(tenant, space, "task")])
                .await?;
            Err::<(), _>(PublishError::Rollback)
        })
        .await;
    assert!(matches!(
        rolled_back,
        Err(lorebay_database::WriteError::Operation(
            PublishError::Rollback
        ))
    ));

    commit(
        &db.database,
        bus.as_ref(),
        &[space_hint(tenant, space, "goal")],
    )
    .await?;
    bus.drain(&db.database, Duration::ZERO).await?;
    assert_eq!(
        next_frame(&mut stream).await,
        Frame::Hints(vec![(PageScope::Space, ["goal".to_owned()].into())])
    );
    stop.cancel();
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_hints_the_space_an_event_names() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let wake = EventWake::default();
    let stop = CancellationToken::new();
    let hub = Hub::start(bus.clone(), wake.clone(), stop.clone(), Settings::default()).await?;
    let tenant = Uuid::now_v7();
    let space = Uuid::now_v7();
    let mut stream = hub.open(
        StreamScopes::builder()
            .account_id(Uuid::now_v7())
            .tenant_id(tenant)
            .space_id(space)
            .build(),
        Arc::new(AllowAll),
        Utc::now() + TimeDelta::minutes(5),
    );
    let mut created = event("task.created", Some(tenant), Utc::now());
    created.refs.space_id = Some(space);
    let runner = run_hints(&db, bus, wake.clone(), created.occurred_at).await?;
    append(&db.database, wake, &[created]).await?;

    let frame = next_frame(&mut stream).await;
    runner.stop().await;
    stop.cancel();
    assert_eq!(
        frame,
        Frame::Hints(vec![(PageScope::Space, ["tasks".to_owned()].into())])
    );
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_resyncs_account_and_live_view_when_skipping() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let wake = EventWake::default();
    let stop = CancellationToken::new();
    // A short pace, because the spread waits on the real clock here.
    let settings = Settings::builder()
        .reload_at_most_every(Duration::from_secs(1))
        .build();
    let hub = Hub::start(bus.clone(), wake.clone(), stop.clone(), settings).await?;
    let now = Utc::now();
    let tenant = Uuid::now_v7();
    let task = Uuid::now_v7();
    let account = Uuid::now_v7();
    let mut account_page = hub.open(
        StreamScopes::builder().account_id(account).build(),
        Arc::new(AllowAll),
        now + TimeDelta::minutes(5),
    );
    let mut view = open_view(&hub, tenant, task, Uuid::now_v7());
    assert_eq!(
        next_frame(&mut view).await,
        Frame::Hints(vec![(PageScope::LiveView, ["presence".to_owned()].into())])
    );
    let mut published = bus.subscribe().await?;

    let aged = now - TimeDelta::seconds(11);
    let mut deleted = backlog_event("account.deleted", None, aged);
    deleted.account_id = Some(account);
    let mut created = backlog_event("task.created", Some(tenant), aged);
    created.refs.space_id = Some(Uuid::now_v7());
    created.refs.record = Some(RecordRef::builder().kind("task").id(task).build());
    let runner = run_hints(&db, bus, wake.clone(), now).await?;
    append(&db.database, wake, &[deleted, created]).await?;
    let skipped = message(&mut published).await?;
    runner.stop().await;

    assert_eq!(
        skipped,
        LiveMessage::Hints(vec![Hint {
            scope: Scope::All,
            kinds: ["resync".to_owned()].into(),
        }]),
        "the bounded tenant and space list cannot cover every affected page scope"
    );
    assert_eq!(
        next_frame(&mut account_page).await,
        Frame::Resync(Some(vec![PageScope::Person]))
    );
    assert_eq!(
        after_hints(&mut view).await,
        Frame::Resync(Some(vec![
            PageScope::LiveView,
            PageScope::Person,
            PageScope::Tenant
        ]))
    );
    stop.cancel();
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_sends_own_hints_when_events_are_within_reload_after() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let wake = EventWake::default();
    let now = Utc::now();
    let created = backlog_event(
        "task.created",
        Some(Uuid::now_v7()),
        now - TimeDelta::seconds(3),
    );
    let mut published = bus.subscribe().await?;
    let runner = run_hints(&db, bus, wake.clone(), now).await?;

    append(&db.database, wake, &[created]).await?;
    let sent = message(&mut published).await?;
    runner.stop().await;

    let LiveMessage::Hints(hints) = sent else {
        panic!("{sent:?}")
    };
    assert!(!hints.is_empty());
    assert!(
        hints.iter().all(|hint| !hint.kinds.contains("resync")),
        "{hints:?}"
    );
    Ok(())
}

// A queued presence hint can go out while a resync waits out its spread.
async fn after_hints(stream: &mut LiveStream) -> Frame {
    loop {
        let frame = next_frame(stream).await;
        if !matches!(frame, Frame::Hints(_)) {
            return frame;
        }
    }
}

#[cfg(feature = "postgres")]
async fn confirm_remote_presence(origin: &Hub, receiver: &Hub, tenant: Uuid, object: Uuid) {
    let local_person = Uuid::now_v7();
    let remote_person = Uuid::now_v7();
    let mut local = open_view(receiver, tenant, object, local_person);
    let presence = Frame::Hints(vec![(PageScope::LiveView, ["presence".to_owned()].into())]);
    assert_eq!(next_frame(&mut local).await, presence);
    assert_eq!(receiver.viewers(object), vec![local_person]);

    let remote = open_view(origin, tenant, object, remote_person);
    assert_eq!(next_frame(&mut local).await, presence);
    let mut expected = vec![local_person, remote_person];
    expected.sort_unstable();
    assert_eq!(receiver.viewers(object), expected);
    drop(remote);

    assert_eq!(next_frame(&mut local).await, presence);
    assert_eq!(receiver.viewers(object), vec![local_person]);
}

fn open_view(hub: &Hub, tenant: Uuid, object: Uuid, person: Uuid) -> LiveStream {
    hub.open(
        StreamScopes::builder()
            .account_id(Uuid::now_v7())
            .tenant_id(tenant)
            .live_view(LiveViewScope {
                object_id: object,
                person_id: person,
            })
            .build(),
        Arc::new(AllowAll),
        Utc::now() + TimeDelta::minutes(5),
    )
}

fn space_hint(tenant_id: Uuid, space_id: Uuid, kind: &str) -> Hint {
    Hint {
        scope: Scope::Space {
            tenant_id,
            space_id,
        },
        kinds: [kind.to_owned()].into(),
    }
}
