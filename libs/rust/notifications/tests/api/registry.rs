use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use jiff::tz::TimeZone;
use lorebay_core::Event;
use lorebay_messages::Locale;
use lorebay_notifications::{
    EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, TypeRegistry, UpdateKind, core_types,
};
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{named, verbatim};

#[test]
fn registry_renders_registered_type() -> Result<()> {
    let mut notice = declaration("example.reviewed", &[]);
    notice.update_kind = Some(UpdateKind::Answer);
    let registry = TypeRegistry::new(vec![notice])?;
    let reviewer = Uuid::now_v7();
    let fields = Fields(BTreeMap::from([("reviewer".into(), json!(reviewer))]));
    let mut context = render_context();
    context.names.insert(reviewer, named("Ada"));

    let kind = registry
        .get("example.reviewed")
        .unwrap()
        .update_kind
        .as_ref()
        .unwrap();
    assert_eq!(
        (
            kind.key(),
            kind.label().english().as_str(),
            kind.group().key()
        ),
        ("answer", "Reply", "requests"),
        "Replies file under Requests with their Inbox label"
    );
    assert_eq!(
        registry.render("example.reviewed", &fields, &context),
        Some(RenderedText {
            subject: verbatim("Review completed"),
            preheader: None,
            lines: vec![verbatim("Ada completed the review")],
            action: None,
        }),
        "Stored fields and resolved names reach the registered renderer"
    );
    Ok(())
}

#[test]
fn core_goal_types_are_activity_updates_without_email() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    for (key, moment) in [
        ("goals.changed", "goal.health_changed"),
        ("goals.offer_declined", "goal.offer_declined"),
        ("goals.ready_to_confirm", "goal.ready_to_confirm"),
    ] {
        let notice = registry.get(key).unwrap();
        assert_eq!(notice.class, NotificationClass::Activity { category: None });
        assert_eq!(notice.update_kind, Some(UpdateKind::Goal));
        assert_eq!(notice.email, EmailRule::Never);
        assert_eq!(notice.moments, BTreeMap::from([(moment.into(), vec![1])]));
    }
    Ok(())
}

fn declaration(key: &str, moments: &[(&str, &[i16])]) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Transactional)
        .email(EmailRule::Never)
        .moments(
            moments
                .iter()
                .map(|(kind, versions)| ((*kind).into(), versions.to_vec()))
                .collect::<BTreeMap<_, _>>(),
        )
        .handler(Arc::new(ReviewNotice))
        .build()
}

fn render_context() -> RenderContext {
    RenderContext::builder()
        .zone(TimeZone::UTC)
        .released(Arc::new(|_| true))
        .offers_email(true)
        .build()
}

struct ReviewNotice;

impl TypeHandler for ReviewNotice {
    fn fields(&self, _event: &Event) -> Option<Fields> {
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let reviewer = fields.0.get("reviewer")?.as_str()?.parse().ok()?;
        let name = context.names.get(&reviewer)?.render(&Locale::ENGLISH)?;
        Some(
            RenderedText::builder()
                .subject(verbatim("Review completed"))
                .lines(vec![verbatim(format!("{name} completed the review"))])
                .build(),
        )
    }
}
