use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AgentAdmissionInput, AgentIdentity, Caller, CreatedTask, Event,
    HandlerFailure, LogHandler, NewSpace, OrgRole, Position, RecordRef, Refs, ReviewerRef,
    SpaceRole, States, TaskEnding, TaskFailureInput, TaskFinishInput, TaskReason, TaskResultDraft,
    TaskResultInput, TaskState, TaskTarget, TenantKind, add_space_member, admit_named_agent,
    agent_join_code, claim_task, create_space, create_task, finish_task, people_in_tenant,
    plan_task, read_events, read_task, resolve_space,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Action, CurrentNotification, DeliveryState, EmailClass, EmailPace, EmailRule, Fields,
    InboxQuery, InboxUpdate, NotificationClass, NotificationConsumer, NotificationFacts,
    NotificationReader, RecipientDirectory, RenderContext, RenderedText, RowPlace, TypeRegistry,
    UpdateKind, core_types, list_deliveries, list_inbox, with_moment_facts,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{delivery_when, email_consumer, queue_mail};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, append_with_facts, moment, render_context,
    request_facts, run_worker, seed_directory, until, with_database, worker_settings,
};
use crate::inbox::{inbox_query, only_update, project};
use crate::pipeline::{Directory, account_event, commit_part};

mod auth_notices;

const TENANT: Uuid = Uuid::from_u128(900);
const SPACE: Uuid = Uuid::from_u128(901);
const HARBOR: Uuid = Uuid::from_u128(902);
const SAM: Uuid = Uuid::from_u128(903);
const LARK: Uuid = Uuid::from_u128(904);
const PAT: Uuid = Uuid::from_u128(905);
const TOKEN: Uuid = Uuid::from_u128(906);
const SIGN_IN: Uuid = Uuid::from_u128(907);
const LARK_ACCOUNT: Uuid = Uuid::from_u128(1);
const PAT_ACCOUNT: Uuid = Uuid::from_u128(2);
const PREFIXED_BASE: &str = "https://lorebay.example.com/team/";

#[tokio::test]
async fn spaces_added_writes_update_for_added_person() -> Result<()> {
    with_database(async |db| {
        let mut event = member_event("member.added", "AddMember", LARK, Some(SAM))?;
        event.recipients = vec![LARK];
        let (row, text) = raise_and_render(db, &event).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.space_id),
            ("spaces.added", Some("space"), Some(SPACE)),
            "an addition files under its space"
        );
        assert_eq!(text.lines, ["You were added to Annual plans by Sam"]);
        assert_eq!(
            text.action.map(|action| action.sentence),
            Some("Open Annual plans in Lorebay.".into())
        );
        assert_no_email(db, "an addition never sends email").await
    })
    .await
}

#[tokio::test]
async fn spaces_removed_writes_update_for_removed_person_only() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let mut event = member_event("member.removed", "RemoveMember", LARK, Some(SAM))?;
        event.recipients = vec![LARK, PAT];
        event.metadata = metadata(json!({"canceled_tasks": ["T-38", "T-52"]}))?;
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(row.type_key, "spaces.removed");
        let text = render(&directory, &row, None).await?;
        assert_eq!(
            text.lines,
            ["You were removed from Annual plans by Sam · T-38 and T-52 canceled"]
        );
        assert!(text.action.is_none(), "a removal offers nothing to open");
        let other = list_inbox(
            db.database.connection(),
            &inbox_query(PAT_ACCOUNT, TENANT, 10),
        )
        .await?;
        assert!(
            other.is_empty(),
            "a person who receives the removed member's goals is not told of the removal"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn spaces_removed_renders_from_kept_facts_when_space_name_is_gone() -> Result<()> {
    with_database(async |db| {
        let mut directory = directory();
        seed_directory(db, Some(TENANT), &directory).await?;
        directory.names.write().unwrap().clear();
        directory.database = Some(db.database.clone());
        let mut event = member_event("member.removed", "RemoveMember", LARK, Some(SAM))?;
        event.recipients = vec![LARK];
        let kept = BTreeMap::from([(SPACE, "Annual plans".into()), (SAM, "Sam".into())]);
        let events = append_with_facts(&db.database, &event, &kept).await?;
        let producer = Arc::new(consumer_for(&directory)?);
        db.register(producer.clone()).await?;
        let read = LogHandler::read(&*producer, &db.database, &events).await?;
        commit_part(&db.database, &producer, &events[0], &read, None).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        let text = render(&directory, &row, Some((LARK_ACCOUNT, LARK))).await?;
        assert_eq!(
            text.lines,
            ["You were removed from Annual plans by Sam"],
            "a removal still names the space after current reads no longer answer it"
        );
        Ok(())
    })
    .await
}

#[test]
fn spaces_removed_joins_canceled_task_keys() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    for (keys, words) in [
        (
            json!(["T-38"]),
            "You were removed from Annual plans by Sam · T-38 canceled",
        ),
        (
            json!(["T-38", "T-52"]),
            "You were removed from Annual plans by Sam · T-38 and T-52 canceled",
        ),
        (
            json!(["T-1", "T-2", "T-3"]),
            "You were removed from Annual plans by Sam · T-1, T-2 and T-3 canceled",
        ),
        (json!([]), "You were removed from Annual plans by Sam"),
        (
            json!(["T-38", "  ", ""]),
            "You were removed from Annual plans by Sam · T-38 canceled",
        ),
    ] {
        let mut event = member_event("member.removed", "RemoveMember", LARK, Some(SAM))?;
        event.metadata = metadata(json!({ "canceled_tasks": keys }))?;
        let notice = registry
            .types_for("member.removed", 1)
            .context("no removal type")?;
        let fields = notice.handler.fields(&event).context("no removal fields")?;
        let text = registry
            .render(
                &notice.key,
                &fields,
                &context(&directory_names(), HashMap::new())?,
            )
            .context("no removal words")?;
        assert_eq!(text.lines, [words]);
    }
    Ok(())
}

#[tokio::test]
async fn tasks_finished_failed_writes_update_filed_under_agent() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        raise(
            db,
            &directory,
            &task_event("task.finished", "FinishTask", Some("failed"))?,
        )
        .await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("tasks.finished", Some("task"), Some(HARBOR))
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(text.lines, ["Harbor's T-38 failed · Annual plans"]);
        assert_eq!(
            text.action.map(|action| action.sentence),
            Some("Open T-38 in Lorebay.".into())
        );
        let filed = |agent| {
            InboxQuery::builder()
                .account_id(LARK_ACCOUNT)
                .tenant_id(TENANT)
                .agent_id(Some(agent))
                .limit(10_u64)
                .build()
        };
        assert_eq!(
            list_inbox(db.database.connection(), &filed(HARBOR))
                .await?
                .len(),
            1,
            "a task update lists under its agent in the agent filter"
        );
        assert!(
            list_inbox(db.database.connection(), &filed(SAM))
                .await?
                .is_empty(),
            "the sponsor's own ID is not the task's agent"
        );
        assert_no_email(db, "a failed finish sends no email").await
    })
    .await
}

#[tokio::test]
async fn tasks_finished_done_writes_result_update_without_email() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        raise(
            db,
            &directory,
            &task_event("task.finished", "FinishTask", Some("done"))?,
        )
        .await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("tasks.finished", Some("result"), Some(HARBOR))
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(
            text.lines,
            ["Harbor delivered a result on T-38 · Annual plans"]
        );
        assert_eq!(
            text.action,
            Some(Action {
                sentence: "Open T-38 in Lorebay.".into(),
                link: None,
            })
        );
        assert_no_email(db, "a delivery update sends no email").await
    })
    .await
}

#[tokio::test]
async fn finish_task_delivers_result_update_and_silences_unreviewed_planned_done() -> Result<()> {
    with_database(async |db| {
        let harness = super::helpers::InboxHarness::new(db).await?;
        let owner = owner_caller(&harness);
        let (space_id, solo_space, bob_person, agent, solo_agent) =
            setup_review_spaces_and_agents(db, &harness, &owner).await?;
        let base = finish_task_scenarios(&harness, &agent, &space_id.to_string()).await?;
        let review_tasks = finish_review_notification_scenarios(
            &harness,
            (&agent, &solo_agent),
            (&space_id.to_string(), &solo_space.to_string()),
            &bob_person,
        )
        .await?;
        let events = wait_review_notification_events(db, harness.tenant).await?;
        let finished: Vec<_> = events
            .iter()
            .filter(|event| event.kind == "task.finished")
            .cloned()
            .collect();
        assert_finished_events(
            &finished,
            &harness,
            (&agent, space_id),
            (&base.0, &base.1, &base.2),
        )?;
        assert_review_notification_events(
            &events,
            &harness,
            &review_tasks,
            (space_id, solo_space, &bob_person),
        )?;
        consume_and_verify_task_updates(
            db,
            &harness,
            &owner,
            (&events, &bob_person),
            (&base.0, &base.2, &review_tasks),
        )
        .await
    })
    .await
}

async fn setup_review_spaces_and_agents(
    db: &TestDatabase,
    harness: &super::helpers::InboxHarness,
    owner: &Caller,
) -> Result<(Uuid, Uuid, String, Caller, Caller)> {
    let space_id = harness.space("alice").await?;
    let (solo, _) = harness
        .auth
        .library
        .run_write(async |write| {
            create_space(
                write,
                owner,
                NewSpace::new("Solo".to_owned(), Some("solo".to_owned()))?,
            )
            .await
        })
        .await?;
    let solo_space: Uuid = solo.id.parse()?;
    add_space_member(
        &harness.auth.library,
        owner,
        &space_id.to_string(),
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    let bob_person = people_in_tenant(db.database.connection(), &harness.tenant.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "bob")
        .context("missing Bob person")?
        .id;
    let agent = admit_task_agent(harness, owner, &space_id.to_string()).await?;
    let solo_agent = admit_task_agent(harness, owner, &solo_space.to_string()).await?;
    Ok((space_id, solo_space, bob_person, agent, solo_agent))
}

async fn wait_review_notification_events(db: &TestDatabase, tenant: Uuid) -> Result<Vec<Event>> {
    until(async || {
        let events = read_events(db.database.connection(), Position::START, 1_000)
            .await?
            .into_iter()
            .filter(|event| {
                event.tenant_id == Some(tenant)
                    && matches!(event.kind.as_str(), "task.finished" | "request.created")
            })
            .collect::<Vec<_>>();
        let finished = events.iter().filter(|e| e.kind == "task.finished").count();
        let created = events
            .iter()
            .filter(|e| e.kind == "request.created")
            .count();
        Ok((finished == 8 && created == 3).then_some(events))
    })
    .await
}

#[tokio::test]
async fn tasks_canceled_writes_update_naming_canceler() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let event = task_event("task.canceled", "CancelTask", None)?;
        let (row, text) = raise_and_render(db, &event).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("tasks.canceled", Some("task"), Some(HARBOR))
        );
        assert_eq!(text.lines, ["Sam canceled Harbor's T-38 · Annual plans"]);
        assert_no_email(db, "a canceled task sends no email").await?;

        let mut silent_cancel = task_event("task.canceled", "CancelTask", None)?;
        silent_cancel.recipients.clear();
        raise(db, &directory, &silent_cancel).await?;
        assert_eq!(
            list_inbox(
                db.database.connection(),
                &inbox_query(LARK_ACCOUNT, TENANT, 10)
            )
            .await?
            .len(),
            1,
            "an agent or sponsor cancel with no recipients adds no update"
        );
        assert_no_email(db, "a silent cancel sends no email").await
    })
    .await
}

#[tokio::test]
async fn knowledge_out_of_date_writes_update_for_proposer() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let mut event = moment(
            "knowledge.out_of_date",
            "LandKnowledge",
            metadata(json!({"agent": HARBOR}))?,
        )?;
        event.tenant_id = Some(TENANT);
        event.recipients = vec![LARK];
        event.actor = Some(
            Actor::builder()
                .kind(ActorKind::Agent)
                .person_id(SAM)
                .agent_id(Some(LARK))
                .channel(ActorChannel::Mcp)
                .build(),
        );
        event.refs = Refs::builder()
            .space_id(Some(SPACE))
            .record(Some(record("knowledge", Uuid::now_v7(), Some("launch-notes"))))
            .build();
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref()),
            ("knowledge.out_of_date", Some("knowledge"))
        );
        assert_eq!(
            row.agent_id,
            Some(HARBOR),
            "a proposal files under the agent that proposed it, not the one whose version landed"
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(
            text.lines,
            ["Your proposal on launch-notes needs redoing: another version landed first · Annual plans"]
        );
        assert_eq!(
            text.action.map(|action| action.sentence),
            Some("Open launch-notes in Lorebay.".into())
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agents_new_sign_in_writes_update_and_one_intent() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let event = sign_in_event(false)?;
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("agents.new_sign_in", Some("security"), Some(HARBOR))
        );
        let intents = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        assert_eq!(
            intents.iter().map(|intent| intent.class).collect::<Vec<_>>(),
            [EmailClass::Security],
            "a new sign-in sends one security email"
        );
        assert_eq!(
            (intents[0].purpose.as_str(), intents[0].next_attempt_at),
            ("notice", event.occurred_at),
            "the security email is due at once"
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(text.subject, "New sign-in for Harbor");
        assert_eq!(
            text.lines,
            ["New sign-in for Harbor: inkwell_cli unverified in Acme at 10:02 Berlin time on December 4, 2026."]
        );
        assert_eq!(
            text.action.as_ref().map(|action| action.sentence.as_str()),
            Some("Was this you? If not, disconnect it.")
        );
        assert_eq!(link(&text), Some("https://lorebay.example.com/team/agents?namespace=acme".into()));

        let verified = sign_in_event(true)?;
        raise(db, &directory, &verified).await?;
        let rows = list_inbox(db.database.connection(), &inbox_query(LARK_ACCOUNT, TENANT, 10)).await?;
        let row = rows.iter().find(|row| row.event_id == verified.id).context("no verified row")?;
        let text = render(&directory, row, None).await?;
        assert_eq!(
            text.lines[0],
            "New sign-in for Harbor: inkwell_cli in Acme at 10:02 Berlin time on December 4, 2026.",
            "a verified tool carries no warning"
        );
        auth_notices::check(db).await?;
        Ok(())
    })
    .await
}

#[test]
fn agents_new_sign_in_omits_link_when_namespace_slug_is_unknown() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let event = sign_in_event(true)?;
    let notice = registry
        .types_for("agent_sign_in.created", 1)
        .context("no sign-in type")?;
    let fields = notice.handler.fields(&event).context("no sign-in fields")?;
    let text = registry
        .render(
            &notice.key,
            &fields,
            &context(&directory_names(), HashMap::new())?,
        )
        .context("no sign-in words")?;
    assert_eq!(
        link(&text),
        None,
        "a namespace without a known slug cannot be linked"
    );
    assert!(
        text.action.is_some(),
        "the notice still tells the reader what to do"
    );
    let blank = HashMap::from([(TENANT, "  ".to_owned())]);
    let text = registry
        .render(&notice.key, &fields, &context(&directory_names(), blank)?)
        .context("no sign-in words")?;
    assert_eq!(link(&text), None, "a blank slug cannot be linked");
    Ok(())
}

#[tokio::test]
async fn agents_disconnected_writes_update_for_sponsor_when_someone_else_disconnected() -> Result<()>
{
    with_database(async |db| {
        let (row, text) = raise_and_render(db, &disconnect_event(Some(SAM), None)?).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("agents.disconnected", Some("org"), Some(HARBOR))
        );
        assert_eq!(text.lines, ["Sam disconnected Harbor"]);
        assert_no_email(db, "a disconnect never sends email").await
    })
    .await
}

#[tokio::test]
async fn agents_disconnected_writes_nothing_when_event_has_no_recipients() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let mut own = disconnect_event(Some(LARK), None)?;
        own.recipients = Vec::new();
        raise(db, &directory, &own).await?;
        let other = disconnect_event(Some(SAM), None)?;
        raise(db, &directory, &other).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            row.event_id, other.id,
            "a sponsor who disconnected their own agent is not told"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agents_disconnected_names_lorebay_when_event_has_no_actor() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        raise(db, &directory, &disconnect_event(None, None)?).await?;
        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        let text = render(&directory, &row, None).await?;
        assert_eq!(text.lines, ["Lorebay disconnected Harbor"]);
        Ok(())
    })
    .await
}

#[test]
fn agents_disconnected_words_only_contract_reasons() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    for (code, words) in [
        (
            Some("space_archived"),
            "Lorebay disconnected Harbor · Annual plans was archived",
        ),
        (
            Some("server_limit"),
            "Lorebay disconnected Harbor · a server limit refuses it",
        ),
        (Some("misc_unknown"), "Lorebay disconnected Harbor"),
        (None, "Lorebay disconnected Harbor"),
    ] {
        let event = disconnect_event(None, code)?;
        let notice = registry
            .types_for("agent.disconnected", 1)
            .context("no disconnect type")?;
        let fields = notice
            .handler
            .fields(&event)
            .context("no disconnect fields")?;
        let text = registry
            .render(
                &notice.key,
                &fields,
                &context(&directory_names(), HashMap::new())?,
            )
            .context("no disconnect words")?;
        assert_eq!(text.lines, [words]);
    }
    let event = disconnect_event(None, Some("space_archived"))?;
    let notice = registry
        .types_for("agent.disconnected", 1)
        .context("no disconnect type")?;
    let fields = notice
        .handler
        .fields(&event)
        .context("no disconnect fields")?;
    let text = registry
        .render(
            &notice.key,
            &fields,
            &context(&BTreeMap::new(), HashMap::new())?,
        )
        .context("no disconnect words")?;
    assert_eq!(
        text.lines,
        ["Lorebay disconnected your agent · a space you were in was archived"],
        "missing names fall back to plain words"
    );
    Ok(())
}

#[tokio::test]
async fn tokens_stopped_writes_update_without_email() -> Result<()> {
    with_database(async |db| {
        let (row, text) = raise_and_render(db, &token_event(Some("left_space"))?).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref()),
            ("tokens.stopped", Some("security"))
        );
        assert_eq!(
            text.lines,
            ["Your token Inkwell laptop stopped: you left Annual plans"]
        );
        assert_eq!(
            text.action.map(|action| action.sentence),
            Some("Open Lorebay.".into())
        );
        assert_no_email(db, "a stopped token sends no email").await
    })
    .await
}

#[test]
fn tokens_stopped_words_each_reason_code() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let named = directory_names();
    let mut unnamed = named.clone();
    unnamed.remove(&TOKEN);
    for (code, names, words) in [
        (
            Some("left_org"),
            &named,
            "Your token Inkwell laptop stopped: you left Acme",
        ),
        (
            Some("left_space"),
            &named,
            "Your token Inkwell laptop stopped: you left Annual plans",
        ),
        (
            Some("space_deleted"),
            &named,
            "Your token Inkwell laptop stopped: Annual plans was deleted",
        ),
        (
            Some("server_rule"),
            &named,
            "Your token Inkwell laptop stopped: a server rule stopped it",
        ),
        (
            Some("misc_unknown"),
            &named,
            "Your token Inkwell laptop stopped.",
        ),
        (None, &named, "Your token Inkwell laptop stopped."),
        (
            Some("server_rule"),
            &unnamed,
            "Your token stopped: a server rule stopped it",
        ),
        (Some("misc_unknown"), &unnamed, "Your token stopped."),
    ] {
        let event = token_event(code)?;
        let notice = registry
            .types_for("token.stopped", 1)
            .context("no token type")?;
        let fields = notice.handler.fields(&event).context("no token fields")?;
        let text = registry
            .render(&notice.key, &fields, &context(names, HashMap::new())?)
            .context("no token words")?;
        assert_eq!(text.lines, [words]);
    }
    Ok(())
}

#[test]
fn types_read_nothing_when_required_field_is_missing() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut sign_in = sign_in_event(true)?;
    sign_in.refs.record = None;
    let mut token = token_event(Some("left_org"))?;
    token.tenant_id = None;
    let mut task = task_event("task.canceled", "CancelTask", None)?;
    task.refs.record = None;
    let mut space = member_event("member.added", "AddMember", LARK, Some(SAM))?;
    space.refs.space_id = None;
    let mut entry = moment(
        "knowledge.out_of_date",
        "LandKnowledge",
        metadata(json!({}))?,
    )?;
    entry.refs.space_id = Some(SPACE);
    let mut disconnect = disconnect_event(None, None)?;
    disconnect.refs.record = None;
    let mut blank_task = task_event("task.canceled", "CancelTask", None)?;
    blank_task.refs.record = Some(record("task", Uuid::now_v7(), Some(" ")));
    let mut blank_entry = entry.clone();
    blank_entry.refs.record = Some(record("knowledge", Uuid::now_v7(), Some("")));
    let mut no_record = request_event("request.created")?;
    no_record.refs.record = None;
    let mut no_tenant = request_event("request.reminder_due")?;
    no_tenant.tenant_id = None;
    for event in [
        no_record,
        no_tenant,
        sign_in,
        token,
        task,
        space,
        entry,
        disconnect,
        blank_task,
        blank_entry,
    ] {
        let notice = registry.types_for(&event.kind, 1).context("no type")?;
        assert!(
            notice.handler.fields(&event).is_none(),
            "a malformed {} writes no row",
            event.kind
        );
    }
    Ok(())
}

#[test]
fn types_render_nothing_when_required_field_is_unreadable() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names(), HashMap::new())?;
    context.request = Some(Box::new(request_facts()?));
    for (key, ids, texts) in [
        ("spaces.added", &["space_id"][..], &[][..]),
        ("spaces.removed", &["space_id"], &[]),
        (
            "tasks.finished",
            &["space_id", "agent_id"],
            &["task_key", "state"],
        ),
        ("tasks.canceled", &["space_id", "agent_id"], &["task_key"]),
        ("knowledge.out_of_date", &["space_id"], &["entry_key"]),
        (
            "agents.new_sign_in",
            &["agent_id", "tenant_id", "sign_in_id"],
            &[],
        ),
        ("agents.disconnected", &["agent_id"], &[]),
        ("tokens.stopped", &["token_id", "tenant_id"], &[]),
        (
            "requests.waiting",
            &["request_id", "tenant_id"],
            &["kind", "trigger"],
        ),
        (
            "requests.reminder",
            &["request_id", "tenant_id"],
            &["kind", "at"],
        ),
    ] {
        let valid = valid_fields(key);
        assert!(
            registry
                .render(key, &Fields(valid.clone()), &context)
                .is_some(),
            "{key} renders from readable fields, so each broken field below is the only cause"
        );
        let broken = ids
            .iter()
            .flat_map(|id| [(*id, None), (*id, Some("not-a-uuid"))])
            .chain(
                texts
                    .iter()
                    .flat_map(|text| [(*text, None), (*text, Some("  "))]),
            );
        for (field, value) in broken {
            let mut fields = valid.clone();
            match value {
                Some(value) => fields.insert(field.into(), json!(value)),
                None => fields.remove(field),
            };
            assert!(
                registry.render(key, &Fields(fields), &context).is_none(),
                "{key} renders nothing when {field} is unreadable"
            );
        }
    }
    assert_malformed_optionals_render_nothing(&registry, &mut context);
    Ok(())
}

fn assert_malformed_optionals_render_nothing(registry: &TypeRegistry, context: &mut RenderContext) {
    for (key, field, reason) in [
        ("spaces.added", "actor_person_id", None),
        ("tasks.canceled", "actor_person_id", None),
        ("agents.disconnected", "actor_person_id", None),
        ("agents.disconnected", "space_id", Some("space_archived")),
        ("tokens.stopped", "space_id", Some("left_space")),
        ("requests.waiting", "space_id", None),
        ("requests.waiting", "actor_person_id", None),
        ("requests.reminder", "space_id", None),
        ("requests.reminder", "at", None),
        ("requests.waiting", "trigger", None),
    ] {
        let mut fields = valid_fields(key);
        fields.insert("reason".into(), json!(reason));
        fields.insert(field.into(), json!("not-a-uuid"));
        assert!(
            registry.render(key, &Fields(fields), context).is_none(),
            "a malformed {field} in {key} is not mistaken for an absent one"
        );
    }
    let mut unknown_state = valid_fields("tasks.finished");
    unknown_state.insert("state".into(), json!("canceled"));
    assert!(
        registry
            .render("tasks.finished", &Fields(unknown_state), context)
            .is_none(),
        "tasks.finished renders nothing for an unexpected state"
    );
    context.request = None;
    for key in ["requests.waiting", "requests.reminder"] {
        assert!(
            registry
                .render(key, &Fields(valid_fields(key)), context)
                .is_none(),
            "{key} renders nothing without the facts read at send"
        );
    }
}

fn request_event(kind: &str) -> Result<Event> {
    let mut event = moment(kind, "AskRequest", metadata(json!({"kind": "question"}))?)?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("request", Uuid::now_v7(), None)))
        .build();
    Ok(event)
}

fn valid_fields(key: &str) -> BTreeMap<String, Value> {
    let ids = |names: &[&str]| -> BTreeMap<String, Value> {
        names
            .iter()
            .map(|name| ((*name).into(), json!(Uuid::from_u128(7))))
            .collect()
    };
    let mut fields = match key {
        "spaces.added" | "spaces.removed" => ids(&["space_id"]),
        "tasks.finished" | "tasks.canceled" => ids(&["space_id", "agent_id"]),
        "knowledge.out_of_date" => ids(&["space_id"]),
        "agents.new_sign_in" => ids(&["agent_id", "tenant_id", "sign_in_id"]),
        "agents.disconnected" => ids(&["agent_id"]),
        "requests.waiting" | "requests.reminder" => ids(&["request_id", "tenant_id"]),
        _ => ids(&["token_id", "tenant_id"]),
    };
    for (name, value) in [
        ("task_key", json!("T-38")),
        ("state", json!("failed")),
        ("entry_key", json!("launch-notes")),
        ("at", json!(AT)),
        ("verified", json!(true)),
        ("kind", json!("question")),
        ("trigger", json!("created")),
    ] {
        if matches!(
            (key, name),
            ("tasks.finished" | "tasks.canceled", "task_key")
                | ("tasks.finished", "state")
                | ("knowledge.out_of_date", "entry_key")
                | ("agents.new_sign_in", "at" | "verified")
                | ("requests.waiting", "kind" | "trigger")
                | ("requests.reminder", "kind" | "at")
        ) {
            fields.insert(name.into(), value);
        }
    }
    fields
}

#[test]
fn core_catalog_registers_space_task_agent_and_token_moments() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    for (kind, key, class, update_kind, email) in catalog() {
        let notice = registry
            .types_for(kind, 1)
            .with_context(|| format!("no type for {kind}"))?;
        assert_eq!(
            registry.versions(kind),
            Some([1].as_slice()),
            "each type listens for version 1 of its moment"
        );
        assert_eq!(
            (notice.key.as_str(), notice.class),
            (key, class),
            "each moment keeps its key and email class"
        );
        assert_eq!(
            notice.update_kind,
            Some(update_kind),
            "the Inbox files each type under its kind"
        );
        assert_eq!(
            notice.email, email,
            "only the sign-in notice always sends email"
        );
        assert_eq!(
            notice.row,
            RowPlace::EventScope,
            "these moments are rows of the event's own tenant"
        );
    }
    Ok(())
}

type CatalogRow = (
    &'static str,
    &'static str,
    NotificationClass,
    UpdateKind,
    EmailRule,
);

fn catalog() -> Vec<CatalogRow> {
    let security_email = EmailRule::Always {
        phrase: "security emails".into(),
        pace: EmailPace::AtOnce,
    };
    let mut rows = activity_catalog().to_vec();
    rows.extend([
        (
            "agent_sign_in.created",
            "agents.new_sign_in",
            NotificationClass::Security,
            UpdateKind::Security,
            security_email,
        ),
        (
            "token.stopped",
            "tokens.stopped",
            NotificationClass::Transactional,
            UpdateKind::Security,
            EmailRule::Never,
        ),
    ]);
    rows
}

fn activity_catalog() -> [CatalogRow; 6] {
    let activity = NotificationClass::Activity { category: None };
    [
        ("member.added", "spaces.added", UpdateKind::Space),
        ("member.removed", "spaces.removed", UpdateKind::Space),
        ("task.finished", "tasks.finished", UpdateKind::Task),
        ("task.canceled", "tasks.canceled", UpdateKind::Task),
        (
            "knowledge.out_of_date",
            "knowledge.out_of_date",
            UpdateKind::Knowledge,
        ),
        ("agent.disconnected", "agents.disconnected", UpdateKind::Org),
    ]
    .map(|(kind, key, update_kind)| (kind, key, activity, update_kind, EmailRule::Never))
}

fn directory_names() -> BTreeMap<Uuid, String> {
    BTreeMap::from([
        (TENANT, "Acme".into()),
        (SPACE, "Annual plans".into()),
        (HARBOR, "Harbor".into()),
        (SIGN_IN, "inkwell_cli".into()),
        (SAM, "Sam".into()),
        (LARK, "Lark".into()),
        (TOKEN, "Inkwell laptop".into()),
    ])
}

fn directory() -> Directory {
    let directory = Directory {
        accounts: HashMap::from([(LARK, LARK_ACCOUNT), (PAT, PAT_ACCOUNT)]),
        slugs: HashMap::from([(TENANT, "acme".into())]),
        ..Directory::default()
    };
    *directory
        .names
        .write()
        .unwrap_or_else(PoisonError::into_inner) = directory_names().into_iter().collect();
    directory
}

fn consumer_for(directory: &Directory) -> Result<NotificationConsumer> {
    email_consumer(
        core_types(),
        directory.clone(),
        Arc::new(InProcessLiveBus::default()),
        Arc::new(TestClock::new(AT.parse()?)),
        vec![
            EmailClass::Activity,
            EmailClass::Security,
            EmailClass::Transactional,
        ],
    )
}

async fn raise(db: &TestDatabase, directory: &Directory, event: &Event) -> Result<()> {
    seed_directory(db, Some(TENANT), directory).await?;
    let producer = Arc::new(consumer_for(directory)?);
    project(db, &producer, from_ref(event)).await
}

async fn raise_and_render(db: &TestDatabase, event: &Event) -> Result<(InboxUpdate, RenderedText)> {
    let directory = directory();
    raise(db, &directory, event).await?;
    let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
    let text = render(&directory, &row, None).await?;
    Ok((row, text))
}

async fn assert_no_email(db: &TestDatabase, reason: &str) -> Result<()> {
    let deliveries = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
    assert!(deliveries.is_empty(), "{reason}");
    Ok(())
}

async fn render(
    directory: &Directory,
    row: &InboxUpdate,
    kept_for: Option<(Uuid, Uuid)>,
) -> Result<RenderedText> {
    let ids: Vec<_> = directory
        .names
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .copied()
        .collect();
    let mut names = directory.names(&ids).await?;
    if let Some((account, person)) = kept_for {
        let reader = NotificationReader::builder()
            .account_id(account)
            .tenant_id(row.tenant_id)
            .person_id(Some(person))
            .build();
        let kept = directory.moment_facts(&reader, &[row.event_id]).await?;
        names = with_moment_facts(&row.type_key, names, kept.get(&row.event_id));
    }
    let slugs = directory
        .namespace_slugs(&row.tenant_id.into_iter().collect::<Vec<_>>())
        .await?;
    TypeRegistry::new(core_types())?
        .render(
            &row.type_key,
            &row.fields,
            &context(&names, slugs.into_iter().collect())?,
        )
        .context("no renderer for the stored update")
}

fn context(names: &BTreeMap<Uuid, String>, slugs: HashMap<Uuid, String>) -> Result<RenderContext> {
    let mut context = render_context()?;
    context.web_base = Some(Url::parse(PREFIXED_BASE)?);
    context.names.clone_from(names);
    context.slugs = slugs.into_iter().collect();
    Ok(context)
}

fn link(text: &RenderedText) -> Option<String> {
    let Some(Action {
        link: Some(link), ..
    }) = &text.action
    else {
        return None;
    };
    Some(link.url.to_string())
}

fn metadata(value: Value) -> Result<serde_json::Map<String, Value>> {
    Ok(serde_json::from_value(value)?)
}

fn record(kind: &str, id: Uuid, key: Option<&str>) -> RecordRef {
    RecordRef::builder()
        .kind(kind)
        .id(id)
        .key(key.map(str::to_owned))
        .build()
}

fn person_actor(person: Uuid) -> Actor {
    Actor::builder()
        .kind(ActorKind::Person)
        .person_id(person)
        .channel(ActorChannel::Web)
        .build()
}

fn member_event(kind: &str, operation: &str, member: Uuid, actor: Option<Uuid>) -> Result<Event> {
    let mut event = moment(kind, operation, metadata(json!({}))?)?;
    event.tenant_id = Some(TENANT);
    event.actor = actor.map(person_actor);
    event.recipients = vec![member];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("person", member, None)))
        .build();
    Ok(event)
}

fn task_event(kind: &str, operation: &str, after: Option<&str>) -> Result<Event> {
    let mut event = moment(kind, operation, metadata(json!({"agent": HARBOR}))?)?;
    event.tenant_id = Some(TENANT);
    event.actor = Some(person_actor(SAM));
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("task", Uuid::now_v7(), Some("T-38"))))
        .build();
    event.states = after.map(|after| States::builder().after(Some(after.to_owned())).build());
    Ok(event)
}

fn sign_in_event(verified: bool) -> Result<Event> {
    let mut event = moment(
        "agent_sign_in.created",
        "SignInAgent",
        metadata(json!({"verified": verified}))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .record(Some(record("agent_sign_in", SIGN_IN, None)))
        .outermost(Some(record("agent", HARBOR, None)))
        .build();
    Ok(event)
}

fn disconnect_event(actor: Option<Uuid>, reason: Option<&str>) -> Result<Event> {
    let mut event = moment(
        "agent.disconnected",
        "DisconnectAgent",
        metadata(json!({ "reason": reason }))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.actor = actor.map(person_actor);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("agent", HARBOR, None)))
        .build();
    Ok(event)
}

fn token_event(reason: Option<&str>) -> Result<Event> {
    let mut event = moment(
        "token.stopped",
        "StopToken",
        metadata(json!({ "reason": reason }))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("token", TOKEN, None)))
        .build();
    Ok(event)
}

#[tokio::test]
async fn agents_new_sign_in_emails_namespace_agents_link() -> Result<()> {
    with_database(async |db| {
        let (clock, directory, event) = mailed_sign_in()?;
        seed_directory(db, Some(TENANT), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let sent = delivery_when(db, LARK_ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("the sign-in sends one email");
        };
        for part in [&email.text, &email.html] {
            assert!(
                part.contains("https://lorebay.example.com/team/agents?namespace=acme"),
                "the email links the agents page of the namespace the agent signed in to"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agents_new_sign_in_email_retries_when_slug_read_fails() -> Result<()> {
    with_database(async |db| {
        let (clock, mut directory, event) = mailed_sign_in()?;
        seed_directory(db, Some(TENANT), &directory).await?;
        directory.slugs_failure = Some(HandlerFailure {
            code: "slugs_unavailable",
            step: None,
        });
        let mut password = account_event(2)?;
        password.occurred_at = event.occurred_at;
        directory
            .addresses
            .insert(PAT_ACCOUNT, "other@example.test".into());
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(PAT_ACCOUNT, "Europe/Berlin".into());
        directory.current.insert(
            (PAT_ACCOUNT, password.id),
            CurrentNotification::Ready(NotificationFacts::default()),
        );
        queue_mail(
            db,
            core_types(),
            &directory,
            &clock,
            &[event.clone(), password],
        )
        .await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let account_mail =
            delivery_when(db, PAT_ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        let retry = delivery_when(db, LARK_ACCOUNT, |row| {
            row.reason.as_deref() == Some("core_unavailable")
        })
        .await;
        jobs.stop().await;
        account_mail?;
        assert_eq!(
            retry?.state,
            DeliveryState::Pending,
            "an unreadable slug leaves the email to retry rather than sending it without its link"
        );
        let emails = notifier.emails();
        assert_eq!(
            emails.len(),
            1,
            "a namespace's notice waits until its slug read succeeds while an account-wide email goes out"
        );
        assert_eq!(emails[0].to, "other@example.test");
        Ok(())
    })
    .await
}

fn mailed_sign_in() -> Result<(Arc<TestClock>, Directory, Event)> {
    let event = sign_in_event(false)?;
    let mut directory = directory();
    directory
        .addresses
        .insert(LARK_ACCOUNT, "member@example.test".into());
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(LARK_ACCOUNT, "Europe/Berlin".into());
    let facts = NotificationFacts::builder()
        .names(directory_names())
        .build();
    directory
        .current
        .insert((LARK_ACCOUNT, event.id), CurrentNotification::Ready(facts));
    Ok((
        Arc::new(TestClock::new(event.occurred_at)),
        directory,
        event,
    ))
}

fn owner_caller(harness: &super::helpers::InboxHarness) -> Caller {
    Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(harness.person.to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build()
}

async fn admit_task_agent(
    harness: &super::helpers::InboxHarness,
    owner: &Caller,
    space: &str,
) -> Result<Caller> {
    let agent = Caller {
        account_id: None,
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Harbor".into(),
        }),
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..owner.clone()
    };
    harness
        .auth
        .library
        .run_write(async |write| {
            let resolved = resolve_space(write.transaction(), &agent, space).await?;
            let code = agent_join_code(write.transaction(), &agent.tenant_id, &resolved.id).await?;
            write
                .begin_agent_join(&agent, &resolved.id, "Harbor", true)
                .await?;
            admit_named_agent(
                write,
                &agent,
                AgentAdmissionInput {
                    graph_changed: false,
                    agent: agent.agent.clone().context("agent identity")?,
                    code,
                    held: None,
                    now: lorebay_types::now_millis()?,
                },
            )
            .await?;
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    Ok(agent)
}

fn task_target(task: &CreatedTask) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    }
}

async fn finish_task_scenarios(
    harness: &super::helpers::InboxHarness,
    agent: &Caller,
    space: &str,
) -> Result<(CreatedTask, CreatedTask, CreatedTask)> {
    let library = &harness.auth.library;
    let direct_title = "Direct delivery".to_owned().try_into()?;
    let direct = library
        .run_write(async |write| create_task(write, agent, space, direct_title).await)
        .await?;
    let planned_title = "Planned work".to_owned().try_into()?;
    let planned = library
        .run_write(async |write| {
            plan_task(write, agent, space, direct.task_id.expose(), planned_title).await
        })
        .await?;
    library
        .run_write(async |write| claim_task(write, agent, task_target(&planned)).await)
        .await?;
    let failed_title = "Failed delivery".to_owned().try_into()?;
    let failed = library
        .run_write(async |write| create_task(write, agent, space, failed_title).await)
        .await?;

    let direct_done = done_finish_input("Delivered summary")?;
    let bare_done = TaskFinishInput::builder().ending(TaskEnding::Done).build();
    let planned_done = done_finish_input("Planned summary")?;
    let failed_input = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(
            TaskFailureInput::builder()
                .reason(TaskReason::try_from("Blocked".to_owned())?)
                .build(),
        ))
        .build();
    for (task, input) in [
        (&direct, direct_done),
        (&direct, bare_done),
        (&planned, planned_done),
        (&failed, failed_input),
    ] {
        library
            .run_write(async |write| finish_task(write, agent, task_target(task), input).await)
            .await?;
    }
    Ok((direct, planned, failed))
}

fn done_finish_input(headline: &str) -> Result<TaskFinishInput> {
    done_finish_review_input(headline, None, None)
}

fn done_finish_review_input(
    headline: &str,
    review: Option<bool>,
    reviewer: Option<String>,
) -> Result<TaskFinishInput> {
    Ok(TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some(headline.to_owned()))
                .next(Some("Complete output".to_owned()))
                .build(),
        )?))
        .review(review)
        .reviewer(reviewer.map(ReviewerRef::Id))
        .build())
}

struct ReviewNotificationTasks {
    direct_review: CreatedTask,
    direct_named: CreatedTask,
    planned_review: CreatedTask,
    solo_planned: CreatedTask,
    solo_direct: CreatedTask,
}

async fn finish_review_notification_scenarios(
    harness: &super::helpers::InboxHarness,
    (agent, solo_agent): (&Caller, &Caller),
    (space, solo_space): (&str, &str),
    bob_person: &str,
) -> Result<ReviewNotificationTasks> {
    let library = &harness.auth.library;
    let create = async |caller: &Caller, space_id: &str, title: &str| -> Result<CreatedTask> {
        let task_title = title.to_owned().try_into()?;
        Ok(library
            .run_write(async |write| create_task(write, caller, space_id, task_title).await)
            .await?)
    };
    let direct_review = create(agent, space, "Direct review").await?;
    let direct_named = create(agent, space, "Direct named review").await?;
    let root = create(agent, space, "Planned review root").await?;
    let planned_review = plan_and_claim(library, agent, space, &root, "Planned review").await?;
    let solo_root = create(solo_agent, solo_space, "Solo planned root").await?;
    let solo_planned = plan_and_claim(
        library,
        solo_agent,
        solo_space,
        &solo_root,
        "Solo planned review",
    )
    .await?;
    let solo_direct = create(solo_agent, solo_space, "Solo direct review").await?;

    let inputs = [
        done_finish_review_input("Direct review summary", Some(true), None)?,
        done_finish_review_input("Named reviewer summary", None, Some(bob_person.to_owned()))?,
        done_finish_review_input("Planned review summary", Some(true), None)?,
        done_finish_review_input("Solo planned summary", Some(true), None)?,
        done_finish_review_input("Solo direct summary", Some(true), None)?,
    ];
    let callers = [
        (agent, &direct_review),
        (agent, &direct_named),
        (agent, &planned_review),
        (solo_agent, &solo_planned),
        (solo_agent, &solo_direct),
    ];
    for ((caller, task), input) in callers.into_iter().zip(inputs) {
        library
            .run_write(async |write| finish_task(write, caller, task_target(task), input).await)
            .await?;
    }
    Ok(ReviewNotificationTasks {
        direct_review,
        direct_named,
        planned_review,
        solo_planned,
        solo_direct,
    })
}

async fn plan_and_claim(
    library: &lorebay_core::LibraryState,
    agent: &Caller,
    space: &str,
    root: &CreatedTask,
    title: &str,
) -> Result<CreatedTask> {
    let task_title = title.to_owned().try_into()?;
    let planned = library
        .run_write(async |write| {
            plan_task(write, agent, space, root.task_id.expose(), task_title).await
        })
        .await?;
    library
        .run_write(async |write| claim_task(write, agent, task_target(&planned)).await)
        .await?;
    Ok(planned)
}

fn assert_review_notification_events(
    events: &[Event],
    harness: &super::helpers::InboxHarness,
    tasks: &ReviewNotificationTasks,
    (space_id, solo_space, bob_person): (Uuid, Uuid, &str),
) -> Result<()> {
    let finished: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "task.finished")
        .cloned()
        .collect();
    for delivered in [
        &tasks.direct_review,
        &tasks.direct_named,
        &tasks.planned_review,
    ] {
        assert_eq!(
            event_by_task_key(&finished, space_id, &delivered.key)?.recipients,
            [harness.person]
        );
    }
    for no_reviewer in [&tasks.solo_planned, &tasks.solo_direct] {
        assert!(
            event_by_task_key(&finished, solo_space, &no_reviewer.key)?
                .recipients
                .is_empty()
        );
    }
    let created: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "request.created")
        .collect();
    assert_eq!(created.len(), 3);
    for event in created {
        assert_eq!(event.metadata["kind"], "result");
        assert_eq!(event.metadata["blocking"], false);
        assert_eq!(event.recipients, [bob_person.parse::<Uuid>()?]);
    }
    Ok(())
}

fn assert_finished_events(
    finished: &[Event],
    harness: &super::helpers::InboxHarness,
    (agent, space_id): (&Caller, Uuid),
    (direct, planned, failed): (&CreatedTask, &CreatedTask, &CreatedTask),
) -> Result<()> {
    let agent_id = agent.agent.as_ref().map(|identity| identity.id.as_str());
    let direct_event = event_by_task_key(finished, space_id, &direct.key)?;
    assert_eq!(direct_event.operation, "FinishTask");
    assert_eq!(
        (
            event_state(direct_event, true),
            event_state(direct_event, false),
            direct_event.refs.version,
            direct_event.metadata.get("agent").and_then(Value::as_str),
        ),
        (Some("working"), Some("done"), Some(1), agent_id)
    );
    assert_eq!(direct_event.recipients, [harness.person]);

    let planned_event = event_by_task_key(finished, space_id, &planned.key)?;
    assert_eq!(event_state(planned_event, false), Some("done"));
    assert!(planned_event.recipients.is_empty());

    let failed_event = event_by_task_key(finished, space_id, &failed.key)?;
    assert_eq!(event_state(failed_event, false), Some("failed"));
    assert_eq!(failed_event.recipients, [harness.person]);
    Ok(())
}

fn event_by_task_key<'a>(events: &'a [Event], space_id: Uuid, key: &str) -> Result<&'a Event> {
    events
        .iter()
        .find(|event| {
            event.refs.space_id == Some(space_id)
                && event
                    .refs
                    .record
                    .as_ref()
                    .and_then(|record| record.key.as_deref())
                    == Some(key)
        })
        .context("missing task.finished event")
}

fn event_state(event: &Event, before: bool) -> Option<&str> {
    let states = event.states.as_ref()?;
    if before {
        states.before.as_deref()
    } else {
        states.after.as_deref()
    }
}

async fn consume_and_verify_task_updates(
    db: &TestDatabase,
    harness: &super::helpers::InboxHarness,
    owner: &Caller,
    (events, bob_person): (&[Event], &str),
    (direct, failed, review_tasks): (&CreatedTask, &CreatedTask, &ReviewNotificationTasks),
) -> Result<()> {
    let bob_account = Uuid::from_u128(999);
    let directory = Directory {
        accounts: HashMap::from([
            (harness.person, harness.account),
            (bob_person.parse()?, bob_account),
        ]),
        slugs: HashMap::from([(harness.tenant, "team".into())]),
        database: Some(db.database.clone()),
        ..Directory::default()
    };
    let rows = project_twice(db, harness, &directory, events).await?;
    assert_eq!(rows.len(), 5);
    assert!(
        list_inbox(
            db.database.connection(),
            &inbox_query(bob_account, harness.tenant, 50),
        )
        .await?
        .is_empty(),
        "non-blocking Result requests create zero Inbox updates"
    );

    let result_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.kind.as_deref() == Some("result"))
        .collect();
    assert_eq!(result_rows.len(), 4);
    for expected in [
        direct,
        &review_tasks.direct_review,
        &review_tasks.direct_named,
        &review_tasks.planned_review,
    ] {
        let row = result_rows
            .iter()
            .copied()
            .find(|row| {
                row.fields.0.get("task_key").and_then(Value::as_str) == Some(expected.key.as_str())
            })
            .context("missing Result update for delivered or review-asked task")?;
        assert_direct_delivery_update(&directory, harness, owner, row, expected).await?;
    }
    assert_failed_update_and_no_emails(db, &directory, harness, &rows, (failed, bob_account)).await
}

async fn assert_failed_update_and_no_emails(
    db: &TestDatabase,
    directory: &Directory,
    harness: &super::helpers::InboxHarness,
    rows: &[InboxUpdate],
    (failed, bob_account): (&CreatedTask, Uuid),
) -> Result<()> {
    let failed_row = rows
        .iter()
        .find(|row| row.kind.as_deref() == Some("task"))
        .context("missing Task update for Failed task")?;
    assert_eq!(failed_row.type_key, "tasks.finished");
    let failed_text = render(
        directory,
        failed_row,
        Some((harness.account, harness.person)),
    )
    .await?;
    assert_eq!(
        failed_text.lines,
        [format!("Harbor's {} failed · alice", failed.key)]
    );
    for account in [harness.account, bob_account] {
        assert!(
            list_deliveries(db.database.connection(), account)
                .await?
                .is_empty(),
            "task finishes and non-blocking Result requests send no immediate email"
        );
    }
    Ok(())
}

async fn project_twice(
    db: &TestDatabase,
    harness: &super::helpers::InboxHarness,
    directory: &Directory,
    events: &[Event],
) -> Result<Vec<InboxUpdate>> {
    let consumer = Arc::new(consumer_for(directory)?);
    db.register(consumer.clone()).await?;
    let read = consumer.read(&db.database, events).await?;
    for event in events {
        commit_part(&db.database, &consumer, event, &read, None).await?;
    }
    let first_rows = list_inbox(
        db.database.connection(),
        &inbox_query(harness.account, harness.tenant, 50),
    )
    .await?;
    for event in events {
        commit_part(&db.database, &consumer, event, &read, None).await?;
    }
    let rows = list_inbox(
        db.database.connection(),
        &inbox_query(harness.account, harness.tenant, 50),
    )
    .await?;
    fn keys(list: &[InboxUpdate]) -> Vec<(Uuid, &str)> {
        list.iter().map(|row| (row.id, row.code.as_str())).collect()
    }
    assert_eq!(
        keys(&rows),
        keys(&first_rows),
        "replaying committed task.finished events makes no duplicate Inbox update"
    );
    Ok(rows)
}

async fn assert_direct_delivery_update(
    directory: &Directory,
    harness: &super::helpers::InboxHarness,
    owner: &Caller,
    direct_row: &InboxUpdate,
    direct: &CreatedTask,
) -> Result<()> {
    assert_eq!(direct_row.type_key, "tasks.finished");
    let direct_text = render(
        directory,
        direct_row,
        Some((harness.account, harness.person)),
    )
    .await?;
    assert_eq!(
        direct_text.lines,
        [format!(
            "Harbor delivered a result on {} · alice",
            direct.key
        )]
    );
    assert_eq!(
        direct_text.action,
        Some(Action {
            sentence: format!("Open {} in Lorebay.", direct.key),
            link: None,
        })
    );
    let stored_space = direct_row.space_id.context("missing space_id")?.to_string();
    let stored_key = direct_row
        .fields
        .0
        .get("task_key")
        .and_then(Value::as_str)
        .context("missing stored task_key")?;
    let task_read = read_task(
        &harness.auth.library,
        owner,
        &stored_space,
        stored_key,
        None,
    )
    .await?;
    assert_eq!(task_read.task.key, direct.key);
    assert_eq!(task_read.task.state, TaskState::Done);
    Ok(())
}
