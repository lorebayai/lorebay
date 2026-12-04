use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::Event;
use lorebay_notifications::{
    AddressRead, Category, EmailPace, EmailRule, Fields, HostKind, KindGroup, NotificationClass,
    NotificationType, RenderContext, RenderedText, TypeHandler, TypeRegistry, TypeRegistryError,
    UpdateKind,
};
use serde_json::json;
use uuid::Uuid;

#[test]
fn registry_preserves_order_and_selects_types_by_version() -> Result<()> {
    let moments = [
        ("example.changed", &[3, 1, 3][..]),
        ("example.empty", &[][..]),
    ];
    let first = declaration("example.z_review", &moments);
    let second = declaration("example.a_review", &[("example.changed", &[2])]);
    let registry = TypeRegistry::new(vec![first, second])?;

    assert_eq!(
        registry
            .types()
            .map(|notice| notice.key.as_str())
            .collect::<Vec<_>>(),
        ["example.z_review", "example.a_review"],
        "Always sent follows declaration order"
    );
    assert_eq!(
        registry.get("example.z_review").unwrap().moments["example.changed"],
        [1, 3],
        "Repeated versions declare one moment"
    );
    assert_eq!(
        registry.types_for("example.changed", 1).unwrap().key,
        "example.z_review",
        "An older schema can have its own handler"
    );
    assert_eq!(
        registry.types_for("example.changed", 2).unwrap().key,
        "example.a_review",
        "Disjoint versions of the same event can name another type"
    );
    assert!(
        registry.types_for("example.changed", 4).is_none(),
        "The consumer must ignore unreadable schemas"
    );
    assert_subscriptions(&registry);
    Ok(())
}

fn assert_subscriptions(registry: &TypeRegistry) {
    assert_eq!(
        (
            registry.versions("example.changed"),
            registry.versions("example.empty")
        ),
        (Some(&[1, 2, 3][..]), None),
        "A consumer handles the registered schemas and skips kinds with none"
    );
    assert_eq!(
        registry.kinds(),
        BTreeMap::from([("example.changed".into(), vec![1, 2, 3])]),
        "Default subscriptions follow the type declarations"
    );
    assert_eq!(
        registry.kinds_with(&[
            ("example.changed", 3),
            ("example.changed", 4),
            ("example.removed", 1)
        ]),
        BTreeMap::from([
            ("example.changed".into(), vec![1, 2, 3, 4]),
            ("example.removed".into(), vec![1])
        ]),
        "The consumer can also handle events with no declared type"
    );
    assert_eq!(
        registry.versions("example.changed"),
        Some(&[1, 2, 3][..]),
        "Extra subscriptions never change registered moments"
    );
}

#[test]
fn registry_rejects_malformed_key() -> Result<()> {
    let longest = format!("a.{}", "b".repeat(126));
    let registry = TypeRegistry::new(vec![
        declaration("a.b", &[]),
        declaration(&longest, &[]),
        declaration("a0.be_2", &[]),
    ])?;
    assert!(
        registry.get("a.b").is_some()
            && registry.get(&longest).is_some()
            && registry.get("a0.be_2").is_some(),
        "The keys at both length bounds and with ASCII digits or underscores are usable"
    );

    let too_long = format!("{longest}b");
    for key in [
        "a", "abc", "a.", ".a", "a..b", "a.B", "1a.b", "a.1b", "a._b", "a.b-c", "a.b\0", "a.bé",
        &too_long,
    ] {
        assert_eq!(
            TypeRegistry::new(vec![declaration(key, &[])]).unwrap_err(),
            TypeRegistryError::MalformedKey { key: key.into() },
            "Startup identifies a type with an unusable key"
        );
    }
    Ok(())
}

#[test]
fn registry_rejects_reserved_key() {
    let key = "notifications.digest";
    assert_eq!(
        TypeRegistry::new(vec![declaration(key, &[])]).unwrap_err(),
        TypeRegistryError::ReservedKey { key: key.into() },
        "A declaration cannot claim a key held for the crate's own emails"
    );
}

#[test]
fn registry_rejects_duplicate_key() {
    let key = "example.reviewed";
    let first = declaration(key, &[("example.changed", &[1])]);
    let second = declaration(key, &[("example.changed", &[2])]);
    assert_eq!(
        TypeRegistry::new(vec![first, second]).unwrap_err(),
        TypeRegistryError::DuplicateKey { key: key.into() },
        "Existing rows must resolve to one renderer"
    );
}

#[test]
fn registry_rejects_overlapping_moment() {
    let first = declaration("example.z_review", &[("example.changed", &[3, 2])]);
    let second = declaration("example.a_review", &[("example.changed", &[2, 1])]);
    assert_eq!(
        TypeRegistry::new(vec![first, second]).unwrap_err(),
        TypeRegistryError::OverlappingMoment {
            kind: "example.changed".into(),
            version: 2,
            first: "example.z_review".into(),
            second: "example.a_review".into(),
        },
        "Both claimants must be identifiable when a moment would raise two types"
    );
}

#[test]
fn registry_rejects_nonpositive_schema_version() {
    let key = "example.reviewed";
    let kind = "example.changed";
    for version in [0, -1] {
        let notice = declaration(key, &[(kind, &[1, version])]);
        assert_eq!(
            TypeRegistry::new(vec![notice]).unwrap_err(),
            TypeRegistryError::InvalidSchemaVersion {
                key: key.into(),
                kind: kind.into(),
                version,
            },
            "Startup must identify the declaration and schema version a Host needs to fix"
        );
    }
}

#[test]
fn registry_rejects_inbox_kind_for_addressed_type() {
    let key = "example.reviewed";
    let mut notice = declaration(key, &[]);
    notice.class = NotificationClass::Activity { category: None };
    notice.email = always();
    notice.address = Some(Arc::new(AddressedNotice));
    notice.update_kind = Some(UpdateKind::Answer);
    assert_eq!(
        TypeRegistry::new(vec![notice]).unwrap_err(),
        TypeRegistryError::AddressedInbox { key: key.into() },
        "An addressed email has no account whose Inbox could show it"
    );
}

#[test]
fn registry_enforces_class_and_email_matrix() {
    let key = "example.reviewed";
    let rules = [
        always(),
        EmailRule::ByCategory {
            pace: EmailPace::Batched,
        },
        EmailRule::Never,
    ];
    let address_read: Arc<dyn AddressRead> = Arc::new(AddressedNotice);
    for (class, plain, addressed) in [
        (
            NotificationClass::Activity { category: None },
            [false, false, true],
            [true, false, false],
        ),
        (
            NotificationClass::Activity {
                category: Some(Category::Digest),
            },
            [false, true, false],
            [false, false, false],
        ),
        (
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            [false, true, false],
            [false, false, false],
        ),
        (
            NotificationClass::Security,
            [true, false, false],
            [false, false, false],
        ),
        (
            NotificationClass::Transactional,
            [true, false, true],
            [false, false, false],
        ),
    ] {
        for (address, outcomes) in [(None, plain), (Some(address_read.clone()), addressed)] {
            for (email, accepted) in rules.iter().zip(outcomes) {
                let mut notice = declaration(key, &[]);
                notice.class = class;
                notice.email = email.clone();
                notice.address = address.clone();
                notice.update_kind = None;
                let expected_error =
                    (!accepted).then(|| TypeRegistryError::ClassAndEmail { key: key.into() });
                assert_eq!(
                    TypeRegistry::new(vec![notice]).err(),
                    expected_error,
                    "A notification declaration must match the email policy for its class and address read"
                );
            }
        }
    }
}

#[test]
fn registry_exposes_registered_host_kind() -> Result<()> {
    let mut first = declaration("example.reviewed", &[]);
    let mut second = declaration("example.completed", &[]);
    let kind = host_kind("example.review", " Review ", KindGroup::ResultsAndTasks);
    first.update_kind = Some(kind.clone());
    second.update_kind = Some(kind);
    let registry = TypeRegistry::new(vec![first, second])?;

    for declaration in registry.types() {
        let kind = declaration.update_kind.as_ref().unwrap();
        assert_eq!(
            kind.key(),
            "example.review",
            "Inbox rows carry the stable Host kind key"
        );
        assert_eq!(
            kind.label(),
            " Review ",
            "The registry preserves a valid Host label as supplied"
        );
        assert_eq!(
            kind.group().key(),
            "results_and_tasks",
            "The Host kind files under a supported Inbox filter"
        );
    }
    Ok(())
}

#[test]
fn registry_rejects_malformed_host_kind() {
    for (key, label) in [
        ("task", "Review"),
        ("example..review", "Review"),
        ("example.Review", "Review"),
        ("example.review", ""),
        ("example.review", " \t\n\u{2003}"),
    ] {
        let mut notice = declaration("example.reviewed", &[]);
        notice.update_kind = Some(host_kind(key, label, KindGroup::ResultsAndTasks));
        assert_eq!(
            TypeRegistry::new(vec![notice]).unwrap_err(),
            TypeRegistryError::MalformedHostKind { key: key.into() },
            "a Host kind needs a namespaced key and display words"
        );
    }
}

#[test]
fn registry_rejects_conflicting_host_kind() {
    let key = "example.review";
    for (label, group) in [
        ("Audit", KindGroup::ResultsAndTasks),
        ("Review", KindGroup::Security),
    ] {
        let mut first = declaration("example.reviewed", &[]);
        let mut second = declaration("example.completed", &[]);
        first.update_kind = Some(host_kind(key, "Review", KindGroup::ResultsAndTasks));
        second.update_kind = Some(host_kind(key, label, group));
        assert_eq!(
            TypeRegistry::new(vec![first, second]).unwrap_err(),
            TypeRegistryError::ConflictingHostKind { key: key.into() },
            "A saved kind must have one label and group"
        );
    }
}

#[test]
fn registry_renders_registered_type() -> Result<()> {
    let mut notice = declaration("example.reviewed", &[]);
    notice.update_kind = Some(UpdateKind::Answer);
    let registry = TypeRegistry::new(vec![notice])?;
    let reviewer = Uuid::now_v7();
    let fields = Fields(BTreeMap::from([("reviewer".into(), json!(reviewer))]));
    let mut context = render_context();
    context.names.insert(reviewer, "Ada".into());

    let kind = registry
        .get("example.reviewed")
        .unwrap()
        .update_kind
        .as_ref()
        .unwrap();
    assert_eq!(
        (kind.key(), kind.label(), kind.group().key()),
        ("answer", "Reply", "requests"),
        "Replies file under Requests with their Inbox label"
    );
    assert_eq!(
        registry.render("example.reviewed", &fields, &context),
        Some(RenderedText {
            subject: "Review completed".into(),
            lines: vec!["Ada completed the review".into()],
            action: None,
        }),
        "Stored fields and resolved names reach the registered renderer"
    );
    Ok(())
}

#[test]
fn registry_skips_unknown_type() -> Result<()> {
    let registry = TypeRegistry::new(vec![declaration("example.reviewed", &[])])?;
    assert!(
        registry
            .render("example.removed", &Fields::default(), &render_context())
            .is_none(),
        "A saved row may outlive its registration"
    );
    Ok(())
}

#[test]
fn registry_skips_unreadable_fields() -> Result<()> {
    let registry = TypeRegistry::new(vec![declaration("example.reviewed", &[])])?;
    let fields = Fields(BTreeMap::from([("reviewer".into(), json!(123))]));
    assert!(
        registry
            .render("example.reviewed", &fields, &render_context())
            .is_none(),
        "A reader must skip a row its type cannot render"
    );
    Ok(())
}

fn always() -> EmailRule {
    EmailRule::Always {
        phrase: "review emails".into(),
        pace: EmailPace::AtOnce,
    }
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

fn host_kind(key: &str, label: &str, group: KindGroup) -> UpdateKind {
    UpdateKind::Host(HostKind {
        key: key.into(),
        label: label.into(),
        group,
    })
}

fn render_context() -> RenderContext {
    RenderContext::builder()
        .zone(TimeZone::UTC)
        .released(Arc::new(|_| true))
        .offers_email(true)
        .build()
}

struct AddressedNotice;

impl AddressRead for AddressedNotice {
    fn address<'a>(&'a self, _event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }

    fn still_owed(&self, _record_id: Uuid) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async { Ok(false) })
    }
}

struct ReviewNotice;

impl TypeHandler for ReviewNotice {
    fn fields(&self, _event: &Event) -> Option<Fields> {
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let reviewer = fields.0.get("reviewer")?.as_str()?.parse().ok()?;
        let name = context.names.get(&reviewer)?;
        Some(
            RenderedText::builder()
                .subject("Review completed")
                .lines(vec![format!("{name} completed the review")])
                .build(),
        )
    }
}
