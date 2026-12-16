use std::future::ready;
use std::path::Path;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use axum::http::{Extensions, HeaderMap};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountInbound, AccountStore, AuthState, Config as AuthConfig, Identity, NewOrg, OrgTenant,
    OutsideAccount, ProfileChange, account_purge_functions, change_profile, create_org,
    default_account_store, default_sign_up_policy, delete_account,
};
use lorebay_core::{
    CREATOR_ACCOUNT_ID, Caller, CallerResolver, ChangeConsumer, DatabaseTransactions, Event,
    EventLog, EventWake, LibraryInterfaces, LibrarySettings, LibraryState, TENANT_CREATED,
    TENANT_KIND, TenantDetails, WriteRecord,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::default_rate_limit_store;
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Choice, DEFAULT_DIGEST_TIMER, DigestFrequency, DigestSetting, QuietDays,
    backfill_digest_settings, digest_defaults_consumer, ensure_digest_settings_in,
    notification_preferences, purge_functions as notification_purge_functions, set_digest_setting,
};
use lorebay_storage::{
    Config as StorageConfig, Erasure, ErasureCause, ErasureParts, ErasureRegistry, KeyProvider,
    LocalKeyFile, PurgeClass, Scope, ScopeKind, default_blob_store, erase,
    purge_functions as storage_purge_functions,
};
use lorebay_types::{Bases, Clock, Parts, Secret};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, FromQueryResult};
use serde_json::{Value, json};
use tempfile::TempDir;
use url::Url;
use uuid::Uuid;

use crate::helpers::{TestClock, TestDatabase};

const BASE_TIME: &str = "2026-12-04T05:00:00Z";

#[derive(Clone, Debug, FromQueryResult, PartialEq)]
struct StoredDigestSetting {
    account_id: Uuid,
    frequency: String,
    hour: i16,
    skip_quiet: bool,
    next_slot_at: Option<DateTimeUtc>,
    fanout: Option<Value>,
    progress: Option<Value>,
    updated_at: DateTimeUtc,
}

#[derive(Default)]
struct TestConsumerControl {
    override_zone: Mutex<Option<String>>,
    fail_after_defaults: AtomicBool,
    saw_in_tx: AtomicBool,
}

struct PreZoneConsumer(Arc<TestConsumerControl>);
struct PostFailConsumer(Arc<TestConsumerControl>);

struct HostTransactions(Database);

pub(super) async fn verify_digest_defaults_and_backfill(db: &TestDatabase) -> Result<()> {
    let clock = Arc::new(TestClock::new(BASE_TIME.parse()?));
    let control = Arc::new(TestConsumerControl::default());
    let (_dir, with_consumer, without_consumer) = build_auth_states(db, &clock, &control).await?;

    verify_in_write_personal_defaults(db, &with_consumer, &control).await?;
    verify_org_creator_never_defaulted(db, &with_consumer, &without_consumer).await?;
    verify_backfill_and_preservation(db, &clock, &without_consumer).await
}

async fn verify_in_write_personal_defaults(
    db: &TestDatabase,
    auth: &AuthState,
    control: &TestConsumerControl,
) -> Result<()> {
    let inbound = AccountInbound::new(auth.clone());
    let utc_account = inbound.ensure_account(outside("utc-inwrite")).await?;
    assert!(control.saw_in_tx.swap(false, Ordering::SeqCst));
    let row = read_setting(&db.database, utc_account)
        .await?
        .context("missing utc default")?;
    assert_default_row(&row, "2026-12-04T08:00:00Z", "2026-12-04")?;

    *control
        .override_zone
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some("Europe/Berlin".into());
    let berlin_account = inbound.ensure_account(outside("berlin-inwrite")).await?;
    *control
        .override_zone
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    let berlin_row = read_setting(&db.database, berlin_account)
        .await?
        .context("missing berlin default")?;
    assert_default_row(&berlin_row, "2026-12-04T07:00:00Z", "2026-12-04")?;

    let before_accounts = count_accounts(&db.database).await?;
    let before_settings = count_settings(&db.database).await?;
    control.fail_after_defaults.store(true, Ordering::SeqCst);
    let err = inbound.ensure_account(outside("rolled-back")).await;
    control.fail_after_defaults.store(false, Ordering::SeqCst);
    assert!(err.is_err());
    assert!(control.saw_in_tx.swap(false, Ordering::SeqCst));
    assert_eq!(count_accounts(&db.database).await?, before_accounts);
    assert_eq!(count_settings(&db.database).await?, before_settings);
    Ok(())
}

async fn verify_org_creator_never_defaulted(
    db: &TestDatabase,
    with_consumer: &AuthState,
    without_consumer: &AuthState,
) -> Result<()> {
    let creator = AccountInbound::new(without_consumer.clone())
        .ensure_account(outside("org-creator"))
        .await?;
    assert!(read_setting(&db.database, creator).await?.is_none());
    create_org(
        with_consumer,
        NewOrg::builder()
            .creator(creator)
            .details(TenantDetails::new(
                "Org".into(),
                "org-only".to_owned().try_into()?,
            )?)
            .build(),
    )
    .await?;
    assert!(read_setting(&db.database, creator).await?.is_none());
    Ok(())
}

async fn verify_backfill_and_preservation(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    without_consumer: &AuthState,
) -> Result<()> {
    let inbound = AccountInbound::new(without_consumer.clone());
    let berlin = inbound.ensure_account(outside("pre-berlin")).await?;
    let new_york = inbound.ensure_account(outside("pre-ny")).await?;
    let opt_out = inbound.ensure_account(outside("pre-off")).await?;
    let custom = inbound.ensure_account(outside("pre-custom")).await?;
    let deleting = inbound.ensure_account(outside("pre-deleting")).await?;
    let erased = inbound.ensure_account(outside("pre-erased")).await?;

    change_zone(without_consumer, berlin, "Europe/Berlin").await?;
    change_zone(without_consumer, new_york, "America/New_York").await?;
    seed_existing_and_erased(
        db,
        clock,
        without_consumer,
        (opt_out, custom, deleting, erased),
    )
    .await?;
    let custom_before = read_setting(&db.database, custom)
        .await?
        .context("missing custom")?;
    let off_before = read_setting(&db.database, opt_out)
        .await?
        .context("missing opt-out")?;

    clock.set("2026-12-04T05:10:00Z".parse()?);
    let inserted = backfill_digest_settings(&db.database, &**clock, DEFAULT_DIGEST_TIMER).await?;
    assert_eq!(inserted, 3);
    assert_default_row(
        &read_setting(&db.database, berlin)
            .await?
            .context("berlin")?,
        "2026-12-04T07:00:00Z",
        "2026-12-04",
    )?;
    assert_default_row(
        &read_setting(&db.database, new_york).await?.context("ny")?,
        "2026-12-04T13:00:00Z",
        "2026-12-04",
    )?;
    assert_preserved_and_backfill_idempotent(
        db,
        clock,
        (
            berlin,
            opt_out,
            custom,
            deleting,
            erased,
            off_before,
            custom_before,
        ),
    )
    .await
}

async fn assert_preserved_and_backfill_idempotent(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    (berlin, opt_out, custom, deleting, erased, off_before, custom_before): (
        Uuid,
        Uuid,
        Uuid,
        Uuid,
        Uuid,
        StoredDigestSetting,
        StoredDigestSetting,
    ),
) -> Result<()> {
    assert_eq!(read_setting(&db.database, opt_out).await?, Some(off_before));
    assert_eq!(
        notification_preferences(db.database.connection(), opt_out)
            .await?
            .digest,
        Choice::Off
    );
    assert_eq!(
        read_setting(&db.database, custom).await?,
        Some(custom_before)
    );
    assert!(read_setting(&db.database, deleting).await?.is_none());
    assert!(read_setting(&db.database, erased).await?.is_none());
    assert_eq!(
        backfill_digest_settings(&db.database, &**clock, DEFAULT_DIGEST_TIMER).await?,
        0
    );
    let recheck = db
        .database
        .write(async |tx| {
            ensure_digest_settings_in(
                tx,
                &[berlin, custom, opt_out, deleting, erased],
                &**clock,
                DEFAULT_DIGEST_TIMER,
            )
            .await
        })
        .await?;
    assert_eq!(recheck, 0);
    Ok(())
}

async fn seed_existing_and_erased(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    auth: &AuthState,
    (opt_out, custom, deleting, erased): (Uuid, Uuid, Uuid, Uuid),
) -> Result<()> {
    set_digest_setting(
        &db.database,
        &DigestSetting::builder()
            .account_id(opt_out)
            .frequency(DigestFrequency::Off)
            .hour(8_u8)
            .quiet_days(QuietDays::Skip)
            .zone(TimeZone::UTC)
            .build(),
        &**clock,
        DEFAULT_DIGEST_TIMER,
    )
    .await?;
    set_digest_setting(
        &db.database,
        &DigestSetting::builder()
            .account_id(custom)
            .frequency(DigestFrequency::Weekly)
            .hour(15_u8)
            .quiet_days(QuietDays::Send)
            .zone(TimeZone::get("America/New_York")?)
            .build(),
        &**clock,
        DEFAULT_DIGEST_TIMER,
    )
    .await?;
    let bookmark = json!({"at":"2026-12-07T20:00:00Z","period_key":":weekly:calendar:2026-12-07","cap_floor":"2026-11-30T20:00:00Z"});
    db.database
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(Alias::new("digest_setting"))
                    .value(Alias::new("fanout"), bookmark)
                    .and_where(Expr::col(Alias::new("account_id")).eq(custom)),
            )
            .await
        })
        .await?;
    delete_account(auth, deleting).await?;
    let erasure = Erasure::builder()
        .scope(Scope::builder().kind(ScopeKind::Account).id(erased).build())
        .tenant_id(None)
        .space_id(None)
        .cause(ErasureCause::Deletion)
        .class(PurgeClass::Hour)
        .build();
    db.database
        .write(async |tx| erase(tx, &auth.erasure, from_ref(&erasure), &ErasureParts::new()).await)
        .await?;
    Ok(())
}

async fn build_auth_states(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    control: &Arc<TestConsumerControl>,
) -> Result<(TempDir, AuthState, AuthState)> {
    let dir = tempfile::tempdir()?;
    let consumers: Vec<Arc<dyn ChangeConsumer>> = vec![
        Arc::new(PreZoneConsumer(control.clone())),
        digest_defaults_consumer(clock.clone(), DEFAULT_DIGEST_TIMER),
        Arc::new(PostFailConsumer(control.clone())),
    ];
    let with_consumers = build_auth_state(db, clock, dir.path(), consumers).await?;
    let without_consumers = build_auth_state(db, clock, dir.path(), Vec::new()).await?;
    Ok((dir, with_consumers, without_consumers))
}

async fn build_auth_state(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    path: &Path,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> Result<AuthState> {
    let mut parts = Parts::default();
    let config = AuthConfig::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .sign_up(lorebay_auth::SignUpMode::Open)
        .build();
    let bases = Bases::builder()
        .web("http://localhost:8080".parse::<Url>()?)
        .api("http://localhost:8080/api".parse::<Url>()?)
        .mcp("http://localhost:8080/mcp".parse::<Url>()?)
        .previews(None)
        .build();
    let erasure = ErasureRegistry::new(
        [
            storage_purge_functions(),
            account_purge_functions(),
            notification_purge_functions(Arc::new(InProcessLiveBus::default())),
        ]
        .concat(),
        Vec::new(),
    )?;
    let blobs =
        default_blob_store(&StorageConfig::builder().path(path.join("blobs")).build()).await?;
    let keys: Arc<dyn KeyProvider> = Arc::new(LocalKeyFile::new(Some(path.join("keys"))));
    let store: Arc<dyn AccountStore> = default_account_store(&config);
    let org = OrgTenant::default();
    parts.insert(config.clone());
    parts.insert(
        lorebay_auth::AgentSignInTimers::builder()
            .unused(Duration::from_secs(3600))
            .disconnect(Duration::from_secs(3600))
            .build(),
    );
    parts.insert(org.clone());
    parts.insert(db.database.clone());
    parts.insert(db.database.connection().clone());
    parts.insert(erasure);
    parts.insert(blobs);
    parts.insert(clock.clone() as Arc<dyn Clock>);
    parts.insert(keys);
    parts.insert(bases.clone());
    parts.insert(store);
    parts.insert(default_rate_limit_store(&lorebay_http::Config::default()));
    parts.insert(default_sign_up_policy(&config));
    parts.insert(test_library(&db.database, consumers)?);
    parts.insert(Arc::new(
        Identity::new(&config, bases.api.as_str(), &parts, org).await?,
    ));
    let verifier = lorebay_auth::token_verifier(&parts)?;
    parts.insert(verifier);
    lorebay_auth::state(&parts)
}

fn test_library(
    database: &Database,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> Result<LibraryState> {
    LibraryState::new(
        LibrarySettings::builder()
            .web_base("http://localhost:8080")
            .public_url("http://localhost:8080")
            .mcp_path("/mcp")
            .server_name("test")
            .server_version("0")
            .authorization_server("http://localhost:8080/api")
            .build(),
        LibraryInterfaces::builder()
            .caller(Arc::new(UnusedCaller))
            .database(Arc::new(HostTransactions(database.clone())))
            .events(EventLog::new(consumers, EventWake::default()))
            .build(),
    )
}

struct UnusedCaller;

impl CallerResolver for UnusedCaller {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(ready(Ok(None)))
    }
}

impl DatabaseTransactions for HostTransactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(begin_read(self.0.connection()).await?) })
    }
    fn end_read(&self, tx: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(tx.commit().await?) })
    }
    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(self.0.begin_write().await?) })
    }
    fn commit_write<'a>(
        &'a self,
        tx: DatabaseTransaction,
        _: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { Ok(self.0.commit_write(tx).await?) })
    }
    fn abandon_write(&self, tx: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(tx.rollback().await?) })
    }
}

impl ChangeConsumer for PreZoneConsumer {
    fn name(&self) -> &str {
        "test.pre_zone"
    }
    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        override_zone_in_write(&self.0, tx, events).boxed()
    }
}

impl ChangeConsumer for PostFailConsumer {
    fn name(&self) -> &str {
        "test.post_fail"
    }
    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        check_and_fail_in_write(&self.0, tx, events).boxed()
    }
}

async fn override_zone_in_write(
    control: &TestConsumerControl,
    tx: &DatabaseTransaction,
    events: &[Event],
) -> Result<()> {
    let zone = control
        .override_zone
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let Some(zone) = zone else {
        return Ok(());
    };
    for event in events {
        if let Some(account) = personal_creator_id(event)? {
            tx.execute(
                Query::update()
                    .table(Alias::new("account"))
                    .value(Alias::new("time_zone"), zone.clone())
                    .and_where(Expr::col(Alias::new("id")).eq(account)),
            )
            .await?;
        }
    }
    Ok(())
}

async fn check_and_fail_in_write(
    control: &TestConsumerControl,
    tx: &DatabaseTransaction,
    events: &[Event],
) -> Result<()> {
    for event in events {
        if let Some(account) = personal_creator_id(event)? {
            if read_setting_in(tx, account).await?.is_none() {
                bail!("digest_setting was not written in the same transaction");
            }
            control.saw_in_tx.store(true, Ordering::SeqCst);
        }
    }
    if control.fail_after_defaults.load(Ordering::SeqCst) {
        bail!("simulated write failure");
    }
    Ok(())
}

fn personal_creator_id(event: &Event) -> Result<Option<Uuid>> {
    if event.kind != TENANT_CREATED.name
        || event.metadata.get(TENANT_KIND).and_then(Value::as_str) != Some("personal")
    {
        return Ok(None);
    }
    event
        .metadata
        .get(CREATOR_ACCOUNT_ID)
        .and_then(Value::as_str)
        .map(Uuid::parse_str)
        .transpose()
        .map_err(Into::into)
}

fn outside(subject: &str) -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://issuer.example")
        .subject(subject)
        .email(Some(format!("{subject}@example.com")))
        .email_verified(true)
        .build()
}

async fn change_zone(auth: &AuthState, account: Uuid, zone: &str) -> Result<()> {
    change_profile(
        auth,
        account,
        ProfileChange::builder().time_zone(zone.to_owned()).build(),
    )
    .await?;
    Ok(())
}

async fn read_setting(database: &Database, account: Uuid) -> Result<Option<StoredDigestSetting>> {
    read_setting_in(database.connection(), account).await
}

async fn read_setting_in(
    conn: &impl ConnectionTrait,
    account: Uuid,
) -> Result<Option<StoredDigestSetting>> {
    let query = Query::select()
        .columns(
            [
                "account_id",
                "frequency",
                "hour",
                "skip_quiet",
                "next_slot_at",
                "fanout",
                "progress",
                "updated_at",
            ]
            .map(Alias::new),
        )
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    conn.query_one(&query)
        .await?
        .map(|row| StoredDigestSetting::from_query_result(&row, "").map_err(Into::into))
        .transpose()
}

async fn count_accounts(database: &Database) -> Result<usize> {
    Ok(database
        .connection()
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("account")),
        )
        .await?
        .len())
}

async fn count_settings(database: &Database) -> Result<usize> {
    Ok(database
        .connection()
        .query_all(
            Query::select()
                .column(Alias::new("account_id"))
                .from(Alias::new("digest_setting")),
        )
        .await?
        .len())
}

fn assert_default_row(
    row: &StoredDigestSetting,
    expected_slot: &str,
    expected_date: &str,
) -> Result<()> {
    assert_eq!(row.frequency, "daily");
    assert_eq!(row.hour, 8);
    assert!(row.skip_quiet);
    assert!(row.fanout.is_none());
    assert_eq!(
        row.next_slot_at,
        Some(expected_slot.parse::<DateTime<Utc>>()?)
    );
    assert_eq!(
        row.progress,
        Some(json!({"next_period_key": format!(":daily:calendar:{expected_date}")}))
    );
    Ok(())
}
