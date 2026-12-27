use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::account_language_in;
use lorebay_core::{
    Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject, Preview,
    Refusal, RefusalKind, StorageOrigin, StoreAsk, WriteAsk, WriteOperation, WriteSubject,
};
use lorebay_messages::Locale;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{auth_json, auth_request_with_headers, response_json, token, with_database};
use super::profile_sessions::{hosted_token, org_free_account, profile_account, register_browser};

type RecordedAsk = (WriteOperation, Option<Uuid>, Option<String>);

#[derive(Default)]
struct RecordingEntitlements {
    refuse: AtomicBool,
    seen: Mutex<Vec<RecordedAsk>>,
}

impl Entitlements for RecordingEntitlements {
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let account = match ask.subject {
            Some(WriteSubject::Account(id)) => Some(id),
            _ => None,
        };
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((ask.operation, account, ask.space_id.map(str::to_owned)));
        let answer = if self.refuse.load(Ordering::SeqCst) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Limit)
                    .code("appearance.refused")
                    .sentence("Appearance change refused by entitlements.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        Box::pin(async move { Ok(answer) })
    }

    fn audit_enabled<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async { Ok(false) })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(&[WriteOperation::ChangeAppearance][..])
            .build()
    }

    fn limits<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn preview<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        Box::pin(async {
            Ok(Preview {
                lines: Vec::new(),
                refusal: None,
            })
        })
    }

    fn check_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async { Ok(Allowance::Allowed) })
    }

    fn settle_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store_id: Uuid,
        _size: Option<u64>,
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _freed: &'a [FreedBytes],
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn change_appearance_reads_back_without_org() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let browser = hosted_token(&account, 0).await?;
        register_browser(auth, browser.expose()).await?;
        let initial = auth_json(
            auth,
            (Method::GET, "/me/appearance"),
            Value::Null,
            Some(browser.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(initial["theme"], "device");
        assert_eq!(initial["single_key_shortcuts"], true);
        let updated = auth_json(
            auth,
            (Method::PATCH, "/me/appearance"),
            json!({"theme": "dark", "time_zone_offered": "etc/utc"}),
            Some(browser.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(updated["outcome"], "done");
        assert_eq!(updated["theme"], "dark");
        assert_eq!(updated["time_zone_offered"], "Etc/UTC");
        assert_eq!(updated["revision"], 1);
        let read_back = auth_json(
            auth,
            (Method::GET, "/me/appearance"),
            Value::Null,
            Some(browser.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(read_back["theme"], "dark");
        assert_eq!(read_back["time_zone_offered"], "Etc/UTC");
        assert_eq!(read_back["revision"], 1);
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn change_appearance_writes_nothing_when_entitlements_refuse() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let browser = hosted_token(&account, 0).await?;
        let _ = register_browser(&account.harness.state, browser.expose()).await?;
        let entitlements = Arc::new(RecordingEntitlements::default());
        entitlements.refuse.store(true, Ordering::SeqCst);
        let state = account
            .harness
            .with_entitlements(&account.harness.state, entitlements.clone())?;
        let key = Uuid::now_v7().to_string();
        let headers = [("idempotency-key", key.as_str())];
        let refused = auth_request_with_headers(
            &state,
            (Method::PATCH, "/me/appearance"),
            json!({"theme": "dark"}),
            Some(browser.expose()),
            &headers,
        )
        .await?;
        let problem = response_json(refused, StatusCode::PAYMENT_REQUIRED).await?;
        assert_eq!(problem["code"], "appearance.refused");
        let after_refusal = auth_json(
            &state,
            (Method::GET, "/me/appearance"),
            Value::Null,
            Some(browser.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(after_refusal["theme"], "device");
        assert_eq!(after_refusal["revision"], 0);
        let seen = entitlements
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, WriteOperation::ChangeAppearance);
        assert!(seen[0].1.is_some());
        assert!(seen[0].2.is_none());

        entitlements.refuse.store(false, Ordering::SeqCst);
        let allowed = auth_request_with_headers(
            &state,
            (Method::PATCH, "/me/appearance"),
            json!({"theme": "dark"}),
            Some(browser.expose()),
            &headers,
        )
        .await?;
        let body = response_json(allowed, StatusCode::OK).await?;
        assert_eq!(body["outcome"], "done");
        assert_eq!(body["theme"], "dark");
        assert_eq!(body["revision"], 1);
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn automatic_language_clears_the_choice_and_records_browser_language() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let browser = hosted_token(&account, 0).await?;
        let token = browser.expose();
        register_browser(auth, token).await?;
        let profile = auth_json(
            auth,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(token),
            StatusCode::OK,
        )
        .await?;
        let alice = Uuid::parse_str(profile["id"].as_str().unwrap())?;
        let patch = (Method::PATCH, "/me/appearance");
        auth_json(
            auth,
            patch.clone(),
            json!({"language": "en"}),
            Some(token),
            StatusCode::OK,
        )
        .await?;

        let result = auth_json(
            auth,
            patch,
            json!({"language": null, "language_detected": "en"}),
            Some(token),
            StatusCode::OK,
        )
        .await?;

        assert_eq!(result["language"], Value::Null);
        assert_eq!(result["revision"], 2);
        let stored = account_language_in(auth.database.connection(), alice).await?;
        assert_eq!(
            (stored.language, stored.language_detected),
            (None, Some(Locale::ENGLISH))
        );
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_stores_language_when_account_has_none() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let alice = harness.account_id_from_records(&harness.personal_tenant("alice").await?.id)?;
        let created = auth_json(
            &auth,
            (Method::POST, "/me/sessions"),
            json!({
                "method": "password",
                "login": "alice",
                "password": "test-password",
                "language": "en",
                "language_detected": "en"
            }),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let appearance = auth_json(
            &auth,
            (Method::GET, "/me/appearance"),
            Value::Null,
            Some(token(&created)?),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(appearance["language"], "en");
        assert_eq!(appearance["revision"], 1);
        let stored = account_language_in(auth.database.connection(), alice).await?;
        assert_eq!(
            (stored.language, stored.language_detected),
            (Some(Locale::ENGLISH), Some(Locale::ENGLISH))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_session_keeps_language_when_account_has_choice() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let alice = harness.account_id_from_records(&harness.personal_tenant("alice").await?.id)?;
        let tx = auth.database.begin_write().await?;
        let seed = Query::update()
            .table(Alias::new("account"))
            .value(Alias::new("language"), "zz")
            .and_where(Expr::col(Alias::new("id")).eq(alice))
            .to_owned();
        tx.execute(&seed).await?;
        auth.database.commit_write(tx).await?;

        let created = auth_json(
            &auth,
            (Method::POST, "/me/sessions"),
            json!({
                "method": "password",
                "login": "alice",
                "password": "test-password",
                "language": "en"
            }),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let appearance = auth_json(
            &auth,
            (Method::GET, "/me/appearance"),
            Value::Null,
            Some(token(&created)?),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(appearance["language"], Value::Null);
        assert_eq!(appearance["revision"], 0);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_session_signs_nobody_in_when_language_is_not_offered() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let alice = harness.account_id_from_records(&harness.personal_tenant("alice").await?.id)?;
        for bad in [json!("zz"), json!(""), Value::Null, json!(42)] {
            let problem = auth_json(
                &auth,
                (Method::POST, "/me/sessions"),
                json!({
                    "method": "password",
                    "login": "alice",
                    "password": "test-password",
                    "language": bad
                }),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(problem["code"], "validation.failed");
        }
        let stored = account_language_in(auth.database.connection(), alice).await?;
        assert_eq!((stored.language, stored.language_detected), (None, None));
        Ok(())
    })
    .await
}
