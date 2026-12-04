use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
#[cfg(feature = "postgres")]
use axum::response::IntoResponse;
use chrono::{TimeDelta, Utc};
use lorebay_core::{EventWake, Hint, Scope};
#[cfg(feature = "postgres")]
use lorebay_database::Backend;
use lorebay_live::{Frame, Hub, PageScope, StreamScopes};
#[cfg(feature = "postgres")]
use lorebay_live::{LiveStream, LiveViewScope};
#[cfg(feature = "postgres")]
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{AllowAll, PublishError, commit, next_frame, test_database};
#[cfg(feature = "postgres")]
use super::helpers::{backend, sse_event, sse_frame};
use super::hints::{append, event, run_hints};

#[cfg(feature = "postgres")]
#[tokio::test]
async fn hint_reaches_a_stream_on_another_process() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }

    let db = test_database().await?;
    let publisher = db.bus();
    let stop = CancellationToken::new();
    let origin = Hub::start(publisher.clone(), EventWake::default(), stop.clone()).await?;
    let hub = Hub::start(db.bus(), EventWake::default(), stop.clone()).await?;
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
    let hub = Hub::start(bus.clone(), EventWake::default(), stop.clone()).await?;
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
    let hub = Hub::start(bus.clone(), wake.clone(), stop.clone()).await?;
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

#[cfg(feature = "postgres")]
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
