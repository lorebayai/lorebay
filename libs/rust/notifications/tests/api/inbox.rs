use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use chrono::TimeDelta;
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt};
use lorebay_auth::display_revisions_in;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Applied, Caller, Event, KnowledgeTarget, LiveBus, LiveMessage,
    LogHandler, NewKnowledgeEntry, OrgRole, PersonRequestContent, PersonRequestSource, RecordRef,
    Scope, TenantKind, VersionedKnowledgeTarget, create_knowledge_entry, delete_knowledge_entry,
    people_in_tenant, submit_person_request,
};
use lorebay_database::Database;
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    InboxQuery, InboxUpdate, NotificationConsumer, core_types, find_update, list_deliveries,
    list_inbox, mark_read, mark_unread, parse_update_code, unread_count,
};
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    InboxHarness, TestDatabase, WAIT, append_positioned, seed_directory, take_hints, with_database,
};
use super::pipeline::{Directory, account_event, commit_part, consumer, fan_out, hints_for, run};

#[tokio::test]
async fn inbox_counts_leave_out_spaces_reader_cant_open() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let visible = harness.space("alice").await?;
        let hidden = harness.space("bob").await?;
        let (mut event, mut directory) = fan_out(1)?;
        event.tenant_id = Some(harness.tenant);
        event.recipients = vec![harness.person];
        directory.accounts = HashMap::from([(harness.person, harness.account)]);
        event.kind = "member.added".into();
        event.refs.space_id = Some(visible);
        let mut hidden_update = event.clone();
        hidden_update.id = Uuid::now_v7();
        hidden_update.refs.space_id = Some(hidden);
        let mut removed = hidden_update.clone();
        removed.id = Uuid::now_v7();
        removed.kind = "member.removed".into();
        removed.refs.record = Some(
            RecordRef::builder()
                .kind("person")
                .id(harness.person)
                .build(),
        );
        let mut account = account_event(1)?;
        account.account_id = Some(harness.account);
        let producer = consumer(
            core_types(),
            directory,
            Arc::new(InProcessLiveBus::new(100)),
            0,
        )?;
        project(db, &producer, &[event, hidden_update, removed, account]).await?;
        let (status, body) = harness.get("team", "password:alice").await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"new_work": 0, "unread": 3}));
        let (status, body) = harness.get("team", "cli_sign_in:alice").await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["code"], "caller.browser_only");
        assert_eq!(
            body["detail"],
            "This runs only in a browser signed in to http://localhost:8080."
        );
        let (status, body) = harness.get("alice", "password:bob").await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "not_found.generic");
        Ok(())
    })
    .await
}

async fn set_space_private(db: &TestDatabase, space: Uuid) -> Result<()> {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    let tx = db.database.begin_write().await?;
    tx.execute(
        Query::update()
            .table(Alias::new("space"))
            .value(Alias::new("visibility"), "private")
            .and_where(Expr::col(Alias::new("id")).eq(space)),
    )
    .await?;
    db.database.commit_write(tx).await?;
    Ok(())
}

#[tokio::test]
async fn former_owner_returned_reaches_inviter_shows_members_link_and_skips_mail() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let space = harness.space("alice").await?;
        set_space_private(db, space).await?;
        let (mut event, mut directory) = fan_out(1)?;
        let person = event.recipients[0];
        event.kind = "member.former_owner_returned".into();
        event.tenant_id = Some(harness.tenant);
        event.actor = Some(
            Actor::builder()
                .kind(ActorKind::Person)
                .person_id(harness.person)
                .channel(ActorChannel::WebApi)
                .build(),
        );
        event.recipients = vec![harness.person];
        event.refs.space_id = Some(space);
        event.refs.record = Some(RecordRef::builder().kind("person").id(person).build());
        directory.accounts = HashMap::from([(harness.person, harness.account)]);
        let producer = consumer(
            core_types(),
            directory,
            Arc::new(InProcessLiveBus::new(100)),
            0,
        )?;
        project(db, &producer, &[event]).await?;
        let row = only_update(&db.database, harness.account, harness.tenant).await?;
        assert_eq!(row.type_key, "spaces.former_owner_returned");
        assert!(
            list_deliveries(db.database.connection(), harness.account)
                .await?
                .is_empty(),
            "former-owner notice must never queue email"
        );
        let uri = format!("/namespaces/team/inbox/{}", row.code);
        let (status, shown) = harness.get_uri(&uri, "password:alice").await?;
        assert_eq!(status, StatusCode::OK, "{shown}");
        let text = shown["text"].as_str().context("text")?;
        assert!(text.contains("is back\nThey owned "), "{text}");
        assert_eq!(shown["action"]["label"], "Open Members");
        assert!(
            shown["action"]["url"]
                .as_str()
                .is_some_and(|url| url.ends_with("/members")),
            "{shown}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn registered_type_fills_the_inbox_without_a_notifier() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let visible = HashSet::new();
        let (event, directory) = fan_out(3)?;
        let tenant = event.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let consumer = consumer(core_types(), directory, bus.clone(), 0)?;
        db.register(consumer.clone()).await?;
        let events = append_positioned(database, &[event]).await?;
        let mut stream = bus.subscribe().await?;
        let jobs = run(db, consumer).await?;
        let projected = hints_for(&mut stream, "inbox", 3).await;
        jobs.stop().await;
        let accounts = [1, 2, 3].map(Uuid::from_u128);
        assert_eq!(
            projected?,
            BTreeSet::from(accounts),
            "the registered job publishes to each recorded recipient"
        );
        let updates = registered_updates(database, accounts, &events[0]).await?;

        let [owner, other, _] = accounts;
        let id = updates[0].id;
        let foreign = find_update(connection, Uuid::from_u128(4), &updates[0].code).await?;
        assert!(foreign.is_none(), "a code belongs to its recipient account");
        mark_read(database, &*bus, other, &[id]).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 1);
        assert_eq!(unread_count(connection, other, tenant, &visible).await?, 1);
        assert!(
            stream.next().now_or_never().is_none(),
            "a foreign mark publishes no change"
        );
        mark_read(database, &*bus, owner, &[id, Uuid::now_v7(), id]).await?;
        assert_inbox_hint(&mut stream, owner).await?;
        mark_read(database, &*bus, owner, &[id]).await?;
        mark_unread(database, &*bus, other, &[id]).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 0);
        assert!(
            only_update(database, owner, tenant).await?.read,
            "a repeated or foreign mark leaves the owner's choice intact"
        );
        mark_unread(database, &*bus, owner, &[id, id]).await?;
        assert_inbox_hint(&mut stream, owner).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 1);
        assert!(!only_update(database, owner, tenant).await?.read);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_read_raises_display_revision_and_sends_it_on_inbox_hint() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let harness = InboxHarness::new(db).await?;
        let account = harness.account;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let update = project_account(db, bus.clone(), account, harness.tenant).await?;
        bus.drain(database, Duration::ZERO).await?;
        let before = display_revisions_in(connection, &[account]).await?[&account];
        let mut stream = bus.subscribe().await?;

        mark_read(database, &*bus, account, &[update.id]).await?;

        let after = display_revisions_in(connection, &[account]).await?[&account];
        let message = timeout(WAIT, stream.next()).await?.context("no message")?;
        let mut hints = take_hints(message)?;
        let revision = hints.pop().context("no hint")?.take_display_revision();
        assert_eq!((after, revision), (before + 1, Some(after)));
        Ok(())
    })
    .await
}

async fn assert_inbox_hint(
    stream: &mut BoxStream<'static, LiveMessage>,
    account: Uuid,
) -> Result<()> {
    let message = timeout(WAIT, stream.next()).await?.context("no message")?;
    let sent: Vec<_> = take_hints(message)?
        .into_iter()
        .map(|hint| (hint.scope, hint.kinds))
        .collect();
    let kinds = BTreeSet::from(["display".to_owned(), "inbox".to_owned()]);
    assert_eq!(
        sent,
        [(
            Scope::Account {
                account_id: account
            },
            kinds
        )],
        "a mark publishes to the update's account"
    );
    Ok(())
}

pub(super) fn inbox_query(account_id: Uuid, tenant_id: Uuid, limit: u64) -> InboxQuery {
    InboxQuery::builder()
        .account_id(account_id)
        .tenant_id(tenant_id)
        .limit(limit)
        .build()
}

pub(super) async fn only_update(
    database: &Database,
    account: Uuid,
    tenant: Uuid,
) -> Result<InboxUpdate> {
    let mut updates = list_inbox(database.connection(), &inbox_query(account, tenant, 10)).await?;
    assert_eq!(
        updates.len(),
        1,
        "the Inbox must isolate the recipient's update"
    );
    updates.pop().context("missing update")
}

pub(super) async fn project(
    db: &TestDatabase,
    producer: &Arc<NotificationConsumer>,
    events: &[Event],
) -> Result<()> {
    db.register(producer.clone()).await?;
    let events = append_positioned(&db.database, events).await?;
    let read = producer.read(&db.database, &events).await?;
    for event in &events {
        assert_eq!(
            commit_part(&db.database, producer, event, &read, None).await?,
            Applied::Done
        );
    }
    Ok(())
}

async fn project_account(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    account: Uuid,
    tenant: Uuid,
) -> Result<InboxUpdate> {
    let producer = consumer(core_types(), Directory::default(), bus, 0)?;
    let mut event = account_event(1)?;
    event.account_id = Some(account);
    project(db, &producer, from_ref(&event)).await?;
    only_update(&db.database, account, tenant).await
}

async fn registered_updates(
    database: &Database,
    accounts: [Uuid; 3],
    event: &Event,
) -> Result<Vec<InboxUpdate>> {
    let connection = database.connection();
    let tenant = event.tenant_id.context("missing tenant")?;
    let mut updates = Vec::new();
    for account in accounts {
        assert!(list_deliveries(connection, account).await?.is_empty());
        let update = only_update(database, account, tenant).await?;
        assert_eq!(update.kind.as_deref(), Some("org"));
        assert_eq!(update.type_key, "tenancy.added_to_org");
        assert_eq!(update.event_id, event.id);
        assert_eq!(update.tenant_id, Some(tenant));
        assert!(update.person_id.is_some());
        assert!(parse_update_code(&update.code).is_some());
        let found = find_update(connection, account, &update.code).await?;
        assert_eq!(found.map(|row| row.id), Some(update.id));
        updates.push(update);
    }

    Ok(updates)
}

#[tokio::test]
async fn inbox_list_and_show_enforce_visibility_paging_and_errors() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let (visible, alice_caller, entry, producer, acct) =
            seed_inbox_list_cases(db, &harness).await?;
        let full = assert_inbox_paging(db, &harness, &producer, acct).await?;
        assert_inbox_show_and_errors(&harness, visible, &alice_caller, &entry, &full).await
    })
    .await
}

async fn seed_inbox_list_cases(
    db: &TestDatabase,
    harness: &InboxHarness,
) -> Result<(
    Uuid,
    Caller,
    lorebay_core::KnowledgeEntry,
    Arc<NotificationConsumer>,
    Event,
)> {
    let visible = harness.space("alice").await?;
    let hidden = harness.space("bob").await?;
    let alice_caller = alice_admin_caller(harness);
    let created = harness
        .auth
        .library
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &alice_caller,
                &visible.to_string(),
                NewKnowledgeEntry::new(
                    "guide.md".to_owned(),
                    None,
                    "Guide summary".to_owned(),
                    "Guide body".to_owned(),
                )?,
            )
            .await
        })
        .await?;
    let lorebay_core::KnowledgeWriteOutcome::Direct(written) = created else {
        anyhow::bail!("expected direct knowledge entry");
    };
    let entry = written.entry;
    let (producer, mut events, acct) = inbox_seed_events(harness, visible, hidden, &entry)?;
    events.push(held_answer_event(harness, hidden).await?);
    project(db, &producer, &events).await?;
    Ok((visible, alice_caller, entry, producer, acct))
}

fn alice_admin_caller(harness: &InboxHarness) -> Caller {
    Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(harness.person.to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .build()
}

async fn held_answer_event(harness: &InboxHarness, hidden: Uuid) -> Result<Event> {
    let bob = people_in_tenant(
        harness.auth.database.connection(),
        &harness.tenant.to_string(),
    )
    .await?
    .into_iter()
    .find(|p| p.username == "bob")
    .context("Bob")?;
    let caller = Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(bob.id)
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build();
    let request = harness
        .auth
        .library
        .run_write(async |write| {
            submit_person_request(
                write,
                &caller,
                PersonRequestSource::Space(&hidden.to_string()),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "handoff.md".into(),
                        None,
                        "Handoff guide".into(),
                        "Pending handoff".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let (mut event, _) = fan_out(1)?;
    event.tenant_id = Some(harness.tenant);
    event.recipients = vec![harness.person];
    event.kind = "request.answer_not_sent".into();
    event.refs.space_id = Some(hidden);
    event.refs.record = Some(
        RecordRef::builder()
            .kind("request")
            .id(request.person_request.details.id.parse::<Uuid>()?)
            .key(request.person_request.details.key.clone())
            .build(),
    );
    event.metadata =
        serde_json::from_value(json!({"reason": "removed", "holder_account_id": harness.account}))?;
    Ok(event)
}

fn inbox_seed_events(
    harness: &InboxHarness,
    visible: Uuid,
    hidden: Uuid,
    entry: &lorebay_core::KnowledgeEntry,
) -> Result<(Arc<NotificationConsumer>, Vec<Event>, Event)> {
    let entry_id: Uuid = entry.id.parse()?;
    let (mut k_event, mut directory) = fan_out(1)?;
    k_event.tenant_id = Some(harness.tenant);
    k_event.recipients = vec![harness.person];
    directory.accounts = HashMap::from([(harness.person, harness.account)]);
    k_event.kind = "knowledge.out_of_date".into();
    k_event.refs.space_id = Some(visible);
    k_event.refs.record = Some(
        RecordRef::builder()
            .kind("knowledge")
            .id(entry_id)
            .key(entry.key.clone())
            .build(),
    );
    let mut hidden_ev = k_event.clone();
    hidden_ev.id = Uuid::now_v7();
    hidden_ev.kind = "member.added".into();
    hidden_ev.refs.space_id = Some(hidden);
    hidden_ev.refs.record = None;

    let mut removed = hidden_ev.clone();
    removed.id = Uuid::now_v7();
    removed.kind = "member.removed".into();
    removed.refs.record = Some(
        RecordRef::builder()
            .kind("person")
            .id(harness.person)
            .build(),
    );
    removed.metadata = serde_json::from_value(json!({"canceled_tasks": ["T-91"]}))?;

    let mut acct = account_event(1)?;
    acct.account_id = Some(harness.account);
    let producer = consumer(
        core_types(),
        directory,
        Arc::new(InProcessLiveBus::new(100)),
        0,
    )?;
    Ok((
        producer,
        vec![k_event, hidden_ev, removed, acct.clone()],
        acct,
    ))
}

async fn assert_inbox_paging(
    db: &TestDatabase,
    harness: &InboxHarness,
    producer: &Arc<NotificationConsumer>,
    acct: Event,
) -> Result<Value> {
    // Removal and held-answer notices remain visible after space access is lost.
    let (status, page) = harness
        .get_uri("/namespaces/team/inbox?limit=2", "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK, "list failed: {page}");
    assert_eq!(page["total"], 4);
    assert_eq!(page["namespace"]["slug"], "team");
    assert_eq!(page["items"].as_array().map(Vec::len), Some(2));
    let cursor = page["next_cursor"].as_str().context("next_cursor")?;
    assert!(page["items"][0]["read"].is_boolean());

    // CLI list omits read and refuses unread filter.
    let (status, cli_page) = harness
        .get_uri("/namespaces/team/inbox", "cli_sign_in:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert!(cli_page["items"][0].get("read").is_none());
    let (status, err) = harness
        .get_uri("/namespaces/team/inbox?unread=true", "cli_sign_in:alice")
        .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "caller.browser_only");

    // Arrival between pages neither repeats nor skips items across cursor.
    let mut arrived = acct;
    arrived.id = Uuid::now_v7();
    arrived.occurred_at += TimeDelta::seconds(1);
    project(db, producer, from_ref(&arrived)).await?;
    let (status, page2) = harness
        .get_uri(
            &format!("/namespaces/team/inbox?limit=2&cursor={cursor}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page2["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(page2["next_cursor"], Value::Null);

    // Live knowledge record -> shows title/state and leaves update unread; delete -> tombstone.
    let (status, full) = harness
        .get_uri("/namespaces/team/inbox", "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    Ok(full)
}

async fn assert_inbox_show_and_errors(
    harness: &InboxHarness,
    visible: Uuid,
    alice_caller: &Caller,
    entry: &lorebay_core::KnowledgeEntry,
    full: &Value,
) -> Result<()> {
    let items = full["items"].as_array().context("items")?;
    let k_code = items
        .iter()
        .find(|i| i["kind"] == "knowledge")
        .context("missing knowledge item")?["id"]
        .as_str()
        .context("knowledge id")?;
    let (status, shown) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{k_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    let listed = items
        .iter()
        .find(|item| item["id"] == k_code)
        .context("listed knowledge")?;
    assert!(listed["short_link"].is_string());
    assert_eq!(listed["short_link"], shown["short_link"]);
    assert_eq!(shown["short_link"], shown["records"][0]["short_link"]);
    assert_eq!(shown["not_me"], Value::Null);
    assert_eq!(shown["not_me_command"], Value::Null);
    let space_slug = shown["space"]["slug"].as_str().context("space slug")?;
    assert_eq!(shown["records"][0]["key"], entry.key);
    assert_eq!(shown["records"][0]["title"], "Guide.md");
    assert_eq!(shown["records"][0]["state"], "In force");
    assert_eq!(shown["record_id"], entry.id);
    assert_eq!(
        shown["records"][0]["read_command"],
        format!(
            "lorebay knowledge show {} --space team/{space_slug}",
            entry.key
        )
    );

    // Removing the knowledge entry swaps its detail record to a tombstone without its old title.
    harness
        .auth
        .library
        .run_write(async |write| {
            delete_knowledge_entry(
                write,
                alice_caller,
                &visible.to_string(),
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::new(None, Some(entry.id.clone()))?,
                    entry.version.context("version")?,
                )?,
            )
            .await
        })
        .await?;
    assert_removed_and_error_cases(harness, k_code, &entry.key, items).await
}

async fn assert_removed_and_error_cases(
    harness: &InboxHarness,
    k_code: &str,
    entry_key: &str,
    items: &[Value],
) -> Result<()> {
    let (status, tombstone) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{k_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tombstone["records"][0]["key"], entry_key);
    assert_eq!(tombstone["records"][0]["state"], "Removed");
    assert_eq!(tombstone["record_id"], Value::Null);
    assert!(tombstone["records"][0].get("read_command").is_none());
    assert!(
        tombstone["records"][0]["title"]
            .as_str()
            .is_some_and(|title| title.starts_with("Removed by ") && title.contains(" · "))
    );

    // Space removal update shows key alone after access loss.
    let r_code = items
        .iter()
        .find(|i| i["kind"] == "space")
        .context("missing removed space item")?["id"]
        .as_str()
        .context("removed space id")?;
    let (status, lost) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{r_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lost["records"], json!([{"key": "T-91"}]));

    assert_removed_and_held_links(harness, k_code, &tombstone, items).await?;

    // Showing left counts untouched.
    let (status, counts) = harness.get("team", "password:alice").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counts["unread"], 5);

    assert_inbox_error_uris(harness).await
}

async fn assert_removed_and_held_links(
    harness: &InboxHarness,
    k_code: &str,
    tombstone: &Value,
    items: &[Value],
) -> Result<()> {
    let (status, page) = harness
        .get_uri("/namespaces/team/inbox", "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    let live_items = page["items"].as_array().context("items")?;
    assert_eq!(
        live_items
            .iter()
            .find(|item| item["id"] == k_code)
            .context("removed knowledge")?["short_link"],
        Value::Null
    );
    assert_eq!(tombstone["short_link"], Value::Null);
    let held = items
        .iter()
        .find(|item| item["kind"] == "answer")
        .context("held answer")?;
    assert_eq!(held["short_link"], Value::Null);
    let code = held["id"].as_str().context("held answer code")?;
    let (status, shown) = harness
        .get_uri(&format!("/namespaces/team/inbox/{code}"), "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["short_link"], Value::Null);
    assert_eq!(
        shown["records"].as_array().context("held records")?.len(),
        1
    );
    assert!(shown["records"][0].get("short_link").is_none());

    Ok(())
}

async fn assert_inbox_error_uris(harness: &InboxHarness) -> Result<()> {
    for (uri, expected_status, expected_code) in [
        (
            "/namespaces/team/inbox?kind=bogus",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox?after=nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox/nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox/up_zzzz",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            "/namespaces/team/inbox?space=bob",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
    ] {
        let (s, e) = harness.get_uri(uri, "password:alice").await?;
        assert_eq!(s, expected_status, "{uri}: {e}");
        assert_eq!(e["code"], expected_code, "{uri}: {e}");
    }
    Ok(())
}
