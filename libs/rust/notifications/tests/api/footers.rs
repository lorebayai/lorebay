use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_notifications::{
    CurrentNotification, Delivery, DeliveryState, EmailClass, NotificationClass, NotificationFacts,
    RenderedEmail, TypeRegistry, core_types, list_deliveries,
};
use serde_json::json;
use uuid::Uuid;

use super::delivery::HostNotice;
use super::delivery::{EXPORT, PREVIOUS, account_mail, always, declaration, queue_mail};
use super::helpers::{
    AT, CapturingNotifier, TestClock, run_worker, until, with_database, worker_settings,
};

#[tokio::test]
async fn always_sent_footer_says_lorebay_always_sends_it() -> Result<()> {
    with_database(async |db| {
        let start = AT.parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(start));
        let notifier = Arc::new(CapturingNotifier::answering([
            Delivery::Sent {
                message: Some("bad\0receipt".into()),
            },
            Delivery::Sent {
                message: Some("ü".repeat(257)),
            },
        ]));
        let (password, mut directory) = account_mail(1, start)?;
        let account = password.account_id.context("missing account")?;
        let mut export = password.clone();
        export.id = Uuid::now_v7();
        export.kind = EXPORT.into();
        let mut change = password.clone();
        change.id = Uuid::now_v7();
        change.kind = "account.email_changed".into();
        change.metadata.insert("via".into(), json!("password"));
        directory.previous.insert(change.id, PREVIOUS.into());
        for event in [&export, &change] {
            directory.current.insert(
                (account, event.id),
                CurrentNotification::Ready(NotificationFacts::default()),
            );
        }
        let mut types = core_types();
        let mut notice = declaration(EXPORT, NotificationClass::Transactional, always());
        let preheader = Some(r#"Preview <tag> & "quoted" 'single'"#.into());
        notice.handler = Arc::new(HostNotice { preheader });
        types.push(notice);
        queue_mail(
            db,
            types.clone(),
            &directory,
            &clock,
            &[password, export, change],
        )
        .await?;
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
        let rows = until(async || {
            let rows = list_deliveries(db.database.connection(), account).await?;
            Ok(
                (rows.len() == 3 && rows.iter().all(|row| row.state == DeliveryState::Sent))
                    .then_some(rows),
            )
        })
        .await;
        jobs.stop().await;
        let rows = rows?;
        assert!(
            rows.iter()
                .all(|row| row.address.is_none() && row.provider_message.is_none())
        );
        assert_footers(&notifier.emails())
    })
    .await
}

fn assert_footers(emails: &[RenderedEmail]) -> Result<()> {
    assert_eq!(emails.len(), 3);
    let security = emails
        .iter()
        .find(|email| email.class == EmailClass::Security && email.to != PREVIOUS)
        .context("the password notice sends to the currently verified address")?;
    assert_eq!(
        security
            .text
            .matches("Your Lorebay password changed")
            .count(),
        1,
        "the body doesn't repeat the heading"
    );
    let export = emails
        .iter()
        .find(|email| email.class == EmailClass::Transactional)
        .context("the Host's transactional email was sent")?;
    for (email, always) in [
        (security, "Lorebay always sends security emails."),
        (export, "Lorebay always sends emails about your exports."),
    ] {
        let always = format!("{always} You can't turn them off.");
        let why = "You're receiving this email because it's about your Lorebay account.";
        for (part, always, why) in [
            (&email.text, always.as_str(), why),
            (
                &email.html,
                &always.replace('\'', "&#39;"),
                &why.replace('\'', "&#39;"),
            ),
        ] {
            let first = part
                .find(always)
                .context("the email names the Always sent policy")?;
            let second = part
                .find(why)
                .context("the email explains why the person receives it")?;
            assert!(
                first < second,
                "The Always sent policy precedes the reason for the email"
            );
        }
        assert!(email.unsubscribe.is_none());
        assert_eq!(email.from, "Lorebay <notices@example.test>");
    }
    assert!(security.text.contains("10:02 AM Berlin time"));
    assert_eq!(
        security.html.matches("<a").count(),
        2,
        "the logo and the button"
    );
    assert!(emails.iter().any(|email| email.to == PREVIOUS));
    let plain = "Your update\n\n\n\n\nLorebay always sends emails about your exports. You can't turn them off.\n\
                 You're receiving this email because it's about your Lorebay account.";
    assert_eq!(export.text, plain);
    assert_hidden_preview(export, security)
}

fn assert_hidden_preview(export: &RenderedEmail, security: &RenderedEmail) -> Result<()> {
    let preview = "Preview &#60;tag&#62; &#38; &#34;quoted&#34; &#39;single&#39;";
    assert_eq!(export.html.matches(preview).count(), 1);
    let (before_table, _) = export.html.split_once("<table").context("missing table")?;
    let (_, body) = before_table.split_once("<body").context("missing body")?;
    let (_, div) = body.split_once("<div").context("missing preview")?;
    let (attrs, text) = div.split_once('>').context("unclosed opening tag")?;
    let hidden = r#"aria-hidden="true""#;
    let (_, css) = attrs.split_once("style=\"").context("missing style")?;
    let (css, _) = css.split_once('"').context("unclosed style")?;
    let style = "display: none; max-height: 0; overflow: hidden; opacity: 0; mso-hide: all";
    let rules = css.trim().trim_end_matches(';').split(';').map(str::trim);
    assert!(attrs.contains(hidden) && rules.eq(style.split("; ")));
    assert_eq!(text.trim().strip_suffix("</div>"), Some(preview));
    assert!(!export.html.contains("<tag>") && !security.html.contains(hidden));
    Ok(())
}
