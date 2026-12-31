use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, ChangeConsumer, Event, HOLDER_ACCOUNT_ID, Hint, LiveMessage,
    RecordRef, Refs, Scope,
};
use lorebay_live::{LiveHintConsumer, Settings};
use lorebay_types::Parts;
use uuid::Uuid;

use crate::helpers::{PublishError, message, test_database};

#[tokio::test]
async fn live_hint_consumer_publishes_kinds_to_related_scopes() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut receiver = bus.subscribe().await?;
    let consumer = LiveHintConsumer::new(
        bus.clone(),
        BTreeMap::new(),
        Settings::default().reload_after,
    );
    let handler = consumer
        .after_commit()
        .context("the consumer reads the log")?;
    let kinds = [
        ("task.created", "tasks"),
        ("goal.created", "goals"),
        ("file.created", "files"),
        ("space.created", "spaces"),
        ("member.created", "members"),
        ("agent.created", "agents"),
        ("comment.created", "comments"),
        ("pin.created", "pins"),
        ("figure.created", "figures"),
        ("request.created", "requests"),
        ("knowledge.created", "knowledge"),
        ("tenant.created", "tenant"),
        ("person.created", "members"),
        ("agent_sign_in.created", "agents"),
        ("host.created", "host"),
    ];
    let tenant = Uuid::now_v7();
    let (events, mut expected) = scoped_events(tenant, Utc::now());
    let tenant_events = kinds
        .iter()
        .map(|(kind, _)| event(kind, Some(tenant), Utc::now()));
    expected.insert(
        Scope::Tenant { tenant_id: tenant },
        kinds.map(|(_, kind)| kind.to_owned()).into(),
    );
    let mut events: Vec<_> = events.into_iter().chain(tenant_events).collect();
    add_deleted_tenant_event(&mut events, &mut expected);
    add_taken_back_event(&mut events, &mut expected);
    add_verdict_void_events(&mut events, &mut expected);
    db.database
        .write(async |tx| {
            let read = Parts::default();
            for event in &events {
                handler.apply(tx, event, &read, None).await?;
            }
            Ok::<_, PublishError>(())
        })
        .await?;
    handler.committed(&db.database, &events).await?;
    bus.wake().await?;

    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Hints(hints(expected)),
        "each view refreshes only the Core kinds its scopes received"
    );
    Ok(())
}

fn add_verdict_void_events(events: &mut Vec<Event>, expected: &mut ScopeKinds) {
    let tenant_id = Uuid::now_v7();
    let task_id = Uuid::now_v7();
    let space_id = Uuid::now_v7();
    let mut standalone = event("task.verdict_voided", Some(tenant_id), Utc::now());
    standalone.refs = Refs::builder()
        .space_id(Some(space_id))
        .record(Some(RecordRef::builder().kind("task").id(task_id).build()))
        .build();
    standalone
        .metadata
        .insert("request".into(), serde_json::json!(Uuid::now_v7()));
    events.push(standalone);
    expected.insert(
        Scope::Space {
            tenant_id,
            space_id,
        },
        ["requests".into(), "tasks".into()].into(),
    );
    expected.insert(
        Scope::LiveView {
            tenant_id,
            object_id: task_id,
        },
        ["requests".into(), "tasks".into()].into(),
    );

    let request_task = Uuid::now_v7();
    let mut requested = event("request.decision_voided", Some(tenant_id), Utc::now());
    requested.metadata.insert("kind".into(), "result".into());
    requested
        .metadata
        .insert("task_id".into(), serde_json::json!(request_task));
    events.push(requested);
    expected.insert(
        Scope::LiveView {
            tenant_id,
            object_id: request_task,
        },
        ["requests".into(), "tasks".into()].into(),
    );
}

fn add_deleted_tenant_event(
    events: &mut Vec<Event>,
    expected: &mut BTreeMap<Scope, BTreeSet<String>>,
) {
    let deleted_tenant = Uuid::now_v7();
    events.push(event("tenant.deleted", Some(deleted_tenant), Utc::now()));
    expected.insert(
        Scope::Tenant {
            tenant_id: deleted_tenant,
        },
        ["access".into(), "tenant".into()].into(),
    );
}

pub fn event(kind: &str, tenant: Option<Uuid>, at: DateTime<Utc>) -> Event {
    Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation("CreateRecord")
        .occurred_at(at)
        .tenant_id(tenant)
        .account_id(tenant.is_none().then(Uuid::now_v7))
        .build()
}

type ScopeKinds = BTreeMap<Scope, BTreeSet<String>>;

fn hints(scopes: ScopeKinds) -> Vec<Hint> {
    scopes
        .into_iter()
        .map(|(scope, kinds)| Hint { scope, kinds })
        .collect()
}

/// A held Not me's event wakes the holder's account, which differs from the acting person.
fn held_event(
    (kind, tenant_id, space_id): (&str, Uuid, Uuid),
    now: DateTime<Utc>,
) -> (Event, Scope) {
    let account_id = Uuid::now_v7();
    let mut held = event(kind, Some(tenant_id), now);
    held.refs = Refs::builder().space_id(Some(space_id)).build();
    held.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(Uuid::now_v7())
            .channel(ActorChannel::Web)
            .build(),
    );
    held.metadata
        .insert(HOLDER_ACCOUNT_ID.into(), account_id.to_string().into());
    (held, Scope::Account { account_id })
}

fn preview_changed(tenant: Uuid, space: Uuid, task: RecordRef, now: DateTime<Utc>) -> Event {
    let mut file = event("file_version.preview_changed", Some(tenant), now);
    file.refs = Refs::builder()
        .record(Some(
            RecordRef::builder().kind("file").id(Uuid::now_v7()).build(),
        ))
        .outermost(Some(task))
        .space_id(Some(space))
        .build();
    file
}

fn scoped_events(tenant_id: Uuid, now: DateTime<Utc>) -> ([Event; 7], ScopeKinds) {
    let space_id = Uuid::now_v7();
    let goal_id = Uuid::now_v7();
    let task_id = Uuid::now_v7();
    let goal = RecordRef::builder().kind("goal").id(goal_id).build();
    let task = RecordRef::builder().kind("task").id(task_id).build();
    let mut comment = event("comment.created", Some(tenant_id), now);
    comment.refs = Refs::builder()
        .outermost(Some(goal))
        .record(Some(task.clone()))
        .space_id(Some(space_id))
        .build();
    let file = preview_changed(tenant_id, space_id, task.clone(), now);
    let mut member = event("member.created", Some(tenant_id), now);
    member.refs = Refs::builder()
        .record(Some(task))
        .outermost(Some(
            RecordRef::builder().kind("space").id(space_id).build(),
        ))
        .space_id(Some(space_id))
        .build();
    let account_id = Uuid::now_v7();
    let mut account = event("account.deleted", None, now);
    account.account_id = Some(account_id);
    let mut opened = event("request.opened", Some(tenant_id), now);
    opened.refs = Refs::builder().space_id(Some(space_id)).build();
    let (held, holder) = held_event(("request.held", tenant_id, space_id), now);
    let taken = ("request.hold_taken_back", tenant_id, space_id);
    let (taken_back, taker) = held_event(taken, now);
    let expected = [
        (holder, ["requests".into()].into()),
        (taker, ["requests".into()].into()),
        (
            Scope::Space {
                tenant_id,
                space_id,
            },
            ["comments".into(), "files".into(), "members".into()].into(),
        ),
        (
            Scope::LiveView {
                tenant_id,
                object_id: goal_id,
            },
            ["comments".into()].into(),
        ),
        (
            Scope::LiveView {
                tenant_id,
                object_id: task_id,
            },
            ["files".into()].into(),
        ),
        (Scope::Account { account_id }, ["account".into()].into()),
    ]
    .into();
    (
        [comment, file, member, account, opened, held, taken_back],
        expected,
    )
}

fn add_taken_back_event(events: &mut Vec<Event>, expected: &mut BTreeMap<Scope, BTreeSet<String>>) {
    let taken_back = Uuid::now_v7();
    events.push(event("knowledge.taken_back", Some(taken_back), Utc::now()));
    expected.insert(
        Scope::Tenant {
            tenant_id: taken_back,
        },
        ["knowledge".into(), "requests".into()].into(),
    );
    for kind in [
        "knowledge.erased",
        "knowledge.version_erased",
        "knowledge.proposal_erased",
    ] {
        let tenant = Uuid::now_v7();
        events.push(event(kind, Some(tenant), Utc::now()));
        expected.insert(
            Scope::Tenant { tenant_id: tenant },
            [
                "feed".into(),
                "knowledge".into(),
                "pins".into(),
                "requests".into(),
            ]
            .into(),
        );
    }
}
