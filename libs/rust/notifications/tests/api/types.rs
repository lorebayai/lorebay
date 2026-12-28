use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use jiff::tz::TimeZone;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, LogHandler, ProposalFacts, RecordRef, Refs, States,
};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::{Message, Value as MessageValue};
use lorebay_notifications::{
    Action, CurrentNotification, DecisionFacts, DeliveryState, EmailClass, EmailPace, EmailRule,
    Fields, GoalNoticeFacts, InboxQuery, InboxUpdate, NotificationClass, NotificationConsumer,
    NotificationFacts, NotificationReader, RecipientDirectory, RenderContext, RenderedText,
    RowPlace, TypeRegistry, UpdateKind, core_types, list_deliveries, list_inbox, with_moment_facts,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{delivery_when, email_consumer, queue_mail};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, append_with_facts, moment, named, released,
    render_context, request_facts, run_worker, seed_directory, values, with_database, worded,
    worker_settings,
};
use crate::inbox::{inbox_query, only_update, project};
use crate::pipeline::{Directory, commit_part};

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
            sentence(&text),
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
            ["You were removed from Annual plans by Sam · your agents' T-38 and T-52 canceled"]
        );
        assert_eq!(
            link(&text),
            Some("https://lorebay.example.com/team/".into()),
            "a removal leads to the reader's Home"
        );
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
            "You were removed from Annual plans by Sam · your agent's T-38 canceled",
        ),
        (
            json!(["T-38", "T-52"]),
            "You were removed from Annual plans by Sam · your agents' T-38 and T-52 canceled",
        ),
        (
            json!(["T-1", "T-2", "T-3"]),
            "You were removed from Annual plans by Sam · your agents' T-1, T-2 and T-3 canceled",
        ),
        (json!([]), "You were removed from Annual plans by Sam"),
        (
            json!(["T-38", "  ", ""]),
            "You were removed from Annual plans by Sam · your agent's T-38 canceled",
        ),
    ] {
        let mut event = member_event("member.removed", "RemoveMember", LARK, Some(SAM))?;
        event.metadata = metadata(json!({ "canceled_tasks": keys }))?;
        let notice = registry
            .types_for("member.removed", 1)
            .context("no removal type")?;
        let fields = notice.handler.fields(&event).context("no removal fields")?;
        let text = registry
            .render(&notice.key, &fields, &context(&directory_names())?)
            .context("no removal words")?;
        assert_eq!(text.lines, [words]);
    }
    Ok(())
}

#[test]
fn spaces_removed_without_actor_names_no_one() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut event = member_event("member.removed", "RemoveMember", LARK, None)?;
    event.metadata = metadata(json!({ "canceled_tasks": ["T-38"] }))?;
    let notice = registry
        .types_for("member.removed", 1)
        .context("no removal type")?;
    let fields = notice.handler.fields(&event).context("no removal fields")?;
    let text = registry
        .render(&notice.key, &fields, &context(&directory_names())?)
        .context("no removal words")?;
    assert_eq!(
        text.lines,
        ["You were removed from Annual plans · your agent's T-38 canceled"]
    );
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
        assert_eq!(sentence(&text), Some("Open T-38 in Lorebay.".into()));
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
        let action = text.action.context("delivery update action")?;
        assert_eq!(
            action.sentence.as_ref().map(Message::english),
            Some("Open T-38 in Lorebay.".into())
        );
        assert_eq!(action.link, None);
        assert_no_email(db, "a delivery update sends no email").await
    })
    .await
}

#[tokio::test]
async fn tasks_taken_over_writes_update_for_previous_person() -> Result<()> {
    with_database(async |db| {
        let mut event = task_event("task.claimed", "ClaimTask", None)?;
        event
            .metadata
            .insert("taken_from".into(), json!(LARK.to_string()));
        let (row, text) = raise_and_render(db, &event).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("tasks.taken_over", Some("task"), Some(HARBOR))
        );
        assert_eq!(text.lines, ["Harbor took over T-38 · Annual plans"]);
        assert_no_email(db, "a take over sends no email").await?;

        let plain_claim = task_event("task.claimed", "ClaimTask", None)?;
        raise(db, &directory(), &plain_claim).await?;
        assert_eq!(
            list_inbox(
                db.database.connection(),
                &inbox_query(LARK_ACCOUNT, TENANT, 10)
            )
            .await?
            .len(),
            1,
            "an ordinary claim without taken_from adds no update"
        );
        assert_no_email(db, "an ordinary claim sends no email").await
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
async fn verdict_writes_no_update_when_recipient_gave_it() -> Result<()> {
    with_database(async |db| {
        let mut event = task_event("task.declined", "DeclineTask", Some("declined"))?;
        event.actor = Some(person_actor(LARK));
        event.refs.version = Some(1);
        raise(db, &directory(), &event).await?;

        let query = inbox_query(LARK_ACCOUNT, TENANT, 10);
        let updates = list_inbox(db.database.connection(), &query).await?;
        assert!(updates.is_empty(), "nobody is told of their own act");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn tokens_stopped_reaches_recipient_who_caused_it() -> Result<()> {
    with_database(async |db| {
        let mut event = token_event(Some("left_org"))?;
        event.actor = Some(person_actor(LARK));
        raise(db, &directory(), &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(row.type_key, "tokens.stopped");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn knowledge_out_of_date_tells_proposer_of_their_agents_proposal() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let entry = Uuid::now_v7();
        directory
            .names
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(entry, "Launch notes".into());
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
            .record(Some(record("knowledge", entry, Some("launch-notes"))))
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
            ["Harbor's proposal on Launch notes needs redoing: another version landed first · Annual plans"]
        );
        assert_eq!(
            sentence(&text),
            Some("Open launch-notes in Lorebay.".into())
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn knowledge_proposal_ended_names_remover_and_opens_request() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let entry = Uuid::now_v7();
        let mut event = moment(
            "knowledge.proposal_ended",
            "DeleteKnowledgeEntry",
            metadata(json!({"proposal_request": Uuid::now_v7(), "proposal_key": "R-17"}))?,
        )?;
        event.tenant_id = Some(TENANT);
        event.recipients = vec![LARK];
        event.actor = Some(person_actor(SAM));
        event.refs = Refs::builder()
            .space_id(Some(SPACE))
            .record(Some(record("knowledge", entry, Some("K-19"))))
            .build();
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        let mut context = context(&directory_names())?;
        context
            .names
            .insert(entry, MessageValue::Text("Launch notes".into()));
        context
            .space_paths
            .insert(SPACE, "acme/annual-plans".into());
        let text = TypeRegistry::new(core_types())?
            .render(&row.type_key, &row.fields, &context)
            .context("no renderer for the stored update")?;
        assert_eq!(
            text.lines,
            ["Your change to Launch notes ended when Sam removed the entry · Annual plans"]
        );
        assert_eq!(
            link(&text),
            Some(format!("{PREFIXED_BASE}acme/annual-plans/requests/R-17"))
        );
        Ok(())
    })
    .await
}

#[test]
fn knowledge_approved_links_the_entry_path() -> Result<()> {
    let key = "knowledge.approved";
    let entry = Uuid::now_v7();
    let mut event = moment(
        key,
        "LandKnowledge",
        metadata(json!({"request": Uuid::now_v7()}))?,
    )?;
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("knowledge", entry, Some("K-1"))))
        .build();
    let registry = TypeRegistry::new(core_types())?;
    let fields = registry
        .get(key)
        .and_then(|notice| notice.handler.fields(&event))
        .context("missing approved fields")?;
    let mut context = context(&BTreeMap::from([(entry, named("Shipping policy"))]))?;
    context.space_paths.insert(SPACE, "launch".into());
    context.proposal = Some(ProposalFacts::Approved {
        path: "Guides/Shipping".into(),
    });

    let words = registry
        .render(key, &fields, &context)
        .context("missing approved notice")?;
    assert_eq!(
        link(&words).as_deref(),
        Some("https://lorebay.example.com/team/launch/knowledge/Guides/Shipping")
    );
    Ok(())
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
            ["New sign-in for Harbor: inkwell_cli unverified in Acme at 10:02 AM Berlin time on December 4, 2026."]
        );
        assert_eq!(
            sentence(&text),
            Some("Was this you? If not, disconnect it.".into())
        );
        assert_eq!(
            link(&text),
            Some(format!(
                "https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}"
            ))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agents_new_sign_in_omits_warning_when_tool_is_verified() -> Result<()> {
    with_database(async |db| {
        let (_, text) = raise_and_render(db, &sign_in_event(true)?).await?;
        assert_eq!(
            text.lines[0],
            "New sign-in for Harbor: inkwell_cli in Acme at 10:02 AM Berlin time on December 4, 2026.",
            "a verified tool carries no warning"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_sign_in_events_write_notices_and_send_email_once() -> Result<()> {
    with_database(async |db| auth_notices::check(db).await).await
}

#[tokio::test]
async fn agent_admission_events_reach_audit_log_and_inbox() -> Result<()> {
    with_database(async |db| auth_notices::check_admission_events(db).await).await
}

#[test]
fn agents_new_sign_in_links_by_id_without_slug() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let event = sign_in_event(true)?;
    let notice = registry
        .types_for("agent_sign_in.created", 1)
        .context("no sign-in type")?;
    let fields = notice.handler.fields(&event).context("no sign-in fields")?;
    let text = registry
        .render(&notice.key, &fields, &context(&directory_names())?)
        .context("no sign-in words")?;
    assert_eq!(
        link(&text),
        Some(format!(
            "https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}"
        )),
        "a namespace link uses the tenant ID and needs no slug"
    );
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
        assert_eq!(text.lines, ["Sam disconnected your agent Harbor from Acme"]);
        assert_no_email(db, "another actor's disconnect never sends email").await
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
            "a disconnect with no recipients writes no update"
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
        assert_eq!(
            text.lines,
            ["Lorebay disconnected your agent Harbor from Acme"]
        );
        Ok(())
    })
    .await
}

#[test]
fn agents_disconnected_words_only_contract_reasons() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("agent.disconnected", 1)
        .context("no disconnect type")?;
    for &(actor, code, words) in DISCONNECT_REASON_CASES {
        let event = disconnect_event(actor, code)?;
        let fields = notice
            .handler
            .fields(&event)
            .context("no disconnect fields")?;
        assert_eq!(
            notice.policy_for(&fields),
            Some(notice.default_policy()),
            "disconnects keep the Activity policy without email"
        );
        let text = registry
            .render(&notice.key, &fields, &context(&directory_names())?)
            .context("no disconnect words")?;
        assert_eq!(text.lines, [words]);
    }
    let event = disconnect_event(None, Some("space_archived"))?;
    let fields = notice
        .handler
        .fields(&event)
        .context("no disconnect fields")?;
    let text = registry
        .render(&notice.key, &fields, &context(&BTreeMap::new())?)
        .context("no disconnect words")?;
    assert_eq!(
        text.lines,
        [
            "Lorebay disconnected your agent from your organization · a space you were in was archived"
        ],
        "missing names fall back to plain words"
    );
    Ok(())
}

const DISCONNECT_REASON_CASES: &[(Option<Uuid>, Option<&str>, &str)] = &[
    (
        None,
        Some("space_archived"),
        "Lorebay disconnected your agent Harbor from Acme · Annual plans was archived",
    ),
    (
        None,
        Some("server_limit"),
        "Lorebay disconnected your agent Harbor from Acme · a server limit refuses it",
    ),
    (
        None,
        Some("misc_unknown"),
        "Lorebay disconnected your agent Harbor from Acme",
    ),
    (
        None,
        None,
        "Lorebay disconnected your agent Harbor from Acme",
    ),
    (
        Some(LARK),
        Some("server_limit"),
        "Lark disconnected your agent Harbor from Acme · a server limit refuses it",
    ),
    (
        Some(LARK),
        Some("left"),
        "Lark disconnected your agent Harbor from Acme",
    ),
    (
        Some(LARK),
        None,
        "Lark disconnected your agent Harbor from Acme",
    ),
];

#[test]
fn agents_sign_in_unused_names_every_agent() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("agent_sign_in.unused", 1)
        .context("no unused type")?;
    let mut names = directory_names();
    names.insert(PAT, named("Moss"));
    let mut missing_agent = names.clone();
    missing_agent.remove(&HARBOR);
    for (agents, names, expected_agent, owner) in [
        (vec![HARBOR, PAT], &names, None, "Harbor and Moss's sign-in"),
        (vec![], &names, None, "Your sign-in"),
        (vec![HARBOR], &missing_agent, Some(HARBOR), "Your sign-in"),
    ] {
        let event = unused_sign_in_event(&agents, "2026-12-10T23:30:00Z")?;
        assert_eq!(notice.handler.agent(&event), expected_agent);
        let fields = notice.handler.fields(&event).context("unused fields")?;
        let text = registry
            .render(&notice.key, &fields, &context(names)?)
            .context("unused words")?;
        assert_eq!(text.subject, format!("{owner} is unused"));
        assert_eq!(
            text.lines,
            [format!(
                "{owner} from inkwell_cli in Acme is unused. It disconnects Dec 11 unless it makes a call first."
            )]
        );
    }
    Ok(())
}

#[tokio::test]
async fn agents_sign_in_unused_tells_sponsor_when_it_disconnects() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let event = unused_sign_in_event(&[HARBOR], "2026-12-10T23:30:00Z")?;
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("agents.sign_in_unused", Some("security"), Some(HARBOR))
        );
        let other = list_inbox(
            db.database.connection(),
            &inbox_query(LARK_ACCOUNT, Uuid::from_u128(999), 10),
        )
        .await?;
        assert!(
            other.is_empty(),
            "the notice appears only in the sign-in's namespace"
        );
        let intents = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        assert_eq!(
            intents.iter().map(|intent| intent.class).collect::<Vec<_>>(),
            [EmailClass::Transactional]
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(text.subject, "Harbor's sign-in is unused");
        assert_eq!(
            text.lines,
            [
                "Harbor's sign-in from inkwell_cli in Acme is unused. It disconnects Dec 11 unless it makes a call first."
            ]
        );
        assert_eq!(
            text.action.as_ref().map(|action| action.sentence.is_none()),
            Some(true),
            "the button says it"
        );
        assert_eq!(
            link(&text),
            Some(format!("https://lorebay.example.com/team/agents?namespace={TENANT}"))
        );

        let mut ny = context(&directory_names())?;
        ny.zone = TimeZone::get("America/New_York")?;
        let ny_text = TypeRegistry::new(core_types())?
            .render(&row.type_key, &row.fields, &ny)
            .context("ny unused notice")?;
        assert_eq!(
            ny_text.lines,
            [
                "Harbor's sign-in from inkwell_cli in Acme is unused. It disconnects Dec 10 unless it makes a call first."
            ]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agents_sign_in_cut_off_tells_sponsor_why_it_ended() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let event = cut_off_sign_in_event(&[HARBOR])?;
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(
            (row.type_key.as_str(), row.kind.as_deref(), row.agent_id),
            ("agents.sign_in_cut_off", Some("security"), Some(HARBOR))
        );
        let other = list_inbox(
            db.database.connection(),
            &inbox_query(LARK_ACCOUNT, Uuid::from_u128(999), 10),
        )
        .await?;
        assert!(
            other.is_empty(),
            "the notice appears only in the sign-in's namespace"
        );
        let intents = list_deliveries(db.database.connection(), LARK_ACCOUNT).await?;
        assert_eq!(
            intents.iter().map(|intent| intent.class).collect::<Vec<_>>(),
            [EmailClass::Security]
        );
        assert_eq!(
            (intents[0].purpose.as_str(), intents[0].next_attempt_at),
            ("notice", event.occurred_at)
        );
        let text = render(&directory, &row, None).await?;
        assert_eq!(text.subject, "Lorebay disconnected inkwell_cli for Harbor");
        assert_eq!(
            text.lines,
            [
                "Lorebay disconnected inkwell_cli for Harbor in Acme at 10:02 AM Berlin time on December 4, 2026: its credentials were used again after being replaced."
            ]
        );
        let action = text.action.as_ref().context("cut-off action")?;
        assert_eq!(
            action.sentence.as_ref().map(Message::english),
            Some("If you still use inkwell_cli, reconnect it.".into())
        );
        assert_eq!(
            action.link.as_ref().map(|link| (link.label.english(), link.url.as_str())),
            Some((
                "Review sign-ins".into(),
                format!("https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}").as_str()
            ))
        );
        Ok(())
    })
    .await
}

#[test]
fn agents_sign_in_cut_off_names_every_agent() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("agent_sign_in.credential_reused", 1)
        .context("no cut-off type")?;
    let mut names = directory_names();
    names.insert(PAT, named("Moss"));
    let mut missing_tool = names.clone();
    missing_tool.remove(&SIGN_IN);
    let mut missing_agent = names.clone();
    missing_agent.remove(&HARBOR);
    let agents_url = format!("https://lorebay.example.com/team/agents?namespace={TENANT}");
    let harbor_url = format!("https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}");
    for (agents, names, expected_agent, named_for, tool) in [
        (
            vec![HARBOR, PAT],
            &names,
            None,
            Some("Harbor and Moss"),
            "inkwell_cli",
        ),
        (vec![], &names, None, None, "inkwell_cli"),
        (
            vec![HARBOR],
            &missing_tool,
            Some(HARBOR),
            Some("Harbor"),
            "your tool",
        ),
        (
            vec![HARBOR],
            &missing_agent,
            Some(HARBOR),
            None,
            "inkwell_cli",
        ),
    ] {
        let event = cut_off_sign_in_event(&agents)?;
        assert_eq!(notice.handler.agent(&event), expected_agent);
        let fields = notice.handler.fields(&event).context("cut-off fields")?;
        let text = registry
            .render(&notice.key, &fields, &context(names)?)
            .context("cut-off words")?;
        let suffix = named_for.map_or_else(String::new, |who| format!(" for {who}"));
        assert_eq!(text.subject, format!("Lorebay disconnected {tool}{suffix}"));
        assert_eq!(
            text.lines,
            [format!(
                "Lorebay disconnected {tool}{suffix} in Acme at 10:02 AM Berlin time on December 4, 2026: its credentials were used again after being replaced."
            )]
        );
        assert_eq!(
            sentence(&text),
            Some(format!("If you still use {tool}, reconnect it."))
        );
        let expected_url = expected_agent.map_or(&agents_url, |_| &harbor_url);
        assert_eq!(link(&text).as_deref(), Some(expected_url.as_str()));
    }
    Ok(())
}

#[test]
fn agents_sign_in_links_open_agents_page_when_agent_view_is_off() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut ctx = context(&directory_names())?;
    ctx.released = released(&[]);
    for event in [sign_in_event(false)?, cut_off_sign_in_event(&[HARBOR])?] {
        let notice = registry
            .types_for(&event.kind, 1)
            .with_context(|| format!("no type for {}", event.kind))?;
        let fields = notice.handler.fields(&event).context("sign-in fields")?;
        let text = registry
            .render(&notice.key, &fields, &ctx)
            .context("sign-in words")?;
        assert_eq!(
            link(&text),
            Some(format!(
                "https://lorebay.example.com/team/agents?namespace={TENANT}"
            )),
            "{} falls back to the agents page when agent_view is off",
            notice.key
        );
    }
    Ok(())
}

#[tokio::test]
async fn agents_space_decisions_write_one_update_for_sponsor() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        seed_directory(db, Some(TENANT), &directory).await?;
        let producer = Arc::new(consumer_for(&directory)?);
        let cases = [
            (org_declined_event()?, "agents.declined", Some("org"), "Sam declined Harbor in Acme, so Harbor can't work there."),
            (
                space_decision_event("agent.declined", "DeclineAgent", json!({"member_state": "declined", "membership_changed": true}))?,
                "agents.declined",
                Some("space"),
                "Sam declined Harbor in Annual plans, so Harbor can't work there.",
            ),
            (
                space_decision_event("agent.declined", "DeclineAgent", json!({"member_state": "declined", "membership_changed": true, "server_ok": true}))?,
                "agents.declined",
                Some("org"),
                "Sam declined Harbor in Annual plans, so Harbor can't work there.",
            ),
            (
                space_decision_event("agent.removed_from_space", "RemoveAgent", json!({"cause": "agent_removed"}))?,
                "agents.removed_from_space",
                Some("org"),
                "Sam removed Harbor from Annual plans, so Harbor can't work there.",
            ),
            (
                space_decision_event("agent.ok_given", "OkAgent", json!({"member_state": "active", "membership_changed": true}))?,
                "agents.ok_given",
                Some("space"),
                "Sam gave Harbor's OK, so Harbor can work in Annual plans.",
            ),
        ];
        let events: Vec<_> = cases.iter().map(|(event, _, _, _)| event.clone()).collect();
        project(db, &producer, &events).await?;

        let rows = list_inbox(
            db.database.connection(),
            &inbox_query(LARK_ACCOUNT, TENANT, 10),
        )
        .await?;
        assert_eq!(rows.len(), cases.len());
        for (event, key, kind, words) in &cases {
            let row = rows
                .iter()
                .find(|row| row.event_id == event.id)
                .context("missing space decision row")?;
            assert_eq!(
                (row.type_key.as_str(), row.kind.as_deref(), row.agent_id, row.space_id),
                (*key, *kind, Some(HARBOR), event.refs.space_id)
            );
            let text = render(&directory, row, None).await?;
            assert_eq!(text.lines, [*words]);
            if event.refs.space_id.is_none() {
                assert_eq!(link(&text), Some(format!("https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}")));
            } else {
                assert!(text.action.is_none());
            }
        }
        assert_no_email(db, "space decisions send no email").await
    })
    .await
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
        assert_eq!(sentence(&text), Some("Open Lorebay.".into()));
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
            .render(&notice.key, &fields, &context(names)?)
            .context("no token words")?;
        assert_eq!(text.lines, [words]);
        let url = text
            .action
            .and_then(|action| action.link)
            .map(|link| link.url);
        assert_eq!(
            url.as_ref().map(Url::as_str),
            Some("https://lorebay.example.com/team/settings/tokens")
        );
    }
    Ok(())
}

#[test]
fn types_read_nothing_when_required_field_is_missing() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut missing_record = vec![
        sign_in_event(true)?,
        task_event("task.canceled", "CancelTask", None)?,
        disconnect_event(None, None)?,
        request_event("request.created")?,
        unused_sign_in_event(&[HARBOR], "2026-12-10T23:30:00Z")?,
        cut_off_sign_in_event(&[HARBOR])?,
    ];
    for event in &mut missing_record {
        event.refs.record = None;
    }
    let mut token = token_event(Some("left_org"))?;
    token.tenant_id = None;
    let mut space = member_event("member.added", "AddMember", LARK, Some(SAM))?;
    space.refs.space_id = None;
    let mut entry = moment(
        "knowledge.out_of_date",
        "LandKnowledge",
        metadata(json!({}))?,
    )?;
    entry.refs.space_id = Some(SPACE);
    let mut blank_task = task_event("task.canceled", "CancelTask", None)?;
    blank_task.refs.record = Some(record("task", Uuid::now_v7(), Some(" ")));
    let mut blank_entry = entry.clone();
    blank_entry.refs.record = Some(record("knowledge", Uuid::now_v7(), Some("")));
    let mut no_tenant = request_event("request.reminder_due")?;
    no_tenant.tenant_id = None;
    let mut missing_location = vec![
        space_decision_event("agent.declined", "DeclineAgent", json!({}))?,
        space_decision_event("agent.removed_from_space", "RemoveAgent", json!({}))?,
        space_decision_event("agent.ok_given", "OkAgent", json!({}))?,
    ];
    for event in &mut missing_location {
        event.refs.space_id = None;
        event.tenant_id = None;
    }
    for event in missing_record.into_iter().chain(missing_location).chain([
        no_tenant,
        token,
        space,
        entry,
        blank_task,
        blank_entry,
    ]) {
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
fn relayed_goal_proposal_decisions_name_approval_and_decline() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names())?;
    for (operation, noun) in [("approve_goal", "approval"), ("decline_goal", "decline")] {
        context.decision = Some(Box::new(
            DecisionFacts::builder()
                .agent_id(Some(HARBOR))
                .decider_id(Some(SAM))
                .decision(Some(operation.into()))
                .request_kind("goal_proposal")
                .target_key(Some("G-1".into()))
                .target_title(Some("Launch plan".into()))
                .words(Some("Rework the launch plan".into()))
                .space_id(Some(SPACE))
                .decided_at(None)
                .link(None)
                .build(),
        ));
        let fields = Fields(BTreeMap::from([
            ("tenant_id".into(), json!(TENANT)),
            ("space_id".into(), json!(SPACE)),
            ("agent_id".into(), json!(HARBOR)),
        ]));
        let rendered = registry
            .render("decisions.recorded", &fields, &context)
            .context("Relayed goal-proposal decision")?;
        let subject = rendered.subject.english();
        assert!(
            subject.contains(&format!("recorded your {noun}")),
            "{subject}"
        );
    }
    Ok(())
}

#[test]
fn relayed_update_names_an_agent_named_after_its_tool_once() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names())?;
    context.decision = Some(Box::new(
        DecisionFacts::builder()
            .agent_id(Some(HARBOR))
            .vendor_name(Some(String::from("Harbor")))
            .decider_id(Some(SAM))
            .decision(Some("answer_request".into()))
            .request_kind("question")
            .target_key(Some("T-59".into()))
            .target_title(Some("Refunds batch 3".into()))
            .words(Some("Refund $500".into()))
            .space_id(Some(SPACE))
            .decided_at(None)
            .link(None)
            .build(),
    ));
    let fields = Fields(BTreeMap::from([
        ("tenant_id".into(), json!(TENANT)),
        ("space_id".into(), json!(SPACE)),
        ("agent_id".into(), json!(HARBOR)),
    ]));

    let rendered = registry
        .render("decisions.recorded", &fields, &context)
        .context("Relayed decision")?;

    let subject = rendered.subject.english();
    assert!(
        subject.starts_with("Harbor recorded your answer"),
        "{subject}"
    );
    Ok(())
}

#[test]
fn erased_agent_keeps_relayed_update_with_reply_fallback_name() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names())?;
    context.names.remove(&HARBOR);
    context.decision = Some(Box::new(
        DecisionFacts::builder()
            .agent_id(Some(HARBOR))
            .decider_id(Some(SAM))
            .decision(Some("answer_request".into()))
            .request_kind("question")
            .target_key(Some("T-59".into()))
            .target_title(Some("Refunds batch 3".into()))
            .words(Some("Refund $500".into()))
            .space_id(Some(SPACE))
            .decided_at(None)
            .link(None)
            .voided(true)
            .build(),
    ));
    let fields = Fields(BTreeMap::from([
        ("tenant_id".into(), json!(TENANT)),
        ("space_id".into(), json!(SPACE)),
        ("agent_id".into(), json!(HARBOR)),
    ]));
    let rendered = registry
        .render("decisions.recorded", &fields, &context)
        .context("Relayed update remains visible")?;
    let subject = rendered.subject.english();
    assert!(
        subject.starts_with("Someone recorded your answer"),
        "{subject}"
    );
    assert!(subject.ends_with(" (taken back)"), "{subject}");
    let approval = context
        .decision
        .as_deref_mut()
        .context("missing approval facts")?;
    approval.decision = Some("approve_knowledge".into());
    approval.voided_by = Some("Sam".into());
    let subject = registry
        .render("decisions.recorded", &fields, &context)
        .context("Recorded approval remains visible")?
        .subject
        .english();
    assert!(
        subject.ends_with(" · taken back by Sam (Not me)"),
        "{subject}"
    );
    Ok(())
}

#[test]
fn types_render_nothing_when_required_field_is_unreadable() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names())?;
    context.request = Some(Box::new(request_facts()?));
    context.goal = Some(Box::new(GoalNoticeFacts {
        title: "Launch plan".into(),
        short_link: None,
    }));
    context.decision = Some(Box::new(
        DecisionFacts::builder()
            .agent_id(Some(HARBOR))
            .decider_id(Some(SAM))
            .decision(Some("answer_request".to_owned()))
            .request_kind("question")
            .target_key(Some("T-59".to_owned()))
            .target_title(Some("Refunds batch 3".to_owned()))
            .words(Some("stopping it after this run".to_owned()))
            .space_id(Some(SPACE))
            .decided_at(None)
            .link(None)
            .build(),
    ));
    context
        .names
        .insert(Uuid::from_u128(7), named("Launch notes"));
    for (key, ids, texts) in unreadable_required_cases() {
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

const UNREADABLE_REQUIRED_CASES: &[(&str, &[&str], &[&str])] = &[
    ("spaces.added", &["space_id"], &[]),
    ("spaces.archived", &["space_id"], &[]),
    ("spaces.removed", &["space_id"], &[]),
    ("goals.changed", &["space_id", "goal_id"], &["goal_key"]),
    (
        "goals.ready_to_confirm",
        &["space_id"],
        &[
            "goal_key",
            "checks_total",
            "claimed_count",
            "claimant_count",
        ],
    ),
    (
        "tasks.finished",
        &["space_id", "agent_id"],
        &["task_key", "state"],
    ),
    ("tasks.canceled", &["space_id", "agent_id"], &["task_key"]),
    ("tasks.taken_over", &["space_id", "agent_id"], &["task_key"]),
    (
        "knowledge.out_of_date",
        &["space_id", "title_id"],
        &["entry_key"],
    ),
    (
        "agents.new_sign_in",
        &["agent_id", "tenant_id", "sign_in_id"],
        &[],
    ),
    (
        "agents.sign_in_unused",
        &["sign_in_id", "tenant_id"],
        &["disconnects_at"],
    ),
    (
        "agents.sign_in_cut_off",
        &["sign_in_id", "tenant_id"],
        &["at"],
    ),
    ("agents.disconnected", &["agent_id"], &[]),
    ("agents.declined", &["agent_id", "tenant_id"], &[]),
    ("agents.removed_from_space", &["agent_id", "space_id"], &[]),
    ("agents.ok_given", &["agent_id", "space_id"], &[]),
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
    ("requests.answered", &["request_id", "tenant_id"], &["kind"]),
    (
        "decisions.recorded",
        &["tenant_id", "space_id", "agent_id"],
        &[],
    ),
    (
        "decisions.answered",
        &["tenant_id", "space_id", "agent_id"],
        &[],
    ),
];

fn unreadable_required_cases() -> &'static [(
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
)] {
    UNREADABLE_REQUIRED_CASES
}

fn assert_malformed_optionals_render_nothing(registry: &TypeRegistry, context: &mut RenderContext) {
    for (key, field, reason) in [
        ("spaces.added", "actor_person_id", None),
        ("goals.ready_to_confirm", "claimant_agent_id", None),
        ("goals.ready_to_confirm", "second_claimant_agent_id", None),
        ("tasks.canceled", "actor_person_id", None),
        ("agents.disconnected", "actor_person_id", None),
        ("agents.disconnected", "space_id", Some("space_archived")),
        ("agents.declined", "actor_person_id", None),
        ("agents.removed_from_space", "actor_person_id", None),
        ("agents.ok_given", "actor_person_id", None),
        ("tokens.stopped", "space_id", Some("left_space")),
        ("requests.waiting", "space_id", None),
        ("requests.waiting", "actor_person_id", None),
        ("requests.reminder", "space_id", None),
        ("requests.reminder", "at", None),
        ("requests.waiting", "trigger", None),
        ("requests.answered", "space_id", None),
        ("requests.answered", "actor_person_id", None),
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
    let mut unknown_health = valid_fields("goals.changed");
    unknown_health.insert("to".into(), json!("unknown"));
    assert!(
        registry
            .render("goals.changed", &Fields(unknown_health), context)
            .is_none(),
        "goals.changed renders nothing for an unexpected health value"
    );
    assert_missing_facts_render_nothing(registry, context);
}

fn assert_missing_facts_render_nothing(registry: &TypeRegistry, context: &mut RenderContext) {
    context.request = None;
    for key in ["requests.waiting", "requests.reminder"] {
        assert!(
            registry
                .render(key, &Fields(valid_fields(key)), context)
                .is_none(),
            "{key} renders nothing without the facts read at send"
        );
    }
    context.goal = None;
    assert!(
        registry
            .render(
                "goals.ready_to_confirm",
                &Fields(valid_fields("goals.ready_to_confirm")),
                context,
            )
            .is_none(),
        "goals.ready_to_confirm renders nothing without current goal facts"
    );
    context.decision = None;
    assert!(
        registry
            .render(
                "requests.answered",
                &Fields(valid_fields("requests.answered")),
                context,
            )
            .is_none(),
        "requests.answered renders nothing without the decision facts read at send"
    );
    for key in ["agents.sign_in_unused", "agents.sign_in_cut_off"] {
        let mut bad_agents = valid_fields(key);
        bad_agents.insert("agents".into(), json!(["not-a-uuid"]));
        assert!(
            registry.render(key, &Fields(bad_agents), context).is_none(),
            "{key} renders nothing when agents holds a non-UUID"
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
    let mut fields: BTreeMap<String, Value> = valid_field_ids(key)
        .iter()
        .map(|name| ((*name).into(), json!(Uuid::from_u128(7))))
        .collect();
    for (name, value) in valid_field_values(key) {
        fields.insert(name.into(), value);
    }
    fields
}

fn valid_field_ids(key: &str) -> &'static [&'static str] {
    match key {
        "spaces.added" | "spaces.archived" | "spaces.removed" | "goals.ready_to_confirm" => {
            &["space_id"]
        }
        "goals.changed" => &["space_id", "goal_id"],
        "decisions.recorded" | "decisions.answered" => &["space_id", "tenant_id", "agent_id"],
        "tasks.finished" | "tasks.canceled" | "tasks.taken_over" => &["space_id", "agent_id"],
        "knowledge.out_of_date" => &["space_id", "title_id"],
        "agents.new_sign_in" => &["agent_id", "tenant_id", "sign_in_id"],
        "agents.sign_in_unused" | "agents.sign_in_cut_off" => &["sign_in_id", "tenant_id"],
        "agents.disconnected" => &["agent_id"],
        "agents.declined" => &["agent_id", "tenant_id"],
        "agents.removed_from_space" | "agents.ok_given" => &["agent_id", "space_id"],
        "requests.waiting" | "requests.reminder" | "requests.answered" => {
            &["request_id", "tenant_id"]
        }
        _ => &["token_id", "tenant_id"],
    }
}

fn valid_field_values(key: &str) -> Vec<(&'static str, Value)> {
    match key {
        "goals.changed" => vec![("goal_key", json!("G-1")), ("to", json!("off_track"))],
        "goals.ready_to_confirm" => vec![
            ("goal_key", json!("G-1")),
            ("checks_total", json!(1)),
            ("claimed_count", json!(0)),
            ("claimant_count", json!(0)),
        ],
        "tasks.finished" => vec![("task_key", json!("T-38")), ("state", json!("failed"))],
        "tasks.canceled" | "tasks.taken_over" => vec![("task_key", json!("T-38"))],
        "knowledge.out_of_date" => vec![("entry_key", json!("launch-notes"))],
        "agents.new_sign_in" => vec![("at", json!(AT)), ("verified", json!(true))],
        "agents.sign_in_unused" => vec![("disconnects_at", json!(AT)), ("agents", json!([]))],
        "agents.sign_in_cut_off" => vec![("at", json!(AT)), ("agents", json!([]))],
        "requests.waiting" => vec![("kind", json!("question")), ("trigger", json!("created"))],
        "requests.reminder" => vec![("kind", json!("question")), ("at", json!(AT))],
        "requests.answered" => vec![("kind", json!("question"))],
        _ => Vec::new(),
    }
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
            worded(&notice.email),
            email,
            "the catalog matches each notice's email rule"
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
    let security_email = always_at_once(
        "Lorebay always sends security emails. You can't turn them off.",
        None,
    );
    let access_email = always_at_once(
        "Lorebay always sends emails about changes to your access. You can't turn them off.",
        Some("changes to your access"),
    );
    let answers_email = always_at_once(
        "Lorebay always sends answers to your requests.",
        Some("answers to your requests"),
    );
    let mut rows = activity_catalog().to_vec();
    rows.extend([
        (
            "space.archived",
            "spaces.archived",
            NotificationClass::Transactional,
            UpdateKind::Space,
            access_email.clone(),
        ),
        (
            "request.resolved",
            "requests.answered",
            NotificationClass::Transactional,
            UpdateKind::Answer,
            answers_email,
        ),
        (
            "agent_sign_in.created",
            "agents.new_sign_in",
            NotificationClass::Security,
            UpdateKind::Security,
            security_email.clone(),
        ),
        (
            "agent_sign_in.unused",
            "agents.sign_in_unused",
            NotificationClass::Transactional,
            UpdateKind::Security,
            access_email,
        ),
        (
            "agent_sign_in.credential_reused",
            "agents.sign_in_cut_off",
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

fn always_at_once(footer: &str, listed: Option<&str>) -> EmailRule {
    EmailRule::Always {
        footer: footer.into(),
        listed: listed.map(Into::into),
        pace: EmailPace::AtOnce,
    }
}

fn activity_catalog() -> [CatalogRow; 16] {
    let activity = NotificationClass::Activity { category: None };
    [
        ("member.added", "spaces.added", UpdateKind::Space),
        ("member.removed", "spaces.removed", UpdateKind::Space),
        (
            "goal.owner_changed",
            "spaces.goals_received",
            UpdateKind::Space,
        ),
        ("goal.health_changed", "goals.changed", UpdateKind::Goal),
        (
            "goal.ready_to_confirm",
            "goals.ready_to_confirm",
            UpdateKind::Goal,
        ),
        ("task.finished", "tasks.finished", UpdateKind::Task),
        ("task.canceled", "tasks.canceled", UpdateKind::Task),
        ("task.claimed", "tasks.taken_over", UpdateKind::Task),
        ("task.accepted", "tasks.verdict", UpdateKind::Result),
        ("task.declined", "tasks.verdict", UpdateKind::Result),
        ("task.returned", "tasks.verdict", UpdateKind::Result),
        (
            "knowledge.out_of_date",
            "knowledge.out_of_date",
            UpdateKind::Knowledge,
        ),
        ("agent.disconnected", "agents.disconnected", UpdateKind::Org),
        ("agent.declined", "agents.declined", UpdateKind::Space),
        (
            "agent.removed_from_space",
            "agents.removed_from_space",
            UpdateKind::Org,
        ),
        ("agent.ok_given", "agents.ok_given", UpdateKind::Space),
    ]
    .map(|(kind, key, update_kind)| (kind, key, activity, update_kind, EmailRule::Never))
}

fn directory_names() -> BTreeMap<Uuid, MessageValue> {
    values(stored_directory_names())
}

fn stored_directory_names() -> BTreeMap<Uuid, String> {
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
        ..Directory::default()
    };
    *directory
        .names
        .write()
        .unwrap_or_else(PoisonError::into_inner) = stored_directory_names().into_iter().collect();
    directory
}

fn consumer_for(directory: &Directory) -> Result<NotificationConsumer> {
    email_consumer(
        core_types(),
        directory.clone(),
        Arc::new(InProcessLiveBus::new(100)),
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
    TypeRegistry::new(core_types())?
        .render(&row.type_key, &row.fields, &context(&names)?)
        .context("no renderer for the stored update")
}

fn context(names: &BTreeMap<Uuid, MessageValue>) -> Result<RenderContext> {
    let mut context = render_context()?;
    context.released = released(&["agent_view"]);
    context.web_base = Some(Url::parse(PREFIXED_BASE)?);
    context.names.clone_from(names);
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

fn sentence(text: &RenderedText) -> Option<String> {
    Some(text.action.as_ref()?.sentence.as_ref()?.english())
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

fn unused_sign_in_event(agents: &[Uuid], disconnects_at: &str) -> Result<Event> {
    let mut event = moment(
        "agent_sign_in.unused",
        "MarkUnusedAgentSignIn",
        metadata(json!({
            "reason": "unused_marked",
            "agents": agents,
            "tool": "inkwell",
            "disconnects_at": disconnects_at,
        }))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .record(Some(record("agent_sign_in", SIGN_IN, None)))
        .build();
    Ok(event)
}

fn cut_off_sign_in_event(agents: &[Uuid]) -> Result<Event> {
    let mut event = moment(
        "agent_sign_in.credential_reused",
        "DisconnectSignIn",
        metadata(json!({
            "reason": "refresh_reused",
            "agents": agents,
        }))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .record(Some(record("agent_sign_in", SIGN_IN, None)))
        .build();
    Ok(event)
}

fn space_decision_event(kind: &str, operation: &str, extra: Value) -> Result<Event> {
    let mut event = moment(kind, operation, metadata(extra)?)?;
    event.tenant_id = Some(TENANT);
    event.actor = Some(person_actor(SAM));
    event.recipients = vec![LARK];
    event.refs = Refs::builder()
        .space_id(Some(SPACE))
        .record(Some(record("agent", HARBOR, None)))
        .build();
    Ok(event)
}

fn org_declined_event() -> Result<Event> {
    let mut event = space_decision_event(
        "agent.declined",
        "DeclineAgent",
        json!({"member_state":"declined", "server_ok":true}),
    )?;
    event.refs.space_id = None;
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
async fn agents_new_sign_in_emails_agent_link() -> Result<()> {
    with_database(async |db| {
        let (clock, directory, event) = mailed_sign_in()?;
        seed_directory(db, Some(TENANT), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let mut settings = worker_settings(directory, clock, notifier.clone(), None)?;
        settings.released = released(&["agent_view"]);
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let sent = delivery_when(db, LARK_ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("the sign-in sends one email");
        };
        let expected =
            format!("https://lorebay.example.com/team/agents/{HARBOR}?namespace={TENANT}");
        for part in [&email.text, &email.html] {
            assert!(
                part.contains(&expected),
                "the email links the agent's page in the namespace it signed in to"
            );
        }
        Ok(())
    })
    .await
}

fn mailed_sign_in() -> Result<(Arc<TestClock>, Directory, Event)> {
    mailed_event(sign_in_event(false)?)
}

#[tokio::test]
async fn space_archived_mail_links_archived_space() -> Result<()> {
    with_database(async |db| {
        let mut event = member_event("space.archived", "archive_space", LARK, Some(SAM))?;
        event.refs.record = Some(record("space", SPACE, None));
        event.recipients = vec![SAM, LARK];
        let (clock, mut directory, event) = mailed_event(event)?;
        directory.accounts.insert(SAM, PAT_ACCOUNT);
        directory
            .addresses
            .insert(PAT_ACCOUNT, "archiver@example.test".into());
        let path = format!("{TENANT}/{SPACE}");
        directory.space_paths.insert(SPACE, path.clone());
        seed_directory(db, Some(TENANT), &directory).await?;
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        assert!(
            list_deliveries(db.database.connection(), PAT_ACCOUNT)
                .await?
                .is_empty()
        );
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let sent = delivery_when(db, LARK_ACCOUNT, |row| row.state == DeliveryState::Sent).await;
        jobs.stop().await;
        sent?;
        let emails = notifier.emails();
        let [email] = emails.as_slice() else {
            anyhow::bail!("the archive sends one email");
        };
        assert_eq!(email.class, EmailClass::Transactional);
        assert_eq!(email.to, "member@example.test");
        assert_eq!(email.subject, "Sam archived Annual plans");
        for part in [&email.text, &email.html] {
            assert_eq!(part.matches(&email.subject).count(), 1);
            assert!(part.contains("Berlin time"));
            assert!(part.contains(&format!("{PREFIXED_BASE}{path}")));
        }
        Ok(())
    })
    .await
}

fn mailed_event(event: Event) -> Result<(Arc<TestClock>, Directory, Event)> {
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

#[test]
fn comment_mentions_render_record_words_and_live_quotes() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry.get("comments.mentioned").context("mention type")?;
    assert_eq!(notice.email, EmailRule::Never);
    assert_eq!(notice.surface, Some(lorebay_core::COMMENTS_SURFACE));
    for (kind, key, words) in [
        ("file", "F-2", "F-2"),
        ("result", "T-2", "T-2's result"),
        ("entry", "K-2", "K-2"),
        ("proposal", "K-2", "a change to K-2 (R-3)"),
    ] {
        let event = comment_moment(kind, key, LARK)?;
        let fields = notice.handler.fields(&event).context("mention fields")?;
        assert_eq!(notice.handler.record_id(&event), Some(PAT));
        assert_eq!(fields.0["record_key"].as_str(), Some(key));
        assert!(!fields.0.contains_key("quote"));
        let mut context = render_context()?;
        context.names = directory_names();
        context.comment = Some(Box::new(lorebay_notifications::CommentNoticeFacts {
            quote: Some("Leave the @lark wording as written.".into()),
            erased: false,
            removal: None,
            link: None,
            records: vec![],
        }));
        let rendered = registry
            .render(&notice.key, &fields, &context)
            .context("rendered mention")?;
        assert_eq!(
            rendered.subject,
            format!("Sam mentioned you in a comment on {words} · Annual plans")
        );
        assert_eq!(rendered.lines[1], "“Leave the @lark wording as written.”");
    }
    Ok(())
}

pub(super) fn comment_moment(kind: &str, key: &str, person: Uuid) -> Result<Event> {
    let mut event = moment(
        "comment.added",
        "AddComment",
        metadata(json!({
            "record_kind": kind,
            "record_key": key,
            "record_id": PAT,
            "comment_number": 2,
            "proposal_request_key": "R-3",
        }))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.refs.space_id = Some(SPACE);
    event.refs.record = Some(record("comment", Uuid::now_v7(), None));
    event.refs.outermost = Some(record("knowledge", PAT, None));
    event.actor = Some(person_actor(SAM));
    event.recipients = vec![person];
    Ok(event)
}

#[test]
fn goals_changed_renders_health_words_and_goal_link() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("goal.health_changed", 1)
        .context("no goal health type")?;
    let goal = Uuid::from_u128(908);
    let mut names = directory_names();
    names.insert(goal, named("Launch plan"));
    let mut ctx = context(&names)?;
    ctx.space_paths.insert(SPACE, "acme/annual-plans".into());
    ctx.goal = Some(Box::new(GoalNoticeFacts {
        title: "Launch plan".into(),
        short_link: Some("https://lorebay.example.com/g/3vb8yt6c".into()),
    }));

    let mut at_risk = moment(
        "goal.health_changed",
        "ChangeGoalHealth",
        metadata(json!({"to": "at_risk"}))?,
    )?;
    at_risk.refs.space_id = Some(SPACE);
    at_risk.refs.record = Some(record("goal", goal, Some("G-1")));
    let fields = notice.handler.fields(&at_risk).context("at_risk fields")?;
    let text = registry
        .render(&notice.key, &fields, &ctx)
        .context("at_risk text")?;
    assert_eq!(text.lines, ["G-1 Launch plan is At risk · Annual plans"]);
    assert_eq!(sentence(&text), Some("Open G-1 in Lorebay.".into()));
    assert_eq!(
        link(&text).as_deref(),
        Some("https://lorebay.example.com/team/acme/annual-plans/goals/G-1")
    );

    let mut cleared = moment(
        "goal.health_changed",
        "ChangeGoalHealth",
        metadata(json!({"from": "off_track"}))?,
    )?;
    cleared.refs.space_id = Some(SPACE);
    cleared.refs.record = Some(record("goal", goal, Some("G-1")));
    ctx.names.remove(&goal);
    let fields = notice.handler.fields(&cleared).context("cleared fields")?;
    let text = registry
        .render(&notice.key, &fields, &ctx)
        .context("cleared text")?;
    assert_eq!(text.lines, ["G-1 is no longer Off track · Annual plans"]);
    assert_eq!(
        link(&text).as_deref(),
        Some("https://lorebay.example.com/team/acme/annual-plans/goals/G-1")
    );
    Ok(())
}

fn render_ready_notice(
    registry: &TypeRegistry,
    ctx: &RenderContext,
    goal: Uuid,
    meta: Value,
) -> Result<RenderedText> {
    let notice = registry
        .types_for("goal.ready_to_confirm", 1)
        .context("no goal ready type")?;
    let mut ev = moment("goal.ready_to_confirm", "AddFinding", metadata(meta)?)?;
    ev.refs.space_id = Some(SPACE);
    ev.refs.record = Some(record("goal", goal, None));
    let fields = notice.handler.fields(&ev).context("ready fields")?;
    registry
        .render(&notice.key, &fields, ctx)
        .context("ready text")
}

#[test]
fn goals_ready_to_confirm_renders_head_rest_and_link() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let (goal, quill, scout) = (
        Uuid::from_u128(908),
        Uuid::from_u128(909),
        Uuid::from_u128(910),
    );
    let mut names = directory_names();
    names.extend([(quill, named("Quill")), (scout, named("Scout"))]);
    let mut ctx = context(&names)?;
    ctx.goal = Some(Box::new(GoalNoticeFacts {
        title: "Launch plan".into(),
        short_link: Some("https://lorebay.example.com/g/3vb8yt6c".into()),
    }));
    for (meta, expected_line) in [
        (
            json!({"key": "G-1", "checks_total": 3, "claimed_count": 0, "claimant_count": 0}),
            "G-1 Launch plan: All 3 checks pass · confirm it's achieved · Annual plans",
        ),
        (
            json!({"key": "G-1", "checks_total": 1, "claimed_count": 0, "claimant_count": 0}),
            "G-1 Launch plan: The check passes · confirm it's achieved · Annual plans",
        ),
        (
            json!({"key": "G-1", "checks_total": 2, "claimed_count": 1, "claimant_count": 1, "claimant_agent_id": quill}),
            "G-1 Launch plan: Quill says 1 check passes · review it to confirm · Annual plans",
        ),
        (
            json!({"key": "G-1", "checks_total": 2, "claimed_count": 2, "claimant_count": 2, "claimant_agent_id": quill, "second_claimant_agent_id": scout}),
            "G-1 Launch plan: Quill and Scout report 2 checks pass · review them to confirm · Annual plans",
        ),
        (
            json!({"key": "G-1", "checks_total": 3, "claimed_count": 3, "claimant_count": 3}),
            "G-1 Launch plan: 3 agents report 3 checks pass · review them to confirm · Annual plans",
        ),
    ] {
        let text = render_ready_notice(&registry, &ctx, goal, meta)?;
        assert_eq!(text.lines, [expected_line]);
        assert_eq!(
            link(&text).as_deref(),
            Some("https://lorebay.example.com/g/3vb8yt6c")
        );
    }
    Ok(())
}

#[test]
fn goals_ready_to_confirm_handles_missing_claimant_and_missing_short_link() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let (goal, quill) = (Uuid::from_u128(908), Uuid::from_u128(909));
    let mut ctx = context(&directory_names())?;
    ctx.goal = Some(Box::new(GoalNoticeFacts {
        title: "Launch plan".into(),
        short_link: None,
    }));
    let text = render_ready_notice(
        &registry,
        &ctx,
        goal,
        json!({"key": "G-1", "checks_total": 2, "claimed_count": 1, "claimant_count": 1, "claimant_agent_id": quill}),
    )?;
    assert_eq!(
        text.lines,
        ["G-1 Launch plan: An agent says 1 check passes · review it to confirm · Annual plans"]
    );
    assert!(link(&text).is_none());
    Ok(())
}

#[test]
fn goals_changed_reports_recovery_when_health_becomes_on_track() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("goal.health_changed", 1)
        .context("no goal health type")?;
    let ctx = context(&directory_names())?;
    for (from, words) in [("off_track", "Off track"), ("at_risk", "At risk")] {
        let mut event = moment(
            "goal.health_changed",
            "ChangeGoalHealth",
            metadata(json!({"from": from, "to": "on_track"}))?,
        )?;
        event.refs.space_id = Some(SPACE);
        event.refs.record = Some(record("goal", Uuid::from_u128(908), Some("G-1")));
        let fields = notice.handler.fields(&event).context("recovery fields")?;
        let text = registry
            .render(&notice.key, &fields, &ctx)
            .context("recovery text")?;
        assert_eq!(
            text.lines,
            [format!("G-1 is no longer {words} · Annual plans")]
        );
    }
    Ok(())
}

#[test]
fn spaces_goals_received_words_policies_and_links_each_cause() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("goal.owner_changed", 1)
        .context("no goals_received type")?;
    let mut ctx = context(&directory_names())?;
    ctx.space_paths.insert(SPACE, "acme/annual-plans".into());
    for (cause, expected_kind, expected_words) in [
        (
            "role_changed",
            None,
            "Sam became a Viewer of Annual plans: G-1 passed to you",
        ),
        (
            "member_left",
            None,
            "Sam left Annual plans: G-1 passed to you",
        ),
        (
            "person_left",
            Some(UpdateKind::Org),
            "Sam left Acme: G-1 in Annual plans passed to you",
        ),
        (
            "person_removed",
            Some(UpdateKind::Org),
            "Sam was removed from Acme: G-1 in Annual plans passed to you",
        ),
    ] {
        let mut event = moment(
            "goal.owner_changed",
            "RemovePerson",
            metadata(json!({"cause": cause, "from": SAM, "key": "G-1"}))?,
        )?;
        event.tenant_id = Some(TENANT);
        event.refs.space_id = Some(SPACE);
        let fields = notice.handler.fields(&event).context("received fields")?;
        assert_eq!(
            notice.handler.policy(&fields).map(|p| p.update_kind),
            expected_kind.map(Some),
            "policy update_kind for {cause}"
        );
        let text = registry
            .render(&notice.key, &fields, &ctx)
            .context("received text")?;
        assert_eq!(text.lines, [expected_words]);
        assert_eq!(
            link(&text).as_deref(),
            Some("https://lorebay.example.com/team/acme/annual-plans/goals/G-1")
        );
    }
    Ok(())
}
