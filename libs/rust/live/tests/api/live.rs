use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::response::IntoResponse;
use chrono::{TimeDelta, Utc};
use lorebay_core::{EventWake, Hint, Scope};
use lorebay_database::Backend;
use lorebay_live::{Frame, Hub, LiveStream, LiveViewScope, PageScope, Settings, StreamScopes};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{AllowAll, backend, commit, next_frame, sse_event, sse_frame, test_database};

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
