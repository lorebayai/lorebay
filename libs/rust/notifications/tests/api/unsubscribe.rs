use std::collections::BTreeMap;
use std::error::Error;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::DateTime;
use lorebay_database::WriteError;
use lorebay_messages::Locale;
use lorebay_notifications::{
    Category, Choice, Config, CurrentNotification, DEFAULT_DIGEST_TIMER, DeliveryState, EmailClass,
    NotificationFacts, NotificationPreferences, TypeRegistry, UnsubscribeAccountStatus,
    UnsubscribeError, UnsubscribeKeys, core_types, notification_preferences, one_click_unsubscribe,
    unsubscribe, unsubscribe_page, unsubscribe_token,
};
use lorebay_types::Clock;
use sea_orm::DbErr;
use url::Url;
use uuid::Uuid;

use super::delivery::{TEST_ADDRESS, delivery_when, queue_mail};
use super::digest::{add_member, run_digest, seed_schedule};
use super::helpers::{
    CapturingNotifier, TestClock, TestDatabase, named, run_worker, seed_directory, with_database,
    worker_settings,
};
use super::pipeline::{Directory, account_event, fan_out};

#[tokio::test]
async fn unsubscribe_turns_off_only_linked_category() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::now_v7();
        let keys = keys()?;
        let signed = unsubscribe_token(&keys, account, Category::Digest)?;
        let token = token_from_prefixed_links(&signed)?;

        for _ in 0..2 {
            let result = unsubscribe(
                database,
                &keys,
                &token,
                &[Category::Digest],
                async |_, id| {
                    assert_eq!(
                        id, account,
                        "the lifecycle lookup takes its account from the token"
                    );
                    Ok(UnsubscribeAccountStatus::Active)
                },
            )
            .await?;
            assert_eq!(result, (account, Category::Digest));
            assert_eq!(
                notification_preferences(database.connection(), account).await?,
                NotificationPreferences {
                    digest: Choice::Off,
                    waiting_on_you: Choice::On
                },
                "the opt-out applies to this category even when the link is reused"
            );
        }
        Ok(())
    })
    .await
}

fn token_from_prefixed_links(signed: &str) -> Result<String> {
    let web_base = Url::parse("https://lorebay.example.com/teams/local%20host/?old=1#heading")?;
    let page = unsubscribe_page(&web_base, signed, &Locale::ENGLISH);
    let one_click = one_click_unsubscribe(&web_base, signed);
    assert_eq!(page.path(), "/teams/local%20host/notifications/unsubscribe");
    assert_eq!(
        one_click.path(),
        "/teams/local%20host/web/email-unsubscribes"
    );
    for url in [&page, &one_click] {
        assert_eq!(
            url.fragment(),
            None,
            "Both links open their own destination"
        );
    }
    assert_eq!(
        one_click.query_pairs().count(),
        1,
        "The token is the only parameter"
    );
    assert_eq!(
        page.query_pairs().map(|(name, _)| name).collect::<Vec<_>>(),
        ["token", "lang"]
    );
    let token = one_click
        .query_pairs()
        .find_map(|(name, token)| (name == "token").then_some(token))
        .context("the one-click link carries the credential for the preference change")?;
    assert!(
        page.query_pairs()
            .any(|(name, value)| name == "token" && value == token)
    );
    Ok(token.into_owned())
}

#[tokio::test]
async fn unsubscribe_writes_only_for_active_accounts() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let keys = keys()?;
        for status in [
            UnsubscribeAccountStatus::Deleting,
            UnsubscribeAccountStatus::Gone,
        ] {
            let account = Uuid::now_v7();
            let token = unsubscribe_token(&keys, account, Category::WaitingOnYou)?;
            let result = unsubscribe(
                database,
                &keys,
                &token,
                &[Category::WaitingOnYou],
                async |_, id| {
                    assert_eq!(id, account);
                    Ok(status)
                },
            )
            .await?;
            assert_eq!(
                result,
                (account, Category::WaitingOnYou),
                "the response keeps account lifecycle private"
            );
            assert_eq!(
                notification_preferences(database.connection(), account).await?,
                NotificationPreferences::default(),
                "a signed link cannot recreate choices during or after account deletion"
            );
        }

        let account = Uuid::now_v7();
        let token = unsubscribe_token(&keys, account, Category::WaitingOnYou)?;
        let result = unsubscribe(
            database,
            &keys,
            &token,
            &[Category::WaitingOnYou],
            async |_, _| Err(DbErr::Custom(ACCOUNT_LOOKUP_DIAGNOSTIC.into())),
        )
        .await;
        let Err(error @ UnsubscribeError::Database(_)) = result else {
            anyhow::bail!("an unavailable read requires retry with its database cause preserved");
        };
        assert_lookup_failure(&error)?;
        assert_eq!(
            notification_preferences(database.connection(), account).await?,
            NotificationPreferences::default()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn unsubscribe_rejects_link_without_authority() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::now_v7();
        let keys = keys()?;
        let unsupported = unsubscribe_token(&keys, account, Category::WaitingOnYou)?;
        let signed = unsubscribe_token(&keys, account, Category::Digest)?;
        for token in [unsupported, signed + "="] {
            let result = unsubscribe(
                database,
                &keys,
                &token,
                &[Category::Digest],
                async |_, _| {
                    Err(DbErr::Custom(
                        "account read requires an authorized token".into(),
                    ))
                },
            )
            .await;
            assert!(
                matches!(result, Err(UnsubscribeError::Invalid)),
                "rejection precedes the account read"
            );
        }
        assert_eq!(
            notification_preferences(database.connection(), account).await?,
            NotificationPreferences::default(),
            "both choices survive a rejected opt-out"
        );
        Ok(())
    })
    .await
}

const ACCOUNT_LOOKUP_DIAGNOSTIC: &str = "fixture-private-account-lookup-detail";

fn assert_lookup_failure(error: &UnsubscribeError) -> Result<()> {
    for rendered in [
        format!("{error}"),
        format!("{error:#}"),
        format!("{error:?}"),
        format!("{error:#?}"),
    ] {
        assert!(
            !rendered.contains(ACCOUNT_LOOKUP_DIAGNOSTIC),
            "caller diagnostics keep account lookup details private"
        );
    }
    let write = error
        .source()
        .and_then(|source| source.downcast_ref::<WriteError<DbErr>>())
        .context("a caller can identify the bounded write failure through its source")?;
    assert!(matches!(write, WriteError::Operation(_)));
    let cause = write
        .source()
        .and_then(|source| source.downcast_ref::<DbErr>());
    assert!(
        matches!(cause, Some(DbErr::Custom(detail)) if detail == ACCOUNT_LOOKUP_DIAGNOSTIC),
        "investigation retains the original database diagnostic as a typed cause"
    );
    Ok(())
}

pub(super) fn keys() -> Result<UnsubscribeKeys> {
    keys_with(0x83)
}

fn keys_with(byte: u8) -> Result<UnsubscribeKeys> {
    let config = Config::builder()
        .unsubscribe_keys(BTreeMap::from([(
            6,
            URL_SAFE_NO_PAD.encode([byte; 32]).into(),
        )]))
        .build();
    UnsubscribeKeys::from_config(&config)?.context("the configured key is available to sign links")
}

#[tokio::test]
async fn unsubscribe_link_turns_the_preference_off() -> Result<()> {
    with_database(async |db| {
        let (clock, account, directory) = prepare_digest(db).await?;
        let keys = keys()?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(
            directory.clone(),
            clock.clone(),
            notifier.clone(),
            Some(keys.clone()),
        )?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let result = async {
            delivery_when(db, account, |row| row.state == DeliveryState::Sent).await?;
            let emails = notifier.emails();
            let email = &emails[0];
            assert!(
                email
                    .text
                    .contains("/team/notifications/unsubscribe?token=")
            );
            assert!(email.text.contains("/team/settings/notifications"));
            let link = email
                .unsubscribe
                .as_ref()
                .context("the category email has a one-click URL")?;
            assert_eq!(link.path(), "/team/web/email-unsubscribes");
            let token = link
                .query_pairs()
                .find_map(|(name, token)| (name == "token").then_some(token))
                .context("the delivered URL authorizes the preference change")?;
            assert_eq!(
                apply_link(db, &keys, &token).await?,
                (account, Category::Digest)
            );
            assert_eq!(
                notification_preferences(db.database.connection(), account)
                    .await?
                    .digest,
                Choice::Off
            );
            let invalid = unsubscribe_token(&keys_with(0x84)?, account, Category::Digest)?;
            assert!(matches!(
                apply_link(db, &keys, &invalid).await,
                Err(UnsubscribeError::Invalid)
            ));

            clock.set("2026-12-05T07:00:00Z".parse()?);
            run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (account, 2)).await?;
            let skipped =
                delivery_when(db, account, |row| row.state == DeliveryState::Skipped).await?;
            assert_eq!(skipped.reason.as_deref(), Some("category_off"));
            assert_eq!(notifier.emails().len(), 1);
            Ok(())
        }
        .await;
        jobs.stop().await;
        result
    })
    .await
}

#[tokio::test]
async fn missing_unsubscribe_keys_hold_only_category_email() -> Result<()> {
    with_database(async |db| {
        let (clock, account, mut directory) = prepare_digest(db).await?;
        let mut event = account_event(1)?;
        event.occurred_at = DateTime::from(clock.now());
        directory.current.insert(
            (account, event.id),
            CurrentNotification::Ready(NotificationFacts::default()),
        );
        queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let result = async {
            let digest = delivery_when(db, account, |row| {
                row.reason.as_deref() == Some("provider_retry")
            })
            .await?;
            assert_eq!(
                (digest.purpose.as_str(), digest.state),
                ("digest", DeliveryState::Pending)
            );
            let security =
                delivery_when(db, account, |row| row.state == DeliveryState::Sent).await?;
            assert_eq!(security.class, EmailClass::Security);
            assert_eq!(notifier.emails().len(), 1);
            Ok(())
        }
        .await;
        jobs.stop().await;
        result
    })
    .await
}

async fn prepare_digest(db: &TestDatabase) -> Result<(Arc<TestClock>, Uuid, Directory)> {
    let (mut event, mut directory) = fan_out(1)?;
    let account = Uuid::from_u128(1);
    let tenant = event.tenant_id.context("missing tenant")?;
    let person = event.recipients[0];
    add_member(&mut directory, account, tenant, person, "Europe/Berlin");
    directory.addresses.insert(account, TEST_ADDRESS.into());
    directory.current_digest.insert(
        (account, event.id),
        CurrentNotification::Ready(NotificationFacts::default()),
    );
    directory.digest_scopes.insert(
        (account, tenant),
        CurrentNotification::Ready(NotificationFacts {
            comment: None,
            names: [(tenant, named("Acme"))].into_iter().collect(),
            ..NotificationFacts::default()
        }),
    );
    let start = "2026-12-04T05:00:00Z".parse()?;
    let clock = Arc::new(TestClock::new(start));
    seed_schedule(
        db,
        &clock,
        account,
        (8, "Europe/Berlin"),
        DEFAULT_DIGEST_TIMER,
    )
    .await?;
    event.occurred_at = start;
    seed_directory(db, Some(tenant), &directory).await?;
    queue_mail(db, core_types(), &directory, &clock, from_ref(&event)).await?;
    clock.set("2026-12-04T07:00:00Z".parse()?);
    run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (account, 1)).await?;
    Ok((clock, account, directory))
}

async fn apply_link(
    db: &TestDatabase,
    keys: &UnsubscribeKeys,
    token: &str,
) -> Result<(Uuid, Category), UnsubscribeError> {
    unsubscribe(
        &db.database,
        keys,
        token,
        &[Category::Digest],
        async |_, _| Ok(UnsubscribeAccountStatus::Active),
    )
    .await
}
