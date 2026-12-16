use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, LogHandler};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY, DeliveryState, EmailClass,
    EmailPace, EmailRule, Fields, NotificationClass, NotificationFacts, NotificationReader,
    NotificationType, RecipientDirectory, RenderContext, RenderedEmail, RenderedText, RowPlace,
    TypeRegistry, UpdateKind, core_types, list_inbox, with_moment_facts,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::delivery::{TEST_ADDRESS, delivery_when, email_consumer};
use crate::digest::{add_member, run_digest, seed_schedule};
use crate::helpers::{
    CapturingNotifier, TestClock, TestDatabase, append_with_facts, moment, render_context,
    run_worker, with_database, worker_settings,
};
use crate::inbox::inbox_query;
use crate::pipeline::{Directory, commit_part, fan_out};
use crate::unsubscribe::keys;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const DELETED_AT: &str = "2026-12-04T06:00:00Z";
const DELETION: &str = "Cartography was deleted by Sam";
const DIGEST_AT: &str = "2026-12-04T07:00:00Z";
const ORG_DELETED: &str = "tenancy.org_deleted";

#[test]
fn core_catalog_registers_tenancy_moments() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let access_email = EmailRule::Always {
        phrase: "emails about changes to your access".into(),
        pace: EmailPace::AtOnce,
    };
    for (kind, key, class, row, email) in [
        (
            "person.added",
            "tenancy.added_to_org",
            NotificationClass::Activity { category: None },
            RowPlace::EventScope,
            EmailRule::Never,
        ),
        (
            "person.removed",
            "tenancy.removed_from_org",
            NotificationClass::Activity { category: None },
            RowPlace::PersonalNamespace,
            EmailRule::Never,
        ),
        (
            "tenant.deleted",
            "tenancy.org_deleted",
            NotificationClass::Transactional,
            RowPlace::PersonalNamespace,
            access_email,
        ),
    ] {
        let notice = registry
            .types_for(kind, 1)
            .with_context(|| format!("No type claims {kind} [1]"))?;
        assert_eq!(registry.versions(kind), Some([1].as_slice()));
        assert_eq!(notice.key, key);
        assert_eq!(notice.class, class);
        assert_eq!(notice.update_kind, Some(UpdateKind::Org));
        assert_eq!(notice.email, email);
        assert_eq!(
            notice.row, row,
            "Access losses need a home that survives the reader's access to the org"
        );
    }
    Ok(())
}

#[test]
fn tenancy_moments_render_access_changes() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let actor = Uuid::now_v7();
    let mut context = render_context()?;
    context.names = BTreeMap::from([(tenant, "Cartography".into()), (actor, "Sam".into())]);
    for (kind, operation, stored_left, words) in [
        (
            "person.added",
            "AddPerson",
            None,
            "You were added to Cartography by Sam",
        ),
        (
            "person.removed",
            "RemovePerson",
            Some(false),
            "You were removed from Cartography by Sam",
        ),
        (
            "person.removed",
            "RemovePerson",
            Some(true),
            "You left Cartography",
        ),
        (
            "tenant.deleted",
            "DeleteTenant",
            None,
            "Cartography was deleted by Sam",
        ),
    ] {
        let event = tenancy_moment(
            kind,
            operation,
            tenant,
            Some(actor),
            json!({
                "left": stored_left.unwrap_or(true),
                "tenant_name": "Former org name",
                "actor_name": "Former actor name",
            }),
        )?;
        let notice = registry.types_for(kind, event.schema_version).unwrap();
        let fields = notice.handler.fields(&event).unwrap();
        assert_eq!(
            fields,
            expected_fields(tenant, Some(actor), stored_left),
            "Saved fields must allow rendering with the names current at read time"
        );
        assert_eq!(
            registry.render(&notice.key, &fields, &context),
            Some(text(words))
        );
        if stored_left.is_some() {
            assert_personal_activity(notice);
        }
    }
    context.names.remove(&actor);
    assert_addition_without_actor_name(&registry, &context, tenant, actor)
}

#[test]
fn tenancy_removal_renders_when_names_disappear() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let actor = Uuid::now_v7();
    let event = tenancy_moment(
        "person.removed",
        "RemovePerson",
        tenant,
        Some(actor),
        json!({}),
    )?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims person.removed [1]")?;
    let fields = notice.handler.fields(&event).unwrap();
    assert_eq!(fields.0.get("left"), Some(&json!(false)));

    let mut context = render_context()?;
    context.names.insert(actor, "Sam".into());
    assert_eq!(
        registry.render(&notice.key, &fields, &context),
        Some(text("You were removed from an org you were in by Sam"))
    );
    context.names.clear();
    context.names.insert(tenant, "Cartography".into());
    assert_eq!(
        registry.render(&notice.key, &fields, &context),
        Some(text("You were removed from Cartography by someone"))
    );
    Ok(())
}

#[test]
fn org_deletion_renders_when_unattributed() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let event = tenancy_moment("tenant.deleted", "DeleteTenant", tenant, None, json!({}))?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims tenant.deleted [1]")?;
    let fields = notice.handler.fields(&event).unwrap();
    assert_eq!(fields, expected_fields(tenant, None, None));
    assert_eq!(
        registry.render(&notice.key, &fields, &render_context()?),
        Some(text("an org you were in was deleted by someone"))
    );
    Ok(())
}

#[tokio::test]
async fn org_deletion_renders_from_kept_facts() -> Result<()> {
    with_database(async |db| {
        let personal = (Uuid::now_v7(), Uuid::now_v7());
        let clock = Arc::new(TestClock::new(DELETED_AT.parse()?));
        let (event, names, directory) = deleted_org(db, personal)?;
        let timer = DEFAULT_DIGEST_TIMER;
        seed_schedule(db, &clock, ACCOUNT, (8, "Europe/Berlin"), timer).await?;
        let events = append_with_facts(&db.database, &event, &names).await?;
        let producer = email_consumer(
            core_types(),
            directory.clone(),
            Arc::new(InProcessLiveBus::default()),
            clock.clone(),
            vec![EmailClass::Activity, EmailClass::Transactional],
        )?;
        let read = producer.read(&db.database, &events).await?;
        commit_part(&db.database, &producer, &events[0], &read, None).await?;
        let ids: Vec<_> = names.keys().copied().collect();
        assert_eq!(
            inbox_lines(db, &directory, personal, &ids).await?,
            [DELETION],
            "the Inbox names the deleted org and its deleter from the moment's kept names"
        );

        clock.set(DIGEST_AT.parse()?);
        run_digest(db, &directory, &clock, timer, (ACCOUNT, 1)).await?;
        let emails = delivered(db, directory, clock).await?;
        let notice = emails
            .iter()
            .find(|email| email.class == EmailClass::Transactional)
            .context("the deletion always sends its email")?;
        assert_eq!(
            notice.subject, DELETION,
            "the deletion's email names the org and its deleter from the moment's kept names"
        );
        assert!(
            notice.text.contains(DELETION) && notice.html.contains(DELETION),
            "the deletion's email body carries the same line as its subject"
        );
        let digest = emails
            .iter()
            .find(|email| email.class == EmailClass::Activity)
            .context("the Personal namespace's digest was sent")?;
        for part in [&digest.text, &digest.html] {
            assert!(
                part.contains(DELETION),
                "a digest page renders the unread deletion from the moment's kept names"
            );
        }
        Ok(())
    })
    .await
}

fn deleted_org(
    db: &TestDatabase,
    personal: (Uuid, Uuid),
) -> Result<(Event, BTreeMap<Uuid, String>, Directory)> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing org")?;
    let actor = Uuid::now_v7();
    let mut event = tenancy_moment(
        "tenant.deleted",
        "DeleteTenant",
        tenant,
        Some(actor),
        json!({}),
    )?;
    event.recipients = template.recipients;
    event.occurred_at = DELETED_AT.parse()?;
    directory.personal.insert(ACCOUNT, personal);
    add_member(
        &mut directory,
        ACCOUNT,
        personal.0,
        personal.1,
        "Europe/Berlin",
    );
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    let gone = CurrentNotification::Ready(NotificationFacts::default());
    directory.current.insert((ACCOUNT, event.id), gone.clone());
    directory.current_digest.insert((ACCOUNT, event.id), gone);
    let namespace = NotificationFacts::builder()
        .names(BTreeMap::from([(personal.0, "Lark".to_owned())]))
        .build();
    directory
        .digest_scopes
        .insert((ACCOUNT, personal.0), CurrentNotification::Ready(namespace));
    directory.database = Some(db.database.clone());
    let names = BTreeMap::from([(tenant, "Cartography".into()), (actor, "Sam".into())]);
    Ok((event, names, directory))
}

async fn inbox_lines(
    db: &TestDatabase,
    directory: &Directory,
    (tenant, person): (Uuid, Uuid),
    ids: &[Uuid],
) -> Result<Vec<String>> {
    let rows = list_inbox(db.database.connection(), &inbox_query(ACCOUNT, tenant, 10)).await?;
    let [row] = rows.as_slice() else {
        anyhow::bail!("the deletion raises one update in the Personal namespace");
    };
    let reader = NotificationReader::builder()
        .account_id(ACCOUNT)
        .tenant_id(Some(tenant))
        .person_id(Some(person))
        .build();
    let kept = directory.moment_facts(&reader, &[row.event_id]).await?;
    let mut context = render_context()?;
    context.names = with_moment_facts(
        &row.type_key,
        directory.names(ids).await?,
        kept.get(&row.event_id),
    );
    let rendered = TypeRegistry::new(core_types())?
        .render(&row.type_key, &row.fields, &context)
        .context("missing deletion renderer")?;
    Ok(rendered.lines)
}

async fn delivered(
    db: &TestDatabase,
    directory: Directory,
    clock: Arc<TestClock>,
) -> Result<Vec<RenderedEmail>> {
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let outcome = async {
        let mut outcomes = Vec::new();
        for key in [ORG_DELETED, DIGEST_TYPE_KEY] {
            let row = delivery_when(db, ACCOUNT, |row| {
                row.type_key == key && (row.state != DeliveryState::Pending || row.reason.is_some())
            })
            .await?;
            outcomes.push((row.state, row.reason));
        }
        Ok::<_, anyhow::Error>(outcomes)
    }
    .await;
    jobs.stop().await;
    assert_eq!(
        outcome?,
        [(DeliveryState::Sent, None), (DeliveryState::Sent, None)],
        "the deletion's email and the digest render without current names"
    );
    Ok(notifier.emails())
}

fn assert_personal_activity(notice: &NotificationType) {
    assert_eq!(
        (notice.class, &notice.email, notice.row, &notice.update_kind),
        (
            NotificationClass::Activity { category: None },
            &EmailRule::Never,
            RowPlace::PersonalNamespace,
            &Some(UpdateKind::Org),
        ),
        "Both removal and voluntary departure are Inbox activity in the Personal namespace"
    );
}

fn assert_addition_without_actor_name(
    registry: &TypeRegistry,
    context: &RenderContext,
    tenant: Uuid,
    unknown_actor: Uuid,
) -> Result<()> {
    for actor in [Some(unknown_actor), None] {
        let event = tenancy_moment("person.added", "AddPerson", tenant, actor, json!({}))?;
        let notice = registry
            .types_for(&event.kind, event.schema_version)
            .context("No type claims person.added [1]")?;
        let fields = notice
            .handler
            .fields(&event)
            .context("No org addition fields")?;
        assert_eq!(fields, expected_fields(tenant, actor, None));
        assert_eq!(
            registry.render(&notice.key, &fields, context),
            Some(text("You were added to Cartography")),
            "An addition can still name the org when there is no actor name to show"
        );
    }
    Ok(())
}

fn tenancy_moment(
    kind: &str,
    operation: &str,
    tenant: Uuid,
    actor: Option<Uuid>,
    metadata: Value,
) -> Result<Event> {
    let mut event = moment(kind, operation, serde_json::from_value(metadata)?)?;
    event.tenant_id = Some(tenant);
    event.actor = actor.map(|person_id| {
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(person_id)
            .channel(ActorChannel::Web)
            .build()
    });
    event.recipients = vec![Uuid::now_v7()];
    Ok(event)
}

fn text(words: &str) -> RenderedText {
    RenderedText {
        subject: words.into(),
        preheader: None,
        lines: vec![words.into()],
        action: None,
    }
}

fn expected_fields(tenant: Uuid, actor: Option<Uuid>, left: Option<bool>) -> Fields {
    let mut fields = BTreeMap::from([
        ("tenant_id".into(), json!(tenant)),
        ("actor_person_id".into(), json!(actor)),
    ]);
    if let Some(left) = left {
        fields.insert("left".into(), json!(left));
        fields.insert("canceled_tasks".into(), json!([]));
    }
    Fields(fields)
}
