use std::collections::BTreeMap;

use anyhow::{Context, Result};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event};
use lorebay_notifications::{
    EmailPace, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    RowPlace, TypeRegistry, UpdateKind, core_types,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{moment, render_context};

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
    assert_eq!(registry.types().count(), 10);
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
    }
    Fields(fields)
}
