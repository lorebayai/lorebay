use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountInbound, AuthState, NewOrg, OutsideAccount, ProfileChange, change_profile, create_org,
    delete_account,
};
use lorebay_core::{ActorChannel, ChangeConsumer, Event, TenantDetails};
use lorebay_database::Database;
use lorebay_notifications::{
    DigestFrequency, DigestSetting, EmailSettings, QuietDays, backfill_digest_settings,
    digest_defaults_consumer, set_digest_setting,
};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{interrupted_intents, member_person};
use crate::helpers::{TestClock, TestDatabase, open_auth_state, seed_tenant_people, with_database};

const MULTI_PAGE_FILLER: usize = 98;

type Row = (String, i16, bool, Option<DateTimeUtc>, Option<Value>);

#[derive(Default)]
struct FailControl {
    fail_after_defaults: AtomicBool,
    saw_in_tx: AtomicBool,
}

struct PostFailConsumer(Arc<FailControl>);

#[tokio::test]
async fn backfill_digest_settings_fills_pages_and_respects_live_writes() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(
            "2026-12-04T05:00:00Z".parse::<DateTime<Utc>>()?,
        ));
        let ctl = Arc::new(FailControl::default());
        let consumers: Vec<Arc<dyn ChangeConsumer>> = vec![
            digest_defaults_consumer(clock.clone(), EmailSettings::default()),
            Arc::new(PostFailConsumer(ctl.clone())),
        ];
        let dir = tempfile::tempdir()?;
        let with_c = open_auth_state(db, dir.path(), clock.clone(), consumers).await?;
        let no_c = open_auth_state(db, dir.path(), clock.clone(), Vec::new()).await?;

        verify_live_and_rollback(db, &with_c, &no_c, &ctl).await?;
        let (accts, custom_before) = seed_multipage(db, &clock, &no_c).await?;
        clock.set("2026-12-04T05:10:00Z".parse::<DateTime<Utc>>()?);
        let added =
            backfill_digest_settings(&db.database, clock.as_ref(), &EmailSettings::default())
                .await?;
        assert_eq!(added, (MULTI_PAGE_FILLER + 3) as u64);
        assert_backfill_results(&db.database, &clock, accts, &custom_before).await
    })
    .await
}

async fn verify_live_and_rollback(
    db: &TestDatabase,
    with_c: &AuthState,
    no_c: &AuthState,
    ctl: &FailControl,
) -> Result<()> {
    let inbound = AccountInbound::new(with_c.clone());
    let live = inbound.ensure_account(outside("live-personal")).await?;
    assert!(ctl.saw_in_tx.swap(false, Ordering::SeqCst));
    assert_default_row(
        &read_setting(&db.database, live).await?.context("live")?,
        "2026-12-04T08:00:00Z",
        "2026-12-04",
    )?;

    let c = db.database.connection();
    let (a0, s0) = (
        count_rows(c, "account").await?,
        count_rows(c, "digest_setting").await?,
    );
    ctl.fail_after_defaults.store(true, Ordering::SeqCst);
    let err = inbound.ensure_account(outside("rolled-back")).await;
    ctl.fail_after_defaults.store(false, Ordering::SeqCst);
    assert!(
        err.is_err()
            && count_rows(c, "account").await? == a0
            && count_rows(c, "digest_setting").await? == s0
    );

    let org_creator = AccountInbound::new(no_c.clone())
        .ensure_account(outside("org-creator"))
        .await?;
    let details = TenantDetails::new("Team".into(), "team".to_owned().try_into()?)?;
    create_org(
        with_c,
        NewOrg::builder()
            .creator(org_creator)
            .channel(ActorChannel::WebApi)
            .details(details)
            .build(),
    )
    .await?;
    assert!(read_setting(&db.database, org_creator).await?.is_none());
    Ok(())
}

async fn seed_multipage(
    db: &TestDatabase,
    clock: &TestClock,
    auth: &AuthState,
) -> Result<([Uuid; 4], Row)> {
    let inbound = AccountInbound::new(auth.clone());
    let (berlin, custom, issued, deleting) = (
        inbound.ensure_account(outside("pre-berlin")).await?,
        inbound.ensure_account(outside("pre-custom")).await?,
        inbound.ensure_account(outside("pre-issued")).await?,
        inbound.ensure_account(outside("pre-deleting")).await?,
    );
    for i in 0..MULTI_PAGE_FILLER {
        inbound
            .ensure_account(outside(&format!("bulk-{i}")))
            .await?;
    }
    let tz = ProfileChange::builder()
        .time_zone("Europe/Berlin".to_owned())
        .build();
    change_profile(auth, berlin, tz).await?;
    let weekly = DigestSetting::builder()
        .account_id(custom)
        .frequency(DigestFrequency::Weekly)
        .hour(15_u8)
        .quiet_days(QuietDays::Send)
        .zone(TimeZone::get("America/New_York")?)
        .build();
    set_digest_setting(&db.database, &weekly, clock, &EmailSettings::default()).await?;
    let (slot, floor): (DateTime<Utc>, DateTime<Utc>) = (
        "2026-12-04T08:00:00Z".parse()?,
        "2026-12-03T08:00:00Z".parse()?,
    );
    for id in 101..=200 {
        let tenant = Uuid::from_u128(id);
        seed_tenant_people(db, tenant, &[member_person(issued, tenant)]).await?;
    }
    db.database
        .write(async |tx| {
            tx.execute(&interrupted_intents(
                issued,
                slot,
                floor,
                ":daily:calendar:2026-12-04",
            ))
            .await
        })
        .await?;
    delete_account(auth, deleting).await?;
    Ok((
        [berlin, custom, issued, deleting],
        read_setting(&db.database, custom)
            .await?
            .context("custom")?,
    ))
}

async fn assert_backfill_results(
    database: &Database,
    clock: &TestClock,
    [berlin, custom, issued, deleting]: [Uuid; 4],
    custom_before: &Row,
) -> Result<()> {
    assert_default_row(
        &read_setting(database, berlin).await?.context("berlin")?,
        "2026-12-04T07:00:00Z",
        "2026-12-04",
    )?;
    assert_default_row(
        &read_setting(database, issued).await?.context("issued")?,
        "2026-12-05T08:00:00Z",
        "2026-12-05",
    )?;
    assert_eq!(
        read_setting(database, custom).await?.as_ref(),
        Some(custom_before)
    );
    assert!(read_setting(database, deleting).await?.is_none());
    assert_eq!(
        backfill_digest_settings(database, clock, &EmailSettings::default()).await?,
        0
    );
    Ok(())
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
        Box::pin(async move {
            if count_rows(tx, "digest_setting").await? > 0 && !events.is_empty() {
                self.0.saw_in_tx.store(true, Ordering::SeqCst);
            }
            if self.0.fail_after_defaults.load(Ordering::SeqCst) {
                bail!("forced consumer rollback");
            }
            Ok(())
        })
    }
}

fn outside(subject: &str) -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://issuer.example")
        .subject(subject)
        .email(Some(format!("{subject}@example.com")))
        .email_verified(true)
        .build()
}

async fn read_setting(database: &Database, account: Uuid) -> Result<Option<Row>> {
    let q = Query::select()
        .columns(
            [
                "frequency",
                "hour",
                "skip_quiet",
                "next_slot_at",
                "progress",
            ]
            .map(Alias::new),
        )
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    let Some(r) = database.connection().query_one(&q).await? else {
        return Ok(None);
    };
    Ok(Some((
        r.try_get_by_index(0)?,
        r.try_get_by_index(1)?,
        r.try_get_by_index(2)?,
        r.try_get_by_index(3)?,
        r.try_get_by_index(4)?,
    )))
}

async fn count_rows(conn: &impl ConnectionTrait, table: &str) -> Result<usize> {
    Ok(conn
        .query_all(Query::select().column(Asterisk).from(Alias::new(table)))
        .await?
        .len())
}

fn assert_default_row(row: &Row, expected_slot: &str, expected_date: &str) -> Result<()> {
    assert_eq!((row.0.as_str(), row.1, row.2), ("daily", 8, true));
    assert_eq!(row.3, Some(expected_slot.parse::<DateTime<Utc>>()?));
    assert_eq!(
        row.4,
        Some(json!({"next_period_key": format!(":daily:calendar:{expected_date}")}))
    );
    Ok(())
}
