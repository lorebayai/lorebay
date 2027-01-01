use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use jiff::tz::TimeZone;
use lorebay_jobs::{Job, JobRunner, ProcessRole, RunMode};
use lorebay_notifications::{
    Channel, DEFAULT_DIGEST_TIMER, DIGEST_LEASE, DIGEST_TYPE_KEY, DeliveryIntent, DigestFrequency,
    DigestJob, DigestSetting, EmailClass, EmailSettings, NotifierCapabilities, QuietDays,
    list_deliveries, set_digest_setting,
};
use sea_orm::sea_query::{Alias, InsertStatement, Query};
use serde_json::json;
use tokio::task::yield_now;
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    TestClock, TestDatabase, WAIT, seed_directory, seed_tenant_people, with_database,
};
use super::pipeline::Directory;
mod defaults;
mod worker;

#[tokio::test]
async fn digest_deduplicates_scaled_period_after_zone_change() -> Result<()> {
    with_database(async |db| {
        let timer = Duration::from_secs(3_600);
        let clock = Arc::new(TestClock::new(
            "2026-12-04T07:00:00Z".parse::<DateTime<Utc>>()?,
        ));
        let mut directory = Directory::default();
        let account = Uuid::from_u128(1);
        let marker = Uuid::from_u128(2);
        let tenant = Uuid::from_u128(999);
        add_member(&mut directory, account, tenant, account, "Europe/Berlin");
        add_member(&mut directory, marker, tenant, marker, "America/New_York");
        seed_directory(db, None, &directory).await?;
        seed_schedule(db, &clock, account, (8, "Europe/Berlin"), timer).await?;
        seed_schedule(db, &clock, marker, (8, "America/New_York"), timer).await?;

        let berlin = "2026-12-04T07:17:30Z".parse()?;
        clock.set(berlin);
        run_digest(db, &directory, &clock, timer, (account, 1)).await?;
        update_zone(&directory, account, "America/New_York");
        seed_schedule(db, &clock, account, (8, "America/New_York"), timer).await?;

        let new_york = "2026-12-04T07:32:30Z".parse()?;
        clock.set(new_york);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert_due(db, marker, &[new_york]).await?;
        assert_due(db, account, &[berlin]).await?;

        let next = "2026-12-04T08:32:30Z".parse()?;
        clock.set(next);
        run_digest(db, &directory, &clock, timer, (account, 2)).await?;
        assert_due(db, account, &[berlin, next]).await
    })
    .await
}

#[tokio::test]
async fn digest_scans_all_pages_and_advances_empty_and_stale_slots() -> Result<()> {
    with_database(async |db| {
        let timer = DEFAULT_DIGEST_TIMER;
        let clock = Arc::new(TestClock::new(
            "2026-12-03T06:00:00Z".parse::<DateTime<Utc>>()?,
        ));
        let stale = Uuid::from_u128(1);
        let empty = Uuid::from_u128(2);
        let tail = Uuid::from_u128(504);
        let omitted = Uuid::from_u128(505);
        let malformed = Uuid::from_u128(506);
        let tenant = Uuid::from_u128(999);
        let mut directory = Directory::default();
        add_member(&mut directory, stale, tenant, stale, "UTC");
        seed_schedule(db, &clock, stale, (7, "UTC"), timer).await?;
        clock.set("2026-12-04T06:00:00Z".parse::<DateTime<Utc>>()?);
        update_zone(&directory, empty, "UTC");
        seed_schedule(db, &clock, empty, (7, "UTC"), timer).await?;
        for account in [omitted, malformed] {
            directory
                .memberships
                .insert(account, vec![(tenant, account)]);
            seed_schedule(db, &clock, account, (7, "UTC"), timer).await?;
        }
        update_zone(&directory, malformed, "Invalid/Iana");
        for id in 3..=504 {
            let account = Uuid::from_u128(id);
            add_member(&mut directory, account, tenant, account, "UTC");
            seed_schedule(db, &clock, account, (8, "UTC"), timer).await?;
        }
        seed_directory(db, None, &directory).await?;
        let first = "2026-12-04T08:00:00Z".parse()?;
        clock.set(first);
        run_digest(db, &directory, &clock, timer, (tail, 1)).await?;
        assert!(digests(db, stale).await?.is_empty());
        assert!(digests(db, empty).await?.is_empty());
        for account in [omitted, malformed] {
            assert!(
                digests(db, account).await?.is_empty(),
                "An unavailable zone preserves the original due slot"
            );
            update_zone(&directory, account, "UTC");
        }
        run_digest(db, &directory, &clock, timer, (malformed, 1)).await?;
        let original = "2026-12-04T07:00:00Z".parse()?;
        for account in [omitted, malformed] {
            assert_due(db, account, &[original]).await?;
        }
        for id in 3..=504 {
            assert_due(db, Uuid::from_u128(id), &[first]).await?;
        }

        add_member(&mut directory, empty, tenant, empty, "UTC");
        seed_tenant_people(db, tenant, &[empty]).await?;
        let next = "2026-12-05T07:00:00Z".parse()?;
        clock.set(next);
        run_digest(db, &directory, &clock, timer, (empty, 1)).await?;
        assert_due(db, stale, &[next]).await?;
        assert_due(db, empty, &[next]).await
    })
    .await
}

fn update_zone(directory: &Directory, account: Uuid, zone: &str) {
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, zone.into());
}

pub(super) fn add_member(
    directory: &mut Directory,
    account: Uuid,
    tenant: Uuid,
    person: Uuid,
    zone: &str,
) {
    directory
        .memberships
        .entry(account)
        .or_default()
        .push((tenant, person));
    update_zone(directory, account, zone);
}

pub(super) async fn seed_schedule(
    db: &TestDatabase,
    clock: &TestClock,
    account_id: Uuid,
    (hour, zone): (u8, &str),
    timer: Duration,
) -> Result<()> {
    set_digest_setting(
        &db.database,
        &DigestSetting {
            account_id,
            frequency: DigestFrequency::Daily,
            hour,
            quiet_days: QuietDays::Skip,
            zone: TimeZone::get(zone)?,
        },
        clock,
        &every(timer),
    )
    .await?;
    Ok(())
}

fn every(timer: Duration) -> EmailSettings {
    EmailSettings::builder().digest_every(timer).build()
}

pub(super) async fn run_digest(
    db: &TestDatabase,
    directory: &Directory,
    clock: &Arc<TestClock>,
    timer: Duration,
    (account, count): (Uuid, usize),
) -> Result<()> {
    let notify = NotifierCapabilities::builder()
        .channels(vec![Channel::Email])
        .classes(vec![EmailClass::Activity])
        .build();
    let job = DigestJob::new(
        Arc::new(directory.clone()),
        clock.clone(),
        every(timer),
        notify,
    );
    assert_eq!(job.role(), ProcessRole::Work);
    assert_eq!(job.mode(), RunMode::Leased(DIGEST_LEASE));
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?;
    let reached = timeout(WAIT, async {
        loop {
            if digests(db, account).await?.len() >= count {
                return Ok::<(), anyhow::Error>(());
            }
            yield_now().await;
        }
    })
    .await;
    jobs.stop().await;
    reached.context("The scheduled batch must commit the selected digest intents")?
}

async fn digests(db: &TestDatabase, account: Uuid) -> Result<Vec<DeliveryIntent>> {
    Ok(list_deliveries(db.database.connection(), account)
        .await?
        .into_iter()
        .filter(|row| row.type_key == DIGEST_TYPE_KEY)
        .collect())
}

pub(super) async fn assert_due(
    db: &TestDatabase,
    account: Uuid,
    expected: &[DateTime<Utc>],
) -> Result<()> {
    let times: Vec<_> = digests(db, account)
        .await?
        .iter()
        .map(|row| row.next_attempt_at)
        .collect();
    assert_eq!(times, expected, "Each intended period keeps its own slot");
    Ok(())
}

pub(super) fn interrupted_intents(
    account: Uuid,
    slot: DateTime<Utc>,
    floor: DateTime<Utc>,
    key: &str,
) -> InsertStatement {
    let at = slot.fixed_offset();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new("notification_delivery"))
        .columns(
            [
                "id",
                "source_key",
                "slot_at",
                "purpose",
                "recipient_kind",
                "recipient_id",
                "tenant_id",
                "person_id",
                "type_key",
                "digest_period_started_at",
                "fields",
                "class",
                "lane",
                "due_at",
                "expires_at",
                "state",
                "attempts",
                "next_attempt_at",
                "kept_until",
                "created_at",
                "updated_at",
            ]
            .map(Alias::new),
        );
    for id in 101..=200 {
        let tenant = Uuid::from_u128(id);
        insert.values_panic([
            Uuid::now_v7().into(),
            format!("digest:{account}:{tenant}{key}").into(),
            at.into(),
            "digest".into(),
            "account".into(),
            account.into(),
            tenant.into(),
            member_person(account, tenant).into(),
            DIGEST_TYPE_KEY.into(),
            floor.fixed_offset().into(),
            json!({}).into(),
            "activity".into(),
            1i16.into(),
            at.into(),
            (at + TimeDelta::days(1)).into(),
            "pending".into(),
            0.into(),
            at.into(),
            (at + TimeDelta::days(7)).into(),
            at.into(),
            at.into(),
        ]);
    }
    insert
}

pub(super) fn member_person(account: Uuid, tenant: Uuid) -> Uuid {
    Uuid::from_u128(account.as_u128() ^ tenant.as_u128().wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

#[tokio::test]
async fn restore_release_blocks_queued_replayed_and_digest_mail() -> Result<()> {
    use lorebay_notifications::close_waiting_deliveries;
    use lorebay_storage::check_restore;
    use sea_orm::ConnectionTrait;
    with_database(async |db| {
        let released: DateTime<Utc> = "2026-12-04T09:00:00Z".parse()?;
        let slot: DateTime<Utc> = "2026-12-04T08:00:00Z".parse()?;
        let clock = Arc::new(TestClock::new(slot - TimeDelta::hours(1)));
        let account = Uuid::from_u128(11);
        let directory = seed_pre_release_state(db, &clock, account, slot).await?;
        let hold_id = check_restore(&db.database, None, Some(Uuid::now_v7()))
            .await?
            .context("missing hold")?;

        let closed = close_waiting_deliveries(&db.database, hold_id, released.into(), 25).await?;
        assert_eq!(closed, 100);
        db.database
            .write(async |tx| {
                tx.execute(
                    Query::update()
                        .table(Alias::new("restore_state"))
                        .value(Alias::new("released_at"), released.fixed_offset()),
                )
                .await
            })
            .await?;
        assert_pre_release_closed(db, account).await?;

        clock.set(released + TimeDelta::minutes(10));
        let job = Arc::new(DigestJob::new(
            Arc::new(directory),
            clock,
            EmailSettings::default(),
            NotifierCapabilities::builder()
                .channels(vec![Channel::Email])
                .classes(vec![EmailClass::Activity])
                .build(),
        ));
        let jobs = JobRunner::start(db.runner_settings(), vec![job]).await?;
        wait_for_next_slot(db, account, released).await?;
        jobs.stop().await;
        assert_eq!(
            list_deliveries(db.database.connection(), account)
                .await?
                .len(),
            100
        );
        Ok(())
    })
    .await
}

async fn seed_pre_release_state(
    db: &TestDatabase,
    clock: &TestClock,
    account: Uuid,
    slot: DateTime<Utc>,
) -> Result<Directory> {
    use sea_orm::sea_query::Expr;
    use sea_orm::{ConnectionTrait, ExprTrait};
    let floor = slot - TimeDelta::days(1);
    let tenant = Uuid::from_u128(101);
    let person = member_person(account, tenant);
    let mut directory = Directory::default();
    add_member(&mut directory, account, tenant, person, "UTC");
    seed_directory(db, None, &directory).await?;
    for id in 101..=200 {
        let tenant = Uuid::from_u128(id);
        seed_tenant_people(db, tenant, &[member_person(account, tenant)]).await?;
    }
    seed_schedule(db, clock, account, (8, "UTC"), DEFAULT_DIGEST_TIMER).await?;
    db.database
        .write(async |tx| {
            tx.execute(&interrupted_intents(
                account,
                slot - TimeDelta::days(1),
                floor - TimeDelta::days(1),
                ":daily:calendar:2026-12-03",
            ))
            .await?;
            tx.execute(
                Query::update()
                    .table(Alias::new("digest_setting"))
                    .value(Alias::new("next_slot_at"), slot.fixed_offset())
                    .value(
                        Alias::new("fanout"),
                        json!({"at": slot, "period_key": ":daily:calendar:2026-12-04", "cap_floor": floor}),
                    )
                    .and_where(Expr::col(Alias::new("account_id")).eq(account)),
            )
            .await
        })
        .await?;
    seed_relay_item(db, (account, tenant, person), slot).await?;
    Ok(directory)
}

async fn seed_relay_item(
    db: &TestDatabase,
    (account, tenant, person): (Uuid, Uuid, Uuid),
    slot: DateTime<Utc>,
) -> Result<()> {
    use sea_orm::ConnectionTrait;
    db.database
        .write(async |tx| {
            tx.execute(
                Query::insert()
                    .into_table(Alias::new("notification_relay_item"))
                    .columns(
                        [
                            "id",
                            "person_id",
                            "tenant_id",
                            "account_id",
                            "event_id",
                            "decided_at",
                            "held",
                        ]
                        .map(Alias::new),
                    )
                    .values_panic([
                        Uuid::now_v7().into(),
                        person.into(),
                        tenant.into(),
                        account.into(),
                        Uuid::now_v7().into(),
                        slot.fixed_offset().into(),
                        false.into(),
                    ]),
            )
            .await
        })
        .await?;
    Ok(())
}

async fn assert_pre_release_closed(db: &TestDatabase, account: Uuid) -> Result<()> {
    use lorebay_notifications::DeliveryState;
    use sea_orm::sea_query::Expr;
    use sea_orm::{ConnectionTrait, ExprTrait};
    let rows = list_deliveries(db.database.connection(), account).await?;
    assert!(rows.iter().all(|row| {
        row.state == DeliveryState::Skipped
            && row.reason.as_deref() == Some("restored")
            && row.address.is_none()
    }));
    let unassigned = db
        .database
        .connection()
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("notification_relay_item")),
        )
        .await?;
    assert!(unassigned.is_empty());
    let fanout = db
        .database
        .connection()
        .query_one(
            Query::select()
                .column(Alias::new("fanout"))
                .from(Alias::new("digest_setting"))
                .and_where(Expr::col(Alias::new("account_id")).eq(account)),
        )
        .await?
        .context("missing digest_setting")?;
    assert!(
        fanout
            .try_get::<Option<serde_json::Value>>("", "fanout")?
            .is_none()
    );
    Ok(())
}

async fn wait_for_next_slot(
    db: &TestDatabase,
    account: Uuid,
    released: DateTime<Utc>,
) -> Result<()> {
    use sea_orm::sea_query::Expr;
    use sea_orm::{ConnectionTrait, ExprTrait};
    timeout(WAIT, async {
        loop {
            let next: Option<DateTime<chrono::FixedOffset>> = db
                .database
                .connection()
                .query_one(
                    Query::select()
                        .column(Alias::new("next_slot_at"))
                        .from(Alias::new("digest_setting"))
                        .and_where(Expr::col(Alias::new("account_id")).eq(account)),
                )
                .await?
                .context("missing digest_setting")?
                .try_get_by_index(0)?;
            if next.is_some_and(|at| at.to_utc() > released) {
                break Ok::<_, anyhow::Error>(());
            }
            yield_now().await;
        }
    })
    .await?
}
