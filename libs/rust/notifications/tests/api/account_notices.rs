use std::sync::Arc;

use anyhow::{Context, Result};
use jiff::tz::TimeZone;
use lorebay_core::Event;
use lorebay_live::InProcessLiveBus;
use lorebay_messages::Message;
use lorebay_notifications::{
    Action, EmailPace, EmailRule, Fields, InboxQuery, InboxUpdate, Link, NotificationClass,
    NotificationType, RecipientDirectory, RenderContext, RenderedText, RowPlace, TypeRegistry,
    UpdateKind, core_types, list_inbox,
};
use lorebay_types::Surface;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::helpers::{
    AT, WEB_BASE, append, moment, released, render_context, until, with_database, worded,
};
use super::pipeline::{Directory, consumer, run};

const TIME_AND_DEVICE: &str = "10:02 AM Berlin time on December 4, 2026 from Firefox on Windows.";
const REVIEW_SETTINGS: &str = "If this wasn't you, review your sign-in and security settings now.";
const RESET_PASSWORD: &str = "If this wasn't you, reset your password from Forgot password; that signs out every other browser.";
const ASK_ADMIN: &str = "If this wasn't you, ask a Server admin for a new setup link.";
const RECOVERY: &str =
    "Every other browser was signed out, and your CLI sign-ins and personal tokens ended.";
const RECOVERY_WITH_WEBHOOKS: &str = "Every other browser was signed out, your CLI sign-ins and personal tokens ended, and your webhooks were paused.";

#[tokio::test]
async fn render_account_notice_gives_zoned_time_and_one_action() -> Result<()> {
    with_database(async |db| {
        let account = Uuid::now_v7();
        let mut directory = Directory::default();
        directory.zones.write().unwrap().insert(account, "Europe/Berlin".into());
        directory.addresses.insert(account, "person@example.com".into());
        let moments = account_moments();
        let events = security_events(account)?;
        let last = events.last().context("missing security events")?.id;
        let registry = TypeRegistry::new(core_types())?;
        assert_eq!(
            registry.types().filter(|notice| notice.key.starts_with("account."))
                .map(|notice| notice.key.as_str()).collect::<Vec<_>>(),
            moments.map(|(_, key, _, _)| key),
            "The account catalog defines the changes for which Lorebay always sends a security email"
        );
        let bus = Arc::new(InProcessLiveBus::default());
        let consumer = consumer(core_types(), directory.clone(), bus, 0)?;
        db.register(consumer.clone()).await?;
        append(&db.database, &events).await?;
        let jobs = run(db, consumer).await?;
        let query = InboxQuery::builder()
            .account_id(account)
            .tenant_id(Uuid::now_v7())
            .limit(10_u64)
            .build();
        let connection = db.database.connection();
        let rows = until(async || {
            let rows = list_inbox(connection, &query).await?;
            Ok(rows.iter().any(|row| row.event_id == last).then_some(rows))
        }).await;
        jobs.stop().await;
        let rows = rows?;
        assert_eq!(rows.len(), 7, "the first sign-in needs no security notice");
        let mut context = render_context()?;
        context.zone = profile_zone(&directory, account).await?;
        for ((kind, key, _, subject), event) in moments.into_iter().zip(&events[1..]) {
            assert_security_declaration(registry.types_for(kind, 1).unwrap(), key);
            let row = rows.iter().find(|row| row.event_id == event.id).context("missing notice")?;
            assert_eq!(row.type_key, key);
            assert_eq!(row.occurred_at, event.occurred_at);
            assert!(
                row.tenant_id.is_none() && row.person_id.is_none(),
                "security notices are available in every namespace of their account"
            );
            assert_saved_notice(&registry, row, kind, subject, &context)?;
        }
        directory.zones.write().unwrap().insert(account, "America/New_York".into());
        context.zone = profile_zone(&directory, account).await?;
        let reread = list_inbox(connection, &query).await?;
        assert!(reread.iter().map(|row| row.id).eq(rows.iter().map(|row| row.id)));
        for row in reread {
            let rendered = registry.render(&row.type_key, &row.fields, &context)
                .context("missing notice renderer")?;
            assert!(rendered.lines.iter().any(|line| line.english().contains("4:02 AM New York time")),
                "the saved event uses the reader's current profile zone");
        }
        Ok(())
    }).await
}

fn security_events(account: Uuid) -> Result<Vec<Event>> {
    let mut first = account_event(
        "account.signed_in",
        "CreateSession",
        json!({"first_sign_in": true, "new_browser": true, "browser": "firefox", "system": "windows"}),
    )?;
    first.account_id = Some(account);
    let mut events = vec![first];
    for (kind, _, operation, _) in account_moments() {
        let mut event = account_event(
            kind,
            operation,
            json!({
                "new_browser": true,
                "browser": "firefox",
                "system": "windows",
                "provider": "github",
                "via": "recovery",
                "after_recovery": false,
                "email": "person@example.com",
                "ip": "192.0.2.90",
                "token": "private-token",
            }),
        )?;
        event.account_id = Some(account);
        events.push(event);
    }
    Ok(events)
}

async fn profile_zone(directory: &Directory, account: Uuid) -> Result<TimeZone> {
    let zones = directory.time_zones(&[account]).await?;
    Ok(TimeZone::get(
        zones.get(&account).context("missing profile zone")?,
    )?)
}

fn assert_saved_notice(
    registry: &TypeRegistry,
    row: &InboxUpdate,
    kind: &str,
    subject: &str,
    context: &RenderContext,
) -> Result<()> {
    let mut fields: Fields =
        serde_json::from_value(json!({"at": AT, "browser": "firefox", "system": "windows"}))?;
    let mut lines = vec![subject.into(), TIME_AND_DEVICE.into()];
    if kind == "account.password_changed" {
        fields.0.insert("after_recovery".into(), json!(true));
        lines.push(RECOVERY.into());
    }
    if matches!(
        kind,
        "account.identity_linked" | "account.identity_unlinked"
    ) {
        fields.0.insert("provider".into(), json!("github"));
        lines.push("The sign-in provider was GitHub.".into());
    }
    assert_eq!(
        row.fields, fields,
        "saved notice details are limited to the facts the reader needs"
    );
    for (surfaces, email, sentence, link) in security_actions() {
        let mut context = context.clone();
        context.released = released(surfaces);
        context.offers_email = email;
        let rendered = registry
            .render(&row.type_key, &row.fields, &context)
            .map(in_english);
        assert_eq!(
            rendered,
            Some(RenderedText {
                subject: subject.into(),
                preheader: None,
                lines: lines.clone(),
                action: Some(expected_action(sentence, link)?),
            }),
            "a stored notice shows local time, includes only reader-safe details, and offers one action"
        );
        context.web_base = None;
        assert_eq!(
            registry
                .render(&row.type_key, &row.fields, &context)
                .and_then(|notice| in_english(notice).action),
            Some(expected_action(sentence, None)?),
            "the reader still gets the action sentence without a web base"
        );
        assert_invalid_bases(registry, row, &mut context, sentence)?;
    }
    if kind == "account.password_changed" {
        let mut context = context.clone();
        context.released = released(&["webhooks"]);
        let rendered = registry
            .render(&row.type_key, &row.fields, &context)
            .context("missing stored recovery notice")?;
        assert_eq!(
            rendered.lines.last().map(Message::english).as_deref(),
            Some(RECOVERY_WITH_WEBHOOKS)
        );
    }
    Ok(())
}

fn assert_invalid_bases(
    registry: &TypeRegistry,
    row: &InboxUpdate,
    context: &mut RenderContext,
    sentence: &str,
) -> Result<()> {
    for (base, private_parts) in [
        (
            "https://sample-user:sample-password@lorebay.example.com/web",
            &["sample-user", "sample-password"][..],
        ),
        (
            "https://lorebay.example.com/web?token=sample-query#sample-fragment",
            &["sample-query", "sample-fragment"][..],
        ),
        ("ftp://lorebay.example.com/web", &[][..]),
        ("http://lorebay.example.com/web", &[][..]),
    ] {
        context.web_base = Some(Url::parse(base)?);
        let action = registry
            .render(&row.type_key, &row.fields, context)
            .and_then(|notice| in_english(notice).action);
        let debug = format!("{context:?}");
        assert_eq!(
            (
                action,
                private_parts.iter().any(|part| debug.contains(part))
            ),
            (Some(expected_action(sentence, None)?), false),
            "an invalid base leaves an action sentence and keeps private URL components out of diagnostics"
        );
    }
    Ok(())
}

type ActionCase = (
    &'static [&'static str],
    bool,
    &'static str,
    Option<(&'static str, &'static str)>,
);

fn security_actions() -> [ActionCase; 3] {
    [
        (
            &["sign_in_security"],
            false,
            REVIEW_SETTINGS,
            Some((
                "Sign-in & security",
                "https://lorebay.example.com/settings/security",
            )),
        ),
        (
            &[],
            true,
            RESET_PASSWORD,
            Some((
                "Forgot password",
                "https://lorebay.example.com/forgot-password",
            )),
        ),
        (&[], false, ASK_ADMIN, None),
    ]
}

#[test]
fn sign_in_raises_notice_only_for_new_browser_after_first_sign_in() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let kind = "account.signed_in";
    let notice = registry.types_for(kind, 1).unwrap();
    for metadata in [
        json!({"new_browser": true, "first_sign_in": true}),
        json!({"new_browser": false, "first_sign_in": false}),
        json!({"new_browser": "true", "first_sign_in": false}),
        json!({"first_sign_in": false}),
    ] {
        let event = account_event(kind, "CreateSession", metadata)?;
        assert!(
            notice.handler.fields(&event).is_none(),
            "Security notices call attention to a new browser only after the account's first sign-in"
        );
    }
    for metadata in [
        json!({"new_browser": true, "first_sign_in": false}),
        json!({"new_browser": true}),
    ] {
        let event = account_event(kind, "CreateSession", metadata)?;
        assert!(
            notice.handler.fields(&event).is_some(),
            "A new browser raises a notice when the event does not identify a first sign-in"
        );
    }
    Ok(())
}

#[test]
fn account_notice_picks_action_from_server_capabilities() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let key = "account.passkey_added";
    let event = account_event(key, "AddAccountEvent", json!({}))?;
    let notice = registry.types_for(key, 1).unwrap();
    let stored = notice.handler.fields(&event).unwrap();
    for (web_base, released, email, sentence, link) in action_base_cases() {
        let mut context = render_context()?;
        context.web_base = Some(Url::parse(web_base)?);
        context.released =
            Arc::new(move |surface| released && surface == Surface("sign_in_security"));
        context.offers_email = email;
        assert_eq!(
            in_english(registry.render(key, &stored, &context).unwrap()).action,
            Some(expected_action(sentence, link)?),
            "The best available security action must lead to the server's public page"
        );
        context.web_base = None;
        assert_eq!(
            in_english(registry.render(key, &stored, &context).unwrap()).action,
            Some(expected_action(sentence, None)?),
            "A reader without a web base still needs instructions for what to do"
        );
    }
    Ok(())
}

type BaseActionCase = (
    &'static str,
    bool,
    bool,
    &'static str,
    Option<(&'static str, &'static str)>,
);

fn action_base_cases() -> [BaseActionCase; 7] {
    let settings = Some((
        "Sign-in & security",
        "https://lorebay.example.com/settings/security",
    ));
    let password = Some((
        "Forgot password",
        "https://lorebay.example.com/forgot-password",
    ));
    [
        (WEB_BASE, true, false, REVIEW_SETTINGS, settings),
        (WEB_BASE, true, true, REVIEW_SETTINGS, settings),
        (WEB_BASE, false, true, RESET_PASSWORD, password),
        (WEB_BASE, false, false, ASK_ADMIN, None),
        (
            "https://lorebay.example.com/web/",
            true,
            true,
            REVIEW_SETTINGS,
            Some((
                "Sign-in & security",
                "https://lorebay.example.com/web/settings/security",
            )),
        ),
        (
            "https://lorebay.example.com/web",
            false,
            true,
            RESET_PASSWORD,
            Some((
                "Forgot password",
                "https://lorebay.example.com/web/forgot-password",
            )),
        ),
        (
            "http://localhost:3000/web/",
            false,
            true,
            RESET_PASSWORD,
            Some((
                "Forgot password",
                "http://localhost:3000/web/forgot-password",
            )),
        ),
    ]
}

fn assert_security_declaration(notice: &NotificationType, key: &str) {
    assert_eq!(
        notice
            .moments
            .values()
            .map(Vec::as_slice)
            .collect::<Vec<_>>(),
        [&[1][..]],
        "The renderer may consume only its account event's first schema"
    );
    assert_eq!(
        (
            notice.key.as_str(),
            notice.class,
            notice.update_kind.as_ref(),
            notice.row
        ),
        (
            key,
            NotificationClass::Security,
            Some(&UpdateKind::Security),
            RowPlace::EventScope
        ),
        "Account changes belong in Priority and in each namespace's account updates"
    );
    assert_eq!(
        worded(&notice.email),
        EmailRule::Always {
            footer: "Lorebay always sends security emails. You can't turn them off.".into(),
            listed: None,
            pace: EmailPace::AtOnce
        },
        "A reader must receive security emails without a preference or a batching delay"
    );
    assert!(
        notice.surface.is_none() && notice.address.is_none(),
        "Account security notices apply on every server and are about the account itself"
    );
}

#[test]
fn password_notice_explains_effects_of_recovery() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let key = "account.password_changed";
    for (metadata, recovered) in [
        (json!({"via": "recovery", "after_recovery": false}), true),
        (json!({"via": "settings", "after_recovery": true}), false),
        (json!({"via": "setup_link"}), false),
    ] {
        let event = account_event(key, "ChangePassword", metadata)?;
        let stored = registry
            .types_for(key, 1)
            .unwrap()
            .handler
            .fields(&event)
            .unwrap();
        assert_eq!(
            stored.0.get("after_recovery"),
            Some(&json!(recovered)),
            "Only the event's recovery reason establishes that a password change followed recovery"
        );
        for (webhooks, explanation) in [(false, RECOVERY), (true, RECOVERY_WITH_WEBHOOKS)] {
            let mut context = render_context()?;
            context.released = Arc::new(move |surface| webhooks && surface == Surface("webhooks"));
            let mut expected = vec![
                "Your Lorebay password changed",
                "10:02 AM Berlin time on December 4, 2026.",
            ];
            expected.extend(recovered.then_some(explanation));
            assert_eq!(
                registry.render(key, &stored, &context).unwrap().lines,
                expected,
                "A reader should see which credentials recovery ended and whether it paused webhooks"
            );
        }
    }
    Ok(())
}

#[test]
fn sign_in_link_notice_omits_unrecognized_details() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let key = "account.sign_in_linked";
    let event = account_event(
        "account.identity_linked",
        "AddIdentity",
        json!({
            "browser": "person@example.com",
            "system": "192.0.2.90",
            "provider": "private-token",
            "text": "Private request text",
            "code": "private-code",
            "after_recovery": true,
            "at": "2026-06-01T10:00:00Z",
        }),
    )?;
    let stored = registry
        .types_for(&event.kind, 1)
        .unwrap()
        .handler
        .fields(&event)
        .unwrap();
    assert_eq!(
        stored,
        serde_json::from_value(
            json!({"at": AT, "browser": "other", "system": "other", "provider": "other"})
        )?,
        "Unrecognized metadata may contain personal details and cannot be kept as notice fields"
    );
    let mut unrecognized = Fields(event.metadata.into_iter().collect());
    unrecognized.0.insert("at".into(), json!(AT));
    let context = render_context()?;
    for candidate in [stored, unrecognized] {
        assert_eq!(
            registry.render(key, &candidate, &context).map(in_english),
            Some(RenderedText {
                subject: "A way to sign in was linked to your Lorebay account".into(),
                preheader: None,
                lines: vec![
                    "A way to sign in was linked to your Lorebay account".into(),
                    "10:02 AM Berlin time on December 4, 2026.".into(),
                ],
                action: Some(expected_action(ASK_ADMIN, None)?),
            }),
            "Saved fields can also contain unsupported values that the reader must never see"
        );
    }
    Ok(())
}

fn account_moments() -> [(&'static str, &'static str, &'static str, &'static str); 7] {
    [
        (
            "account.signed_in",
            "account.new_browser_sign_in",
            "CreateSession",
            "New sign-in to your Lorebay account",
        ),
        (
            "account.password_changed",
            "account.password_changed",
            "ChangePassword",
            "Your Lorebay password changed",
        ),
        (
            "account.email_changed",
            "account.email_changed",
            "ChangeProfile",
            "Your Lorebay email address changed",
        ),
        (
            "account.identity_linked",
            "account.sign_in_linked",
            "AddIdentity",
            "A way to sign in was linked to your Lorebay account",
        ),
        (
            "account.identity_unlinked",
            "account.sign_in_unlinked",
            "RemoveIdentity",
            "A way to sign in was unlinked from your Lorebay account",
        ),
        (
            "account.passkey_added",
            "account.passkey_added",
            "AddAccountEvent",
            "A passkey was added to your Lorebay account",
        ),
        (
            "account.passkey_removed",
            "account.passkey_removed",
            "RemovePasskey",
            "A passkey was removed from your Lorebay account",
        ),
    ]
}

fn account_event(kind: &str, operation: &str, metadata: Value) -> Result<Event> {
    let mut event = moment(kind, operation, serde_json::from_value(metadata)?)?;
    event.account_id = Some(Uuid::now_v7());
    Ok(event)
}

/// The text with its messages worded in English, so a test compares them as text.
fn in_english(text: RenderedText) -> RenderedText {
    RenderedText {
        subject: text.subject.english().into(),
        preheader: text.preheader.map(|words| words.english().into()),
        lines: text
            .lines
            .iter()
            .map(|line| line.english().into())
            .collect(),
        action: text.action.map(|action| Action {
            sentence: action.sentence.map(|words| words.english().into()),
            link: action.link.map(|link| Link {
                label: link.label.english().into(),
                url: link.url,
            }),
        }),
    }
}

fn expected_action(sentence: &str, link: Option<(&str, &str)>) -> Result<Action> {
    let link = link
        .map(|(label, url)| {
            Url::parse(url).map(|url| Link {
                label: label.into(),
                url,
            })
        })
        .transpose()?;
    Ok(Action {
        sentence: Some(sentence.into()),
        link,
    })
}
