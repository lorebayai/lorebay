use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::FromRef;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountInbound, AgentsConfig, AuthState, HistoryConfig, Identity, OrgTenant, OutsideAccount,
    ProfileChange, SignUpMode, account_purge_functions, change_profile, default_account_store,
    default_sign_up_policy, delete_account, state as auth_state, token_verifier,
};
use lorebay_config::Checks;
use lorebay_database::{Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_http::default_rate_limit_store;
use lorebay_notifications::{
    Choice, DigestFrequency, DigestSetting, EmailSettings, QuietDays, notification_preferences,
    set_digest_setting,
};
use lorebay_server::{AppState, OssMigrator, Server, ServerListeners};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    Config as StorageConfig, ErasureRegistry, KeyProvider, default_blob_store,
    default_key_provider, purge_functions as storage_purge_functions,
};
use lorebay_types::{Clock, Parts, SystemClock};
use sea_orm::ConnectionTrait;
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::connect;
use crate::STARTUP_TIMEOUT;
use crate::helpers::{Fixture, seed_library};
use crate::listeners::configure;

type Row = (String, i16, Option<DateTimeUtc>, DateTimeUtc);

pub(super) async fn run() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.identity.sign_up = SignUpMode::Open;
    let url = fixture.config.database_url.clone().context("missing url")?;
    let migrator = DatabaseOptions::from_url(url)?
        .connect_for_migrations()
        .await?;
    migrate(&migrator, OssMigrator, HostMigrations::default()).await?;
    migrator.close().await?;

    let db = connect(&fixture).await?;
    let auth = pre_upgrade_auth(&fixture, &db).await?;
    let (berlin, off, erased) = seed_pre_upgrade(&auth, &db).await?;
    let off_before = read_setting(&db, off).await?.context("off")?;
    db.connection().clone().close().await?;

    let berlin_saved = verify_first_restart(&fixture, (berlin, off, erased), &off_before).await?;
    let (send, recv) = oneshot::channel();
    let router = Server::builder(fixture.config.clone())
        .initialize(move |state: &AppState| {
            let _ = send.send(AuthState::from_ref(state));
            Ok(())
        })
        .build()
        .await?;
    let second_auth = recv.await?;
    drop(router);
    let b2 = read_setting(&second_auth.database, berlin).await?;
    assert_eq!(b2.as_ref(), Some(&berlin_saved));
    let o2 = read_setting(&second_auth.database, off).await?;
    assert_eq!(o2.as_ref(), Some(&off_before));
    assert!(read_setting(&second_auth.database, erased).await?.is_none());
    second_auth.database.connection().clone().close().await?;
    fixture.close().await;
    Ok(())
}

async fn pre_upgrade_auth(fixture: &Fixture, database: &Database) -> Result<AuthState> {
    let (c, dir) = (&fixture.config, fixture.directory.path());
    let s = StorageConfig {
        key_file: Some(dir.join("keys")),
        path: Some(dir.join("blobs")),
        ..StorageConfig::default()
    };
    let (bases, org, mut p) = (c.bases.resolve()?, OrgTenant::default(), Parts::default());
    let mut checks = Checks::new(Vec::new());
    let mut settings = c.identity.check(&mut checks.root().group("identity"));
    let mut root = checks.root();
    let [ended, _] = HistoryConfig::default().check(&mut root.group("history"), &mut settings);
    let (timers, _) =
        AgentsConfig::default().check(&mut root.group("agents"), &ended, &mut settings);
    checks.finish()?;
    p.insert(c.identity.clone());
    p.insert(settings);
    p.insert(timers);
    p.insert(org.clone());
    p.insert(database.clone());
    p.insert(database.connection().clone());
    let library = seed_library(fixture, database).await?;
    let e = ErasureRegistry::new(
        [
            storage_purge_functions(),
            account_purge_functions(library.events().clone()),
        ]
        .concat(),
        Vec::new(),
    )?;
    p.insert(library.settings().released.clone());
    p.insert(library);
    p.insert(e);
    p.insert(default_blob_store(&s, &StorageSettings::default()).await?);
    p.insert(Arc::new(SystemClock) as Arc<dyn Clock>);
    p.insert(
        default_key_provider(&s, StorageSettings::default().key_file_limit) as Arc<dyn KeyProvider>,
    );
    p.insert(bases.clone());
    p.insert(default_account_store());
    p.insert(default_rate_limit_store());
    p.insert(default_sign_up_policy(&c.identity));
    let id = Identity::new(&c.identity, bases.api.as_str(), &p, org).await?;
    p.insert(Arc::new(id));
    p.insert(token_verifier(&p)?);
    auth_state(&p)
}

async fn seed_pre_upgrade(auth: &AuthState, db: &Database) -> Result<(Uuid, Uuid, Uuid)> {
    let inbound = AccountInbound::new(auth.clone());
    let (berlin, off, erased) = (
        inbound.ensure_account(outside("pre-berlin")).await?,
        inbound.ensure_account(outside("pre-off")).await?,
        inbound.ensure_account(outside("pre-erased")).await?,
    );
    let tz = ProfileChange::builder()
        .time_zone("Europe/Berlin".to_owned())
        .build();
    change_profile(auth, berlin, tz).await?;
    let pref = DigestSetting::builder()
        .account_id(off)
        .frequency(DigestFrequency::Off)
        .hour(8_u8)
        .quiet_days(QuietDays::Skip)
        .zone(TimeZone::UTC)
        .build();
    set_digest_setting(db, &pref, &SystemClock, &EmailSettings::default()).await?;
    assert!(read_setting(db, berlin).await?.is_none() && read_setting(db, erased).await?.is_none());
    Ok((berlin, off, erased))
}

async fn verify_first_restart(
    fixture: &Fixture,
    (berlin, off, erased): (Uuid, Uuid, Uuid),
    off_before: &Row,
) -> Result<Row> {
    let listeners = ServerListeners::builder()
        .public(TcpListener::bind("127.0.0.1:0").await?)
        .internal(TcpListener::bind("127.0.0.1:0").await?)
        .render(TcpListener::bind("127.0.0.1:0").await?)
        .build();
    let (send, recv) = oneshot::channel();
    let (shutdown, stopping) = oneshot::channel();
    let builder = Server::builder(fixture.config.clone()).initialize(move |state: &AppState| {
        let _ = send.send(AuthState::from_ref(state));
        Ok(())
    });
    let mut serving = tokio::spawn(builder.serve(listeners, async {
        let _ = stopping.await;
    }));
    let running_auth = tokio::select! {
        received = recv => received?,
        result = &mut serving => {
            result??;
            anyhow::bail!("server exited before initialization");
        }
    };
    let db = &running_auth.database;

    let berlin_saved = read_setting(db, berlin).await?.context("berlin")?;
    assert_zone_default(&berlin_saved, TimeZone::get("Europe/Berlin")?)?;
    assert_eq!(read_setting(db, off).await?.as_ref(), Some(off_before));
    assert_eq!(
        notification_preferences(db.connection(), off).await?.digest,
        Choice::Off
    );
    assert!(read_setting(db, erased).await?.is_some());

    let fresh = AccountInbound::new(running_auth.clone())
        .ensure_account(outside("fresh-account"))
        .await?;
    assert_zone_default(
        &read_setting(db, fresh).await?.context("fresh")?,
        TimeZone::UTC,
    )?;

    delete_account(&running_auth, erased).await?;
    timeout(Duration::from_secs(20), async {
        while !is_account_fully_purged(db, erased).await? {
            sleep(Duration::from_millis(50)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("timed out waiting for account erasure and digest purge")??;
    drop(running_auth);
    let _ = shutdown.send(());
    timeout(STARTUP_TIMEOUT, serving)
        .await
        .context("timed out waiting for first restart shutdown")???;
    Ok(berlin_saved)
}

async fn is_account_fully_purged(database: &Database, account_id: Uuid) -> Result<bool> {
    let c = database.connection();
    let scope_row = |table: &str| {
        Query::select()
            .column(Alias::new("id"))
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new("scope_kind")).eq("account"))
            .and_where(Expr::col(Alias::new("scope_id")).eq(account_id))
            .to_owned()
    };
    let acct = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("account"))
        .and_where(Expr::col(Alias::new("id")).eq(account_id))
        .to_owned();
    let done = scope_row("purge_rows")
        .and_where(Expr::col(Alias::new("done_at")).is_not_null())
        .to_owned();
    Ok(c.query_one(&acct).await?.is_none()
        && c.query_one(&scope_row("erasure_tombstones"))
            .await?
            .is_some()
        && c.query_one(&done).await?.is_some()
        && read_setting(database, account_id).await?.is_none())
}

fn outside(subject: &str) -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://issuer.example")
        .subject(subject)
        .email(Some(format!("{subject}@example.com")))
        .email_verified(true)
        .build()
}

async fn read_setting(database: &Database, account_id: Uuid) -> Result<Option<Row>> {
    let q = Query::select()
        .columns(["frequency", "hour", "next_slot_at", "updated_at"].map(Alias::new))
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account_id))
        .to_owned();
    let Some(r) = database.connection().query_one(&q).await? else {
        return Ok(None);
    };
    Ok(Some((
        r.try_get_by_index(0)?,
        r.try_get_by_index(1)?,
        r.try_get_by_index(2)?,
        r.try_get_by_index(3)?,
    )))
}

fn assert_zone_default(row: &Row, zone: TimeZone) -> Result<()> {
    assert_eq!((row.0.as_str(), row.1), ("daily", 8));
    let slot = row.2.context("missing next_slot_at")?;
    let zoned = Timestamp::from_microsecond(slot.timestamp_micros())?.to_zoned_datetime(zone);
    assert_eq!((zoned.hour(), zoned.minute(), zoned.second()), (8, 0, 0));
    Ok(())
}
