use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::Event;
use lorebay_messages::Locale;
use lorebay_notifications::{
    AddressRead, AddressedSend, Category, Channel, DIGEST_TYPE_KEY, EmailClass, EmailPace,
    EmailRule, EventPolicy, Fields, HostKind, KindGroup, NotificationClass, NotificationType,
    NotifierCapabilities, RELAY_COPY_TYPE_KEY, RelayCopy, RenderContext, RenderedText, TypeHandler,
    TypeRegistry, TypeRegistryError, UpdateKind, always_sent, core_types,
};
use lorebay_types::Surface;
use serde_json::json;
use uuid::Uuid;

use crate::helpers::named;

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
    for key in [DIGEST_TYPE_KEY, RELAY_COPY_TYPE_KEY] {
        assert_eq!(
            TypeRegistry::new(vec![declaration(key, &[])]).unwrap_err(),
            TypeRegistryError::ReservedKey { key: key.into() },
            "A declaration cannot claim a key held for the crate's own emails"
        );
    }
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

    let mut extra_inbox = declaration(key, &[]);
    extra_inbox.class = NotificationClass::Activity { category: None };
    extra_inbox.email = always();
    extra_inbox.address = Some(Arc::new(AddressedNotice));
    extra_inbox.extra_policies = vec![
        EventPolicy::builder()
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Answer))
            .email(always())
            .build(),
    ];
    assert_eq!(
        TypeRegistry::new(vec![extra_inbox]).unwrap_err(),
        TypeRegistryError::AddressedInbox { key: key.into() },
        "Extra policies on an addressed email cannot claim an Inbox kind"
    );
}

#[test]
fn registry_enforces_class_and_email_matrix() {
    let key = "example.reviewed";
    let rules = matrix_rules();
    let address_read: Arc<dyn AddressRead> = Arc::new(AddressedNotice);
    for (class, plain, addressed) in [
        (
            NotificationClass::Activity { category: None },
            [false, false, true, false, false],
            [true, false, false, false, false],
        ),
        (
            NotificationClass::Activity {
                category: Some(Category::Digest),
            },
            [false, true, false, false, false],
            [false; 5],
        ),
        (
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            [false, true, false, false, true],
            [false; 5],
        ),
        (
            NotificationClass::Security,
            [true, false, false, false, false],
            [false; 5],
        ),
        (
            NotificationClass::Transactional,
            [true, false, true, false, false],
            [false; 5],
        ),
    ] {
        for (address, outcomes) in [(None, plain), (Some(address_read.clone()), addressed)] {
            for (email, accepted) in rules.iter().zip(outcomes) {
                assert_matrix_case(key, class, email, &address, accepted);
            }
        }
    }
}

fn assert_matrix_case(
    key: &str,
    class: NotificationClass,
    email: &EmailRule,
    address: &Option<Arc<dyn AddressRead>>,
    accepted: bool,
) {
    let expected_error = (!accepted).then(|| TypeRegistryError::ClassAndEmail { key: key.into() });
    let mut notice = declaration(key, &[]);
    notice.class = class;
    notice.email = email.clone();
    notice.address = address.clone();
    notice.update_kind = None;
    assert_eq!(
        TypeRegistry::new(vec![notice]).err(),
        expected_error,
        "A notification declaration must match the email policy for its class and address read"
    );
    let mut extra = declaration(key, &[]);
    if address.is_some() {
        extra.class = NotificationClass::Activity { category: None };
        extra.email = always();
    }
    extra.address = address.clone();
    extra.extra_policies = vec![
        EventPolicy::builder()
            .class(class)
            .email(email.clone())
            .build(),
    ];
    assert_eq!(
        TypeRegistry::new(vec![extra]).err(),
        expected_error,
        "Every extra policy must obey the same class and email matrix"
    );
}

fn matrix_rules() -> [EmailRule; 5] {
    [
        always(),
        EmailRule::ByCategory {
            pace: EmailPace::Batched,
        },
        EmailRule::Never,
        EmailRule::Always {
            footer: "Lorebay always sends emails about your exports. You can't turn them off."
                .into(),
            listed: Some("your exports".into()),
            pace: EmailPace::Reminder,
        },
        EmailRule::ByCategory {
            pace: EmailPace::Reminder,
        },
    ]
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
        let mut extra = declaration("example.reviewed", &[]);
        extra.extra_policies = vec![
            EventPolicy::builder()
                .class(NotificationClass::Transactional)
                .update_kind(Some(host_kind(key, label, KindGroup::ResultsAndTasks)))
                .email(EmailRule::Never)
                .build(),
        ];
        assert_eq!(
            TypeRegistry::new(vec![extra]).unwrap_err(),
            TypeRegistryError::MalformedHostKind { key: key.into() },
            "a Host kind inside an extra policy also needs a valid key and label"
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
        let mut combined = declaration("example.reviewed", &[]);
        combined.update_kind = Some(host_kind(key, "Review", KindGroup::ResultsAndTasks));
        combined.extra_policies = vec![
            EventPolicy::builder()
                .class(NotificationClass::Transactional)
                .update_kind(Some(host_kind(key, label, group)))
                .email(EmailRule::Never)
                .build(),
        ];
        assert_eq!(
            TypeRegistry::new(vec![combined]).unwrap_err(),
            TypeRegistryError::ConflictingHostKind { key: key.into() },
            "An extra policy cannot redefine a Host kind with another label or group"
        );
    }
}

#[test]
fn registry_rejects_conflicting_batched_categories() -> Result<()> {
    let key = "example.reviewed";
    let mut conflicting = batched_declaration(key, Category::Digest);
    conflicting.extra_policies = vec![batched_policy(Category::WaitingOnYou, None)];
    assert_eq!(
        TypeRegistry::new(vec![conflicting]).unwrap_err(),
        TypeRegistryError::ConflictingBatchedCategory { key: key.into() },
        "A type cannot declare batched policies with conflicting Activity categories"
    );

    let mut extra_conflicting = declaration(key, &[]);
    extra_conflicting.extra_policies = vec![
        batched_policy(Category::Digest, Some(UpdateKind::Task)),
        batched_policy(Category::WaitingOnYou, Some(UpdateKind::Result)),
    ];
    assert_eq!(
        TypeRegistry::new(vec![extra_conflicting]).unwrap_err(),
        TypeRegistryError::ConflictingBatchedCategory { key: key.into() },
        "Extra policies cannot declare batched policies with conflicting Activity categories"
    );

    let mut same_category = batched_declaration("example.same_category", Category::WaitingOnYou);
    same_category.extra_policies = vec![batched_policy(
        Category::WaitingOnYou,
        Some(UpdateKind::Result),
    )];

    let mut mixed_paces = batched_declaration("example.mixed_paces", Category::Digest);
    mixed_paces.extra_policies = vec![
        policy(NotificationClass::Transactional, EmailRule::Never),
        policy(NotificationClass::Transactional, always()),
        policy(
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            EmailRule::ByCategory {
                pace: EmailPace::Reminder,
            },
        ),
    ];

    let registry = TypeRegistry::new(vec![same_category, mixed_paces])?;
    assert!(registry.get("example.same_category").is_some());
    assert!(registry.get("example.mixed_paces").is_some());
    Ok(())
}

fn batched_declaration(key: &str, category: Category) -> NotificationType {
    let mut notice = declaration(key, &[]);
    notice.class = NotificationClass::Activity {
        category: Some(category),
    };
    notice.email = EmailRule::ByCategory {
        pace: EmailPace::Batched,
    };
    notice
}

fn batched_policy(category: Category, update_kind: Option<UpdateKind>) -> EventPolicy {
    EventPolicy::builder()
        .class(NotificationClass::Activity {
            category: Some(category),
        })
        .update_kind(update_kind)
        .email(EmailRule::ByCategory {
            pace: EmailPace::Batched,
        })
        .build()
}

fn policy(class: NotificationClass, email: EmailRule) -> EventPolicy {
    EventPolicy::builder().class(class).email(email).build()
}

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
            subject: "Review completed".into(),
            preheader: None,
            lines: vec!["Ada completed the review".into()],
            action: None,
        }),
        "Stored fields and resolved names reach the registered renderer"
    );
    Ok(())
}

#[test]
fn registry_skips_unknown_type_and_unreadable_fields() -> Result<()> {
    let registry = TypeRegistry::new(vec![declaration("example.reviewed", &[])])?;
    let unreadable = Fields(BTreeMap::from([("reviewer".into(), json!(123))]));
    for (key, fields) in [
        ("example.removed", Fields::default()),
        ("example.reviewed", unreadable),
    ] {
        assert!(
            registry.render(key, &fields, &render_context()).is_none(),
            "A saved row may outlive its registration or its field format, so a reader skips it"
        );
    }
    Ok(())
}

#[test]
fn always_sent_lists_released_supported_phrases_in_declaration_order() -> Result<()> {
    let registry = always_sent_registry()?;
    assert_core_types_registered(&registry);
    let all = NotifierCapabilities {
        channels: vec![Channel::Email],
        classes: vec![
            EmailClass::Activity,
            EmailClass::Security,
            EmailClass::Transactional,
        ],
    };
    assert_eq!(
        always_sent(&registry, &all, |_| true),
        "Security, your exports, changes to your access, answers to your requests, copies of decisions recorded in your name, review receipts, accepted handoffs, and extra policy receipts.",
        "the account setting groups Security, places the intrinsic copy before Host phrases, and omits dormant types"
    );
    assert_eq!(
        always_sent(&registry, &all, |_| false),
        "Security, your exports, changes to your access, answers to your requests, copies of decisions recorded in your name, accepted handoffs, and extra policy receipts.",
        "unreleased Host declarations add no words, while Core copies remain listed"
    );

    let activity_only = NotifierCapabilities {
        channels: vec![Channel::Email],
        classes: vec![EmailClass::Activity],
    };
    assert_eq!(
        always_sent(&registry, &activity_only, |_| true),
        "",
        "an addressed email gives an account no always-sent setting"
    );
    let transactional_only = NotifierCapabilities {
        channels: vec![Channel::Email],
        classes: vec![EmailClass::Transactional],
    };
    assert_eq!(
        always_sent(&registry, &transactional_only, |_| true),
        "Your exports, changes to your access, answers to your requests, copies of decisions recorded in your name, review receipts, accepted handoffs, and extra policy receipts.",
        "relay copies need a transactional identity independently of other classes"
    );
    let core = TypeRegistry::new(core_types())?;
    assert!(
        always_sent(&core, &transactional_only, |_| true)
            .contains("copies of decisions recorded in your name")
    );
    let export = always_declaration("example.exports", "your exports");
    let mut security = always_declaration("example.sign_in", "account sign-ins");
    security.class = NotificationClass::Security;
    let duplicate = always_declaration("example.security_copy", "Security");
    let host = TypeRegistry::new(vec![export, security.clone(), duplicate.clone()])?;
    assert_eq!(
        always_sent(&host, &all, |_| true),
        "Your exports and security.",
        "Only the start of the sentence is capitalized"
    );
    let host = TypeRegistry::new(vec![security, duplicate])?;
    assert_eq!(
        always_sent(&host, &all, |_| true),
        "Security.",
        "The capitalized Host phrase names the same always-sent group"
    );
    Ok(())
}

fn assert_core_types_registered(registry: &TypeRegistry) {
    for key in [
        "spaces.added",
        "spaces.removed",
        "spaces.goals_received",
        "goals.changed",
        "goals.ready_to_confirm",
        "tasks.finished",
        "tasks.canceled",
        "tasks.taken_over",
        "tasks.verdict",
        "knowledge.out_of_date",
        "comments.mentioned",
        "agents.new_sign_in",
        "agents.sign_in_unused",
        "agents.sign_in_cut_off",
        "agents.disconnected",
        "agents.declined",
        "agents.removed_from_space",
        "agents.ok_given",
        "tokens.stopped",
        "requests.answered",
        "decisions.recorded",
        "decisions.answered",
    ] {
        assert!(
            registry.get(key).is_some(),
            "the core catalog lists {key} beside a Host's types without overlap"
        );
    }
}

fn always_sent_registry() -> Result<TypeRegistry> {
    const REVIEWS: Surface = Surface("example_reviews");
    let mut review = always_declaration("example.z_review", "review receipts");
    review.surface = Some(REVIEWS);
    let handoff = always_declaration("example.a_handoff", "accepted handoffs");
    let duplicate = always_declaration("example.b_repeat", "accepted handoffs");
    let mut security = always_declaration("example.c_security", "second sign-in notices");
    security.class = NotificationClass::Security;
    let mut relay = declaration("example.d_decision", &[("example.decided", &[1])]);
    relay.class = NotificationClass::Activity { category: None };
    relay.relay_copy = RelayCopy::QuestionAnswer;
    relay.surface = Some(REVIEWS);
    let mut addressed = always_declaration("example.e_confirm", "setup confirmation links");
    addressed.class = NotificationClass::Activity { category: None };
    addressed.address = Some(Arc::new(AddressedNotice));
    addressed.relay_copy = RelayCopy::On;
    let mut dormant = always_declaration("example.f_dormant", "dormant notices");
    dormant.moments = [("example.dormant".into(), Vec::new())].into();
    let mut extra = declaration("example.g_extra", &[("example.extra", &[1])]);
    extra.extra_policies = vec![
        EventPolicy::builder()
            .class(NotificationClass::Transactional)
            .email(EmailRule::Always {
                footer: "Lorebay always sends extra policy receipts. You can't turn them off."
                    .into(),
                listed: Some("extra policy receipts".into()),
                pace: EmailPace::AtOnce,
            })
            .build(),
    ];

    let mut registry = core_types();
    registry.extend([
        review, handoff, duplicate, security, relay, addressed, dormant, extra,
    ]);
    Ok(TypeRegistry::new(registry)?)
}

#[test]
fn policy_for_rejects_undeclared_override() {
    struct UndeclaredPolicyNotice;

    impl TypeHandler for UndeclaredPolicyNotice {
        fn fields(&self, _event: &Event) -> Option<Fields> {
            None
        }

        fn policy(&self, _fields: &Fields) -> Option<EventPolicy> {
            Some(
                EventPolicy::builder()
                    .class(NotificationClass::Transactional)
                    .update_kind(Some(UpdateKind::Result))
                    .email(EmailRule::Never)
                    .build(),
            )
        }

        fn render(&self, _fields: &Fields, _context: &RenderContext) -> Option<RenderedText> {
            None
        }
    }

    let mut notice = declaration("example.undeclared", &[]);
    notice.handler = Arc::new(UndeclaredPolicyNotice);
    assert!(
        notice.policy_for(&Fields::default()).is_none(),
        "TypeHandler::policy cannot select an EventPolicy missing from extra_policies"
    );
}

fn always_declaration(key: &str, listed: &str) -> NotificationType {
    let mut notice = declaration(key, &[(key, &[1])]);
    notice.email = EmailRule::Always {
        footer: format!("Lorebay always sends {listed}.").into(),
        listed: Some(listed.into()),
        pace: EmailPace::AtOnce,
    };
    notice
}

fn always() -> EmailRule {
    EmailRule::Always {
        footer: "Lorebay always sends review emails. You can't turn them off.".into(),
        listed: Some("review emails".into()),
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

    fn send<'a>(
        &'a self,
        _record_id: Uuid,
        _context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>> {
        Box::pin(async { Ok(AddressedSend::Ended) })
    }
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
                .subject("Review completed")
                .lines(vec![format!("{name} completed the review").into()])
                .build(),
        )
    }
}
