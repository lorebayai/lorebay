use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef, Refs};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::Value as MessageValue;
use lorebay_notifications::{
    Action, DecisionFacts, EmailClass, Fields, InboxUpdate, NotificationConsumer,
    NotificationReader, RecipientDirectory, RenderContext, RenderedText, TypeRegistry, core_types,
    list_deliveries, list_inbox, with_moment_facts,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::email_consumer;
use crate::helpers::{
    AT, TestClock, TestDatabase, moment, released, render_context, seed_directory, values,
    with_database,
};
use crate::inbox::{inbox_query, only_update, project};
use crate::pipeline::Directory;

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
async fn spaces_changed_notifies_new_owner() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let mut event = member_event("member.changed", "ChangeMember", LARK, Some(SAM))?;
        event.metadata = metadata(json!({"role": "owner"}))?;
        raise(db, &directory, &event).await?;

        let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        let text = render(&directory, &row, None).await?;
        assert_eq!(
            text.lines,
            ["You were made an Owner of Annual plans by Sam"]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn spaces_added_notifies_new_owner() -> Result<()> {
    for (actor, succession, sentence) in [
        (SAM, false, "You were made an Owner of Annual plans by Sam"),
        (LARK, true, "You were made an Owner of Annual plans"),
    ] {
        with_database(async |db| {
            let directory = directory();
            let mut event = member_event("member.added", "AddMember", LARK, Some(actor))?;
            event.metadata = metadata(json!({"role": "owner", "owner_succession": succession}))?;
            raise(db, &directory, &event).await?;
            let row = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
            let text = render(&directory, &row, None).await?;
            assert_eq!(text.lines, [sentence]);
            Ok(())
        })
        .await?;
    }
    Ok(())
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
async fn spaces_departure_transfers_notify_actor_only_for_org_departure() -> Result<()> {
    with_database(async |db| {
        let directory = directory();
        let mut goal_event = member_event("goal.owner_changed", "RemovePerson", LARK, Some(LARK))?;
        goal_event.metadata = metadata(json!({
            "cause": "person_removed",
            "from": PAT,
            "to": LARK,
            "key": "G-1",
        }))?;
        raise(db, &directory, &goal_event).await?;
        let mut req_event = member_event("member.left", "RemovePerson", PAT, Some(LARK))?;
        req_event.recipients = vec![LARK];
        req_event.metadata = metadata(json!({
            "cause": "person_left",
            "passed_requests": [{ "to": LARK, "count": 2 }],
        }))?;
        raise(db, &directory, &req_event).await?;
        let mut removed_event = member_event("member.removed", "RemovePerson", PAT, Some(LARK))?;
        removed_event.recipients = vec![LARK];
        removed_event.metadata = metadata(json!({
            "cause": "person_removed",
            "passed_requests": [{ "to": LARK, "count": 1 }],
        }))?;
        raise(db, &directory, &removed_event).await?;
        let mut role_goal = member_event("goal.owner_changed", "ChangeMember", LARK, Some(LARK))?;
        role_goal.metadata = metadata(json!({
            "cause": "role_changed",
            "from": PAT,
            "to": LARK,
            "key": "G-2",
        }))?;
        raise(db, &directory, &role_goal).await?;

        let rows = list_inbox(
            db.database.connection(),
            &inbox_query(LARK_ACCOUNT, TENANT, 10),
        )
        .await?;
        assert_eq!(rows.len(), 3);
        let keys: Vec<_> = rows.iter().map(|row| row.type_key.as_str()).collect();
        assert!(keys.contains(&"spaces.goals_received"));
        assert!(keys.contains(&"spaces.requests_received"));
        assert!(keys.contains(&"spaces.removed"));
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

fn directory_names() -> BTreeMap<Uuid, MessageValue> {
    values(stored_directory_names())
}

#[test]
fn goal_activity_types_render_the_goal_and_its_link() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let mut context = context(&directory_names())?;
    context
        .space_paths
        .insert(SPACE, "/acme/spaces/annual-plans".into());
    context
        .names
        .insert(PAT, MessageValue::Text("Launch plan".into()));
    for (kind, metadata, sentence) in [
        (
            "goal.health_changed",
            json!({"to":"off_track"}),
            "G-1 Launch plan is Off track · Annual plans",
        ),
        (
            "goal.offer_declined",
            json!({}),
            "Sam declined G-1 Launch plan · Annual plans",
        ),
    ] {
        let mut event = moment(kind, "DeclineGoal", serde_json::from_value(metadata)?)?;
        event.actor = Some(person_actor(SAM));
        event.refs = Refs::builder()
            .space_id(Some(SPACE))
            .record(Some(record("goal", PAT, Some("G-1"))))
            .build();
        let notice = registry.types_for(kind, 1).unwrap();
        let fields = notice.handler.fields(&event).context("Goal fields")?;
        let text = registry
            .render(&notice.key, &fields, &context)
            .context("Goal update")?;
        assert_eq!(text.subject, sentence);
        assert_eq!(
            link(&text).as_deref(),
            Some("https://lorebay.example.com/team/acme/spaces/annual-plans/goals/G-1")
        );
    }
    Ok(())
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

#[tokio::test]
async fn answer_not_sent_creates_inbox_update_without_email() -> Result<()> {
    with_database(async |db| {
        let directory = Directory {
            addresses: HashMap::from([(LARK_ACCOUNT, "lark@example.test".into())]),
            ..directory()
        };
        let mut event = moment(
            "request.answer_not_sent",
            "AnswerRequest",
            metadata(json!({"reason": "removed", "holder_account_id": LARK_ACCOUNT}))?,
        )?;
        event.tenant_id = Some(TENANT);
        event.actor = Some(person_actor(SAM));
        event.recipients = vec![LARK];
        event.refs = Refs::builder()
            .space_id(Some(SPACE))
            .record(Some(record("request", Uuid::now_v7(), Some("R-12"))))
            .build();
        raise(db, &directory, &event).await?;

        let notice = only_update(&db.database, LARK_ACCOUNT, TENANT).await?;
        assert_eq!(notice.type_key, "requests.answer_not_sent");
        assert!(
            list_deliveries(db.database.connection(), LARK_ACCOUNT)
                .await?
                .is_empty()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn answer_not_sent_omits_withdrawing_agent() -> Result<()> {
    let mut event = moment(
        "request.answer_not_sent",
        "AnswerRequest",
        metadata(json!({"reason": "withdrawn"}))?,
    )?;
    event.tenant_id = Some(TENANT);
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(SAM)
            .agent_id(HARBOR)
            .channel(ActorChannel::Web)
            .build(),
    );
    let registry = TypeRegistry::new(core_types())?;
    let notice = registry
        .types_for("request.answer_not_sent", 1)
        .context("missing answer_not_sent type")?;
    assert_eq!(notice.handler.agent(&event), None);
    Ok(())
}
