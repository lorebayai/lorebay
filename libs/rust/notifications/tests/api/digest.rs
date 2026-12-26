use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use jiff::tz::TimeZone;
use lorebay_core::{Applied, Event, HandlerFailure, LogHandler, RecordRef};
use lorebay_database::{Database, DatabaseTimeout};
use lorebay_jobs::{Job, JobRunner, ProcessRole, RunMode};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Channel, DEFAULT_DIGEST_TIMER, DIGEST_LEASE, DIGEST_TYPE_KEY, DeliveryIntent, DigestFrequency,
    DigestJob, DigestSetting, EmailClass, EmailPace, EmailRule, EmailSettings, NotificationClass,
    NotificationConsumer, NotificationRetentionJob, NotifierCapabilities, QuietDays, RelayCopy,
    list_deliveries, set_digest_setting,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, InsertStatement, Query};
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::json;
use tokio::task::yield_now;
use tokio::time::timeout;
use uuid::Uuid;

use super::delivery::{declaration, email_consumer};
use super::helpers::{
    TestClock, TestDatabase, WAIT, append_positioned, seed_directory, seed_tenant_people, until,
    with_database,
};
use super::pipeline::{Directory, commit_part, fan_out};
mod defaults;
mod worker;

#[tokio::test]
async fn time_zone_change_moves_the_next_digest() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-12-04T05:00:00Z".parse()?));
        let (mut event, mut directory) = fan_out(1)?;
        let person = event.recipients.pop().context("missing person")?;
        let account = Uuid::from_u128(1);
        let marker = Uuid::from_u128(2);
        let tenant = Uuid::from_u128(999);
        seed_schedule(
            db,
            &clock,
            account,
            (8, "Europe/Berlin"),
            DEFAULT_DIGEST_TIMER,
        )
        .await?;
        seed_schedule(
            db,
            &clock,
            marker,
            (8, "Europe/Berlin"),
            DEFAULT_DIGEST_TIMER,
        )
        .await?;
        add_member(&mut directory, account, tenant, person, "America/New_York");
        add_member(&mut directory, marker, tenant, marker, "Europe/Berlin");
        seed_directory(db, event.tenant_id, &directory).await?;

        let producer = role_notice_consumer(directory.clone(), clock.clone())?;
        assert_eq!(producer.versions("person.changed"), Some([1, 2].as_slice()));

        event.kind = "person.changed".into();
        event.occurred_at = "2026-12-04T05:00:00Z".parse()?;
        event.refs.record = Some(RecordRef::builder().id(person).kind("person").build());
        let mut host_change = event.clone();
        host_change.id = Uuid::now_v7();
        host_change.recipients.push(person);
        host_change.schema_version = 2;
        apply_profiles(db, &producer, &[event, host_change]).await?;
        let rows = list_deliveries(db.database.connection(), account).await?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].type_key, "test.role_notice");

        clock.set("2026-12-04T07:00:00Z".parse()?);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (marker, 1)).await?;
        assert!(digests(db, account).await?.is_empty());

        let new_slot = "2026-12-04T13:00:00Z".parse()?;
        clock.set(new_slot);
        run_digest(db, &directory, &clock, DEFAULT_DIGEST_TIMER, (account, 1)).await?;
        assert_due(db, account, &[new_slot]).await
    })
    .await
}

#[tokio::test]
async fn profile_change_advances_digest_before_its_prior_hour() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-12-04T05:00:00Z".parse()?));
        let (template, mut directory) = fan_out(1)?;
        let (profile, _) = scheduling_events(template)?;
        let account = Uuid::from_u128(1);
        let control = Uuid::from_u128(2);
        let marker = Uuid::from_u128(3);
        let tenant = Uuid::from_u128(999);
        let timer = DEFAULT_DIGEST_TIMER;
        for reader in [account, control] {
            seed_schedule(db, &clock, reader, (8, "America/New_York"), timer).await?;
            add_member(&mut directory, reader, tenant, reader, "Europe/Berlin");
        }
        seed_schedule(db, &clock, marker, (8, "Europe/Berlin"), timer).await?;
        add_member(&mut directory, marker, tenant, marker, "Europe/Berlin");
        seed_directory(db, None, &directory).await?;
        let producer = scheduling_consumer(directory.clone(), clock.clone())?;
        apply_profiles(db, &producer, &[profile]).await?;

        let earlier = "2026-12-04T07:00:00Z".parse()?;
        clock.set(earlier);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert_due(db, account, &[earlier]).await?;
        assert!(
            digests(db, control).await?.is_empty(),
            "A current directory zone alone leaves the later pointer in place"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_keeps_due_slot_when_schedule_phase_stays_same() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-12-04T07:59:00Z".parse()?));
        let (template, mut directory) = fan_out(1)?;
        let (mut profile, _) = scheduling_events(template)?;
        let profile_account = Uuid::from_u128(1);
        let setter_account = Uuid::from_u128(2);
        let marker = Uuid::from_u128(3);
        let tenant = Uuid::from_u128(999);
        let timer = DEFAULT_DIGEST_TIMER;
        for account in [profile_account, setter_account, marker] {
            add_member(&mut directory, account, tenant, account, "UTC");
            seed_schedule(db, &clock, account, (8, "UTC"), timer).await?;
        }
        seed_directory(db, None, &directory).await?;

        profile.occurred_at = "2026-12-04T08:00:15Z".parse()?;
        clock.set(profile.occurred_at);
        let producer = scheduling_consumer(directory.clone(), clock.clone())?;
        apply_profiles(db, &producer, &[profile]).await?;
        seed_schedule(db, &clock, setter_account, (8, "UTC"), timer).await?;

        clock.set("2026-12-04T08:01:00Z".parse()?);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        let due = "2026-12-04T08:00:00Z".parse::<DateTime<Utc>>()?;
        let accounts = [
            digests(db, profile_account).await?,
            digests(db, setter_account).await?,
        ];
        assert_eq!(
            accounts.map(|rows| rows
                .into_iter()
                .map(|row| row.next_attempt_at)
                .collect::<Vec<_>>()),
            [vec![due], vec![due]],
            "Neither an unchanged setting nor a same-zone Profile change discards a due slot"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_deduplicates_scaled_period_when_original_intent_expires() -> Result<()> {
    with_database(async |db| {
        let timer = Duration::from_secs(14 * 86_400);
        let clock = Arc::new(TestClock::new("2026-12-06T23:59:00Z".parse()?));
        let mut directory = Directory::default();
        let account = Uuid::from_u128(1);
        let marker = Uuid::from_u128(2);
        let changed_timer = Uuid::from_u128(3);
        let tenant = Uuid::from_u128(999);
        let alternate_timer = timer / 2;
        for reader in [account, marker, changed_timer] {
            add_member(&mut directory, reader, tenant, reader, "UTC");
        }
        seed_directory(db, None, &directory).await?;
        seed_schedule(db, &clock, account, (0, "UTC"), timer).await?;
        seed_schedule(db, &clock, changed_timer, (0, "UTC"), alternate_timer).await?;
        let first = "2026-12-07T00:00:00Z".parse()?;
        clock.set("2026-12-07T00:00:15Z".parse()?);
        seed_schedule(db, &clock, changed_timer, (0, "UTC"), timer).await?;
        run_digest(db, &directory, &clock, timer, (account, 1)).await?;
        assert_due(db, account, &[first]).await?;
        assert!(
            digests(db, changed_timer).await?.is_empty(),
            "A different timer's phase has already passed even when it shares the old slot time"
        );

        clock.set("2026-12-15T00:00:00Z".parse()?);
        prune_digest_intent(db, &clock, account).await?;

        seed_schedule(db, &clock, account, (6, "UTC"), alternate_timer).await?;
        let alternate = "2026-12-15T18:00:00Z".parse()?;
        clock.set(alternate);
        run_digest(db, &directory, &clock, alternate_timer, (account, 1)).await?;
        assert_due(db, account, &[alternate]).await?;

        seed_schedule(db, &clock, account, (18, "UTC"), timer).await?;
        seed_schedule(db, &clock, marker, (18, "UTC"), timer).await?;
        let revised = "2026-12-17T12:00:00Z".parse()?;
        clock.set(revised);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert_due(db, marker, &[revised]).await?;
        assert_due(db, account, &[alternate]).await?;

        let next = "2026-12-31T12:00:00Z".parse()?;
        clock.set(next);
        run_digest(db, &directory, &clock, timer, (account, 2)).await?;
        assert_due(db, account, &[alternate, next]).await
    })
    .await
}

#[tokio::test]
async fn digest_keeps_original_date_when_gap_moves_slot_past_midnight() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-03-29T00:50:00Z".parse()?));
        let account = Uuid::from_u128(101);
        let marker = Uuid::from_u128(102);
        let tenant = Uuid::from_u128(101);
        let timer = DEFAULT_DIGEST_TIMER;
        let mut directory = Directory::default();
        add_member(&mut directory, account, tenant, account, "America/Nuuk");
        add_member(&mut directory, marker, tenant, marker, "UTC");
        seed_directory(db, None, &directory).await?;
        seed_schedule(db, &clock, account, (23, "America/Nuuk"), timer).await?;
        seed_schedule(db, &clock, marker, (1, "UTC"), timer).await?;

        let due = "2026-03-29T01:00:00Z".parse()?;
        clock.set(due);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert_due(db, account, &[due]).await?;
        assert_tenant_slots(db, account, due, "2026-03-28", 1).await
    })
    .await
}

#[tokio::test]
async fn digest_resolves_gap_and_fold_at_chosen_hour() -> Result<()> {
    with_database(async |db| {
        let gap = Uuid::from_u128(1);
        let fold = Uuid::from_u128(2);
        let marker = Uuid::from_u128(3);
        let tenant = Uuid::from_u128(999);
        let timer = DEFAULT_DIGEST_TIMER;
        let clock = Arc::new(TestClock::new(
            "2026-03-29T00:00:00Z".parse::<DateTime<Utc>>()? - TimeDelta::minutes(1),
        ));
        let mut directory = Directory::default();
        for account in [gap, fold] {
            add_member(&mut directory, account, tenant, account, "Europe/Berlin");
        }
        add_member(&mut directory, marker, tenant, marker, "UTC");
        seed_directory(db, None, &directory).await?;
        seed_schedule(db, &clock, gap, (2, "Europe/Berlin"), timer).await?;
        seed_schedule(db, &clock, marker, (0, "UTC"), timer).await?;
        clock.set("2026-03-29T00:00:00Z".parse()?);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert!(digests(db, gap).await?.is_empty());
        let gap_slot = "2026-03-29T01:00:00Z".parse()?;
        clock.set(gap_slot);
        run_digest(db, &directory, &clock, timer, (gap, 1)).await?;
        assert_due(db, gap, &[gap_slot]).await?;

        clock.set("2026-10-24T23:59:00Z".parse()?);
        seed_schedule(db, &clock, fold, (2, "Europe/Berlin"), timer).await?;
        seed_schedule(db, &clock, marker, (1, "UTC"), timer).await?;
        let first = "2026-10-25T00:00:00Z".parse()?;
        clock.set(first);
        run_digest(db, &directory, &clock, timer, (fold, 1)).await?;
        clock.set("2026-10-25T01:00:00Z".parse()?);
        run_digest(db, &directory, &clock, timer, (marker, 2)).await?;
        assert_due(db, fold, &[first]).await
    })
    .await
}

#[tokio::test]
async fn digest_deduplicates_scaled_period_after_zone_change() -> Result<()> {
    with_database(async |db| {
        let timer = Duration::from_secs(3_600);
        let clock = Arc::new(TestClock::new("2026-12-04T07:00:00Z".parse()?));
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
async fn digest_finishes_partial_fanout_after_schedule_changes() -> Result<()> {
    with_database(async |db| {
        let timer = DEFAULT_DIGEST_TIMER;
        let clock = Arc::new(TestClock::new("2026-12-04T05:00:00Z".parse()?));
        let (template, mut directory) = fan_out(1)?;
        let (profile, _) = scheduling_events(template)?;
        let account = Uuid::from_u128(1);
        let off = Uuid::from_u128(2);
        let through = "2026-12-04T07:00:00Z".parse()?;
        for reader in [account, off] {
            seed_schedule(db, &clock, reader, (8, "Europe/Berlin"), timer).await?;
            for tenant in 101..=202 {
                let tenant = Uuid::from_u128(tenant);
                add_member(
                    &mut directory,
                    reader,
                    tenant,
                    member_person(reader, tenant),
                    "Europe/Berlin",
                );
            }
            seed_directory(db, None, &directory).await?;
            interrupt_fanout(db, reader, through).await?;
        }
        clock.set("2026-12-04T07:10:00Z".parse()?);
        update_zone(&directory, account, "America/New_York");
        let producer = scheduling_consumer(directory.clone(), clock.clone())?;
        apply_profiles(db, &producer, &[profile]).await?;
        set_digest_setting(
            &db.database,
            &DigestSetting {
                account_id: off,
                frequency: DigestFrequency::Off,
                hour: 8,
                quiet_days: QuietDays::Skip,
                zone: TimeZone::UTC,
            },
            &*clock,
            &every(timer),
        )
        .await?;

        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&account);
        run_digest(db, &directory, &clock, timer, (off, 102)).await?;
        for reader in [account, off] {
            assert_tenant_slots(db, reader, through, "2026-12-04", 102).await?;
        }

        let revised = "2026-12-05T13:00:00Z".parse()?;
        update_zone(&directory, account, "America/New_York");
        clock.set(revised);
        run_digest(db, &directory, &clock, timer, (account, 204)).await?;
        assert_tenant_slots(db, account, revised, "2026-12-05", 102).await?;
        assert_eq!(digests(db, off).await?.len(), 102);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn digest_scans_all_pages_and_advances_empty_and_stale_slots() -> Result<()> {
    with_database(async |db| {
        let timer = DEFAULT_DIGEST_TIMER;
        let clock = Arc::new(TestClock::new("2026-12-03T06:00:00Z".parse()?));
        let stale = Uuid::from_u128(1);
        let empty = Uuid::from_u128(2);
        let tail = Uuid::from_u128(504);
        let omitted = Uuid::from_u128(505);
        let malformed = Uuid::from_u128(506);
        let tenant = Uuid::from_u128(999);
        let mut directory = Directory::default();
        add_member(&mut directory, stale, tenant, stale, "UTC");
        seed_schedule(db, &clock, stale, (7, "UTC"), timer).await?;
        clock.set("2026-12-04T06:00:00Z".parse()?);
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

#[tokio::test]
async fn digest_preserves_due_slot_when_account_is_deleting() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-12-04T06:00:00Z".parse()?));
        let account = Uuid::from_u128(1);
        let marker = Uuid::from_u128(2);
        let tenant = Uuid::from_u128(999);
        let timer = DEFAULT_DIGEST_TIMER;
        let mut directory = Directory::default();
        for member in [account, marker] {
            add_member(&mut directory, member, tenant, member, "UTC");
            seed_schedule(db, &clock, member, (7, "UTC"), timer).await?;
        }
        seed_directory(db, None, &directory).await?;
        directory.deleting.insert(account);
        let slot = "2026-12-04T07:00:00Z".parse::<DateTime<Utc>>()?;
        clock.set(slot);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert!(
            digests(db, account).await?.is_empty(),
            "An account undergoing deletion owes no new digest"
        );

        directory.deleting.remove(&account);
        clock.set(slot + TimeDelta::minutes(1));
        run_digest(db, &directory, &clock, timer, (account, 1)).await?;
        assert_due(db, account, &[slot]).await
    })
    .await
}

#[tokio::test]
async fn scheduling_read_rejects_unavailable_profile_zones() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let (answer, directory) = fan_out(1)?;
        seed_directory(db, answer.tenant_id, &directory).await?;
        let account = Uuid::from_u128(1);
        let clock = Arc::new(TestClock::new(answer.occurred_at));
        let producer = scheduling_consumer(directory.clone(), clock.clone())?;
        let (profile, answer) = scheduling_events(answer)?;
        let events = append_positioned(database, &[profile, answer]).await?;
        let (profile, answer) = (&events[..1], &events[1..]);

        let no_setting = producer.read(database, profile).await?;
        commit_part(database, &producer, &profile[0], &no_setting, None).await?;

        set_digest_setting(
            database,
            &DigestSetting {
                account_id: account,
                frequency: DigestFrequency::Daily,
                hour: 8,
                quiet_days: QuietDays::Skip,
                zone: TimeZone::UTC,
            },
            &*clock,
            &EmailSettings::default(),
        )
        .await?;

        assert_zone_unavailable(&producer, database, profile).await?;
        assert_zone_unavailable(&producer, database, answer).await?;
        update_zone(&directory, account, "Invalid/Iana");
        assert_zone_unavailable(&producer, database, profile).await?;
        assert_zone_unavailable(&producer, database, answer).await?;

        update_zone(&directory, account, "UTC");
        let read = producer.read(database, &events).await?;
        for event in &events {
            commit_part(database, &producer, event, &read, None).await?;
        }
        let mut unavailable = directory;
        unavailable.zone_failure = Some(HandlerFailure {
            code: "test_directory_read",
            step: Some("profile_zone"),
        });
        let failed = scheduling_consumer(unavailable, clock)?
            .read(database, profile)
            .await
            .err()
            .context("the failed zone read stops the handler")?;
        let failure = failed
            .downcast_ref::<HandlerFailure>()
            .context("missing Host failure")?;
        assert_eq!(
            (failure.code, failure.step),
            ("test_directory_read", Some("profile_zone"))
        );
        assert!(failed.chain().any(|cause| cause.is::<DatabaseTimeout>()));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn profile_apply_rejects_stale_zone_when_digest_is_enabled() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::from_u128(1);
        let at = "2026-12-04T05:00:00Z".parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(at));
        let (template, directory) = fan_out(1)?;
        seed_directory(db, template.tenant_id, &directory).await?;
        let (mut profile, _) = scheduling_events(template)?;
        profile.occurred_at = at;

        let prior_zone = TimeZone::get("Europe/Berlin")?;
        update_zone(&directory, account, "America/New_York");
        let producer = scheduling_consumer(directory, clock.clone())?;
        let events = append_positioned(database, from_ref(&profile)).await?;
        let stale = producer.read(database, &events).await?;

        set_digest_setting(
            database,
            &DigestSetting {
                account_id: account,
                frequency: DigestFrequency::Daily,
                hour: 8,
                quiet_days: QuietDays::Skip,
                zone: prior_zone,
            },
            &*clock,
            &EmailSettings::default(),
        )
        .await?;

        let error = commit_part(database, &producer, &events[0], &stale, None)
            .await
            .err()
            .context("The newly enabled schedule needs the changed Profile zone")?;
        let failure = error
            .chain()
            .find_map(|cause| cause.downcast_ref::<HandlerFailure>())
            .context("missing typed schedule failure")?;
        assert_eq!(
            (failure.code, failure.step),
            ("time_zone_unavailable", Some("time_zones"))
        );

        let fresh = producer.read(database, &events).await?;
        assert_eq!(
            commit_part(database, &producer, &events[0], &fresh, None).await?,
            Applied::Done
        );
        Ok(())
    })
    .await
}

pub(super) fn scheduling_events(mut answer: Event) -> Result<(Event, Event)> {
    let person = *answer.recipients.first().context("missing person")?;
    answer.kind = "test.question_answered".into();
    let mut profile = answer.clone();
    profile.id = Uuid::now_v7();
    profile.kind = "person.changed".into();
    profile.recipients.clear();
    profile.refs.record = Some(RecordRef::builder().id(person).kind("person").build());
    Ok((profile, answer))
}

fn role_notice_consumer(
    directory: Directory,
    clock: Arc<TestClock>,
) -> Result<NotificationConsumer> {
    let mut notice = declaration(
        "test.role_notice",
        NotificationClass::Transactional,
        EmailRule::Always {
            footer: "Lorebay always sends role change emails. You can't turn them off.".into(),
            listed: Some("role change emails".into()),
            pace: EmailPace::AtOnce,
        },
    );
    notice.moments = [("person.changed".into(), vec![2])].into();
    email_consumer(
        vec![notice],
        directory,
        Arc::new(InProcessLiveBus::default()),
        clock,
        vec![EmailClass::Transactional],
    )
}

fn scheduling_consumer(
    directory: Directory,
    clock: Arc<TestClock>,
) -> Result<NotificationConsumer> {
    let mut relay = declaration(
        "test.question_answered",
        NotificationClass::Activity { category: None },
        EmailRule::Never,
    );
    relay.relay_copy = RelayCopy::QuestionAnswer;
    email_consumer(
        vec![relay],
        directory,
        Arc::new(InProcessLiveBus::default()),
        clock,
        vec![EmailClass::Transactional],
    )
}

fn update_zone(directory: &Directory, account: Uuid, zone: &str) {
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(account, zone.into());
}

async fn assert_zone_unavailable(
    producer: &NotificationConsumer,
    database: &Database,
    events: &[Event],
) -> Result<()> {
    let error = producer
        .read(database, events)
        .await
        .err()
        .context("Unavailable zone data must stop a civil-time decision")?;
    let failure = error
        .downcast_ref::<HandlerFailure>()
        .context("missing zone lookup failure")?;
    assert_eq!(
        (failure.code, failure.step),
        ("time_zone_unavailable", Some("time_zones"))
    );
    Ok(())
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

async fn apply_profiles(
    db: &TestDatabase,
    producer: &NotificationConsumer,
    events: &[Event],
) -> Result<()> {
    let events = append_positioned(&db.database, events).await?;
    let read = producer.read(&db.database, &events).await?;
    for event in &events {
        commit_part(&db.database, producer, event, &read, None).await?;
    }
    Ok(())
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

async fn prune_digest_intent(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
    account: Uuid,
) -> Result<()> {
    let job = NotificationRetentionJob::new(Arc::new(InProcessLiveBus::default()), clock.clone());
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?;
    let pruned = until(async || Ok(digests(db, account).await?.is_empty().then_some(()))).await;
    jobs.stop().await;
    pruned.context("The original intent expires before the period ends")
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

async fn assert_tenant_slots(
    db: &TestDatabase,
    account: Uuid,
    slot: DateTime<Utc>,
    date: &str,
    count: u128,
) -> Result<()> {
    let keys: BTreeSet<_> = digests(db, account)
        .await?
        .into_iter()
        .filter(|row| row.next_attempt_at == slot)
        .map(|row| row.source_key)
        .collect();
    let expected = (101..101 + count)
        .map(|id| {
            format!(
                "digest:{account}:{}:daily:calendar:{date}",
                Uuid::from_u128(id)
            )
        })
        .collect();
    assert_eq!(
        keys, expected,
        "Every tenant shares the original immutable period"
    );
    Ok(())
}

async fn interrupt_fanout(db: &TestDatabase, account: Uuid, slot: DateTime<Utc>) -> Result<()> {
    let floor = slot - TimeDelta::days(1);
    let key = ":daily:calendar:2026-12-04";
    let bookmark = json!({"at": slot, "period_key": key, "cap_floor": floor});
    db.database
        .write(async |tx| {
            tx.execute(
                &Query::update()
                    .table(Alias::new("digest_setting"))
                    .value(Alias::new("fanout"), bookmark)
                    .and_where(Expr::col(Alias::new("account_id")).eq(account))
                    .to_owned(),
            )
            .await?;
            tx.execute(&interrupted_intents(account, slot, floor, key))
                .await?;
            Ok::<(), DbErr>(())
        })
        .await?;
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
