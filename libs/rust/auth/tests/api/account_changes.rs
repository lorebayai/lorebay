use super::helpers::default_bases;
use std::slice::from_ref;
use std::sync::Arc;
lorebay_testkit::identity_fixture!();
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{
    AuthState, OutsideAccount, ProfileChange, ProfileError, change_profile, delete_account,
};
use lorebay_core::{
    OperationWriteRecord, Person, PersonError, TenantError, TenantKind, TenantSlug, WriteOperation,
    WriteScope, person_by_id, tenant_slug_availability, tenants_by_id,
};
use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseConnection, TransactionTrait};
use tokio::spawn;
use tokio::task::JoinHandle;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_events::{open_sign_up, outside_alice};
use super::helpers::{
    AuthHarness, Records, TestDatabase, assert_commits, commit_fields, delete_account_record,
    delete_tenant_record, expected_record, hold_row, past_org_id, person_id_in, probe_nowait,
    remove_person_record, until, wait_for_database_lock_waiters, with_database,
};

const LONG_WAIT: Duration = Duration::from_secs(10);
const WAKE_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Subject {
    account: Uuid,
    personal: Uuid,
    persons: Vec<(Uuid, Uuid)>,
}

#[tokio::test]
async fn change_profile_renames_person_in_every_active_tenant() -> Result<()> {
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let (org_a, org_b, org_c, org_d) = (
            past_org_id(1),
            past_org_id(2),
            past_org_id(3),
            past_org_id(4),
        );
        for (id, slug) in [
            (org_a, "org-a"),
            (org_b, "org-b"),
            (org_c, "org-c"),
            (org_d, "org-d"),
        ] {
            harness.create_org(id, slug).await?;
        }
        harness
            .apply_users(org_a, "org-a", &["alice", "bob"])
            .await?;
        harness
            .apply_users(org_b, "org-b", &["alice", "bob"])
            .await?;
        harness.apply_users(org_c, "org-c", &["alice"]).await?;
        harness.apply_users(org_c, "org-c", &["carol"]).await?;
        harness.apply_users(org_d, "org-d", &["alice"]).await?;
        harness.delete_org(org_d).await?;

        let alice = subject(&harness, "alice", &[org_a, org_b]).await?;
        let bob = subject(&harness, "bob", &[org_a, org_b]).await?;
        let removed_c = person_id_in(&harness, org_c, "alice").await?;
        harness.take_records();

        verify_rename(db, &harness, &alice, bob.account, (org_c, removed_c)).await?;
        let runner = harness.start_job(db).await?;
        verify_same_values(&harness, alice.account).await?;
        verify_wake_name_only(&harness, &alice).await?;
        runner.stop().await;

        verify_nothing_left(db, &harness, &bob).await?;
        Ok(())
    })
    .await
}

async fn assert_claimed_slug(
    harness: &AuthHarness,
    slug: &str,
    tenant: &str,
    kind: TenantKind,
) -> Result<()> {
    assert_eq!(harness.personal_tenant(slug).await?.id, tenant);
    let transaction = harness.state.database.connection().begin().await?;
    assert!(
        !tenant_slug_availability(
            &transaction,
            &TenantSlug::try_from(slug.to_owned())?,
            kind,
            lorebay_core::Settings::default().new_name_tries
        )
        .await?
        .available
    );
    transaction.commit().await?;
    Ok(())
}

async fn verify_rename(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
    bob: Uuid,
    (org_c, removed_c): (Uuid, Uuid),
) -> Result<()> {
    change_profile(
        &harness.state,
        alice.account,
        ProfileChange::builder()
            .name("Alice Two".to_owned())
            .username(TenantSlug::try_from("alice-2".to_owned())?)
            .build(),
    )
    .await?;
    assert_eq!(personal_slug(harness, alice.personal).await?, "alice-2");
    let refused = change_profile(
        &harness.state,
        bob,
        ProfileChange::builder()
            .username(TenantSlug::try_from("alice".to_owned())?)
            .build(),
    )
    .await;
    assert!(matches!(
        refused,
        Err(ProfileError::Tenant(TenantError::SlugTaken { .. }))
    ));
    assert!(matches!(harness.create_org(past_org_id(5), "alice").await,
        Err(error) if error.downcast_ref::<TenantError>().is_some_and(|e| matches!(e, TenantError::SlugTaken { .. }))));
    let runner = harness.start_job(db).await?;
    wait_for_people_and_commits(harness, alice, ("alice-2", "Alice Two"), 5, LONG_WAIT).await?;
    runner.stop().await;
    let c_person = read_person(harness, org_c, removed_c)
        .await?
        .context("missing removed person in org C")?;
    assert_eq!(
        (c_person.username.as_str(), c_person.name.as_str()),
        ("alice", "alice")
    );

    let commits = harness.take_records();
    let expected = expected_propagation_commits(
        alice,
        vec![tenant_record(alice.personal), profile_record(alice.account)],
    );
    assert_commits(&commits, &expected);
    Ok(())
}

async fn verify_same_values(harness: &AuthHarness, account: Uuid) -> Result<()> {
    change_profile(
        &harness.state,
        account,
        ProfileChange::builder()
            .name("Alice Two".to_owned())
            .username(TenantSlug::try_from("alice-2".to_owned())?)
            .build(),
    )
    .await?;
    let commits = harness.take_records();
    assert_commits(&commits, &[vec![]]);
    change_profile(
        &harness.state,
        account,
        ProfileChange::builder()
            .time_zone("Europe/Berlin".to_owned())
            .build(),
    )
    .await?;
    assert_commits(&harness.take_records(), &[vec![profile_record(account)]]);
    change_profile(
        &harness.state,
        account,
        ProfileChange::builder()
            .time_zone("Europe/Berlin".to_owned())
            .build(),
    )
    .await?;
    assert_commits(&harness.take_records(), &[vec![]]);
    Ok(())
}

async fn verify_wake_name_only(harness: &AuthHarness, alice: &Subject) -> Result<()> {
    change_profile(
        &harness.state,
        alice.account,
        ProfileChange::builder()
            .name("Alice Three".to_owned())
            .build(),
    )
    .await?;
    wait_for_people_and_commits(harness, alice, ("alice-2", "Alice Three"), 5, WAKE_WAIT).await?;
    let commits = harness.take_records();
    assert_eq!(
        harness.personal_tenant("alice-2").await?.name,
        "Alice Three"
    );
    let expected = expected_propagation_commits(
        alice,
        vec![tenant_record(alice.personal), profile_record(alice.account)],
    );
    assert_commits(&commits, &expected);
    Ok(())
}

async fn verify_nothing_left(
    db: &TestDatabase,
    harness: &AuthHarness,
    bob: &Subject,
) -> Result<()> {
    harness.take_records();
    let runner = harness.start_job(db).await?;
    change_profile(
        &harness.state,
        bob.account,
        ProfileChange::builder().name("Bob Two".to_owned()).build(),
    )
    .await?;
    wait_for_people_and_commits(harness, bob, ("bob", "Bob Two"), 5, LONG_WAIT).await?;
    let commits = harness.take_records();
    runner.stop().await;
    let expected = expected_propagation_commits(
        bob,
        vec![tenant_record(bob.personal), profile_record(bob.account)],
    );
    assert_commits(&commits, &expected);
    Ok(())
}

#[tokio::test]
async fn change_profile_frees_only_a_username_the_person_never_chose() -> Result<()> {
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let account = open_sign_up(&harness)
            .ensure_account(outside_alice())
            .await?;
        for username in ["alice", "alice-2"] {
            let username = TenantSlug::try_from(username.to_owned())?;
            let change = ProfileChange::builder().username(username).build();
            change_profile(&harness.state, account, change).await?;
        }
        let runner = harness.start_job(db).await?;
        let suggested = TenantSlug::try_from("person".to_owned())?;
        until(LONG_WAIT, async || {
            let tx = harness.state.database.connection().begin().await?;
            let free = tenant_slug_availability(
                &tx,
                &suggested,
                TenantKind::Personal,
                lorebay_core::Settings::default().new_name_tries,
            )
            .await?;
            tx.commit().await?;
            Ok(free.available.then_some(()))
        })
        .await?;
        runner.stop().await;
        let personal = harness.personal_tenant("alice-2").await?.id;
        assert_claimed_slug(&harness, "alice", &personal, TenantKind::Personal).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_profile_replaces_placeholder_name_when_confirming_username() -> Result<()> {
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let inbound = open_sign_up(&harness);
        let first = OutsideAccount::builder()
            .issuer("https://issuer.example")
            .subject("outside-first")
            .email(Some("first@example.test".to_owned()))
            .email_verified(true)
            .build();
        inbound.ensure_account(first).await?;
        let account = inbound.ensure_account(outside_alice()).await?;
        let confirm = ProfileChange::builder()
            .username(TenantSlug::try_from("maya".to_owned())?)
            .confirm_username(true)
            .build();
        change_profile(&harness.state, account, confirm).await?;
        assert_eq!(harness.personal_tenant("maya").await?.name, "maya");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_profile_restarts_job_from_first_tenant_when_newer_change_commits() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (harness, alice, _org_a, org_b) = setup_alice_two_orgs(db).await?;
        let held_b = hold_row(observer, "space_tenant", ("id", org_b), LockType::Update).await?;
        let runner = harness.start_job(db).await?;
        change_profile(
            &harness.state,
            alice.account,
            ProfileChange::builder()
                .name("One".to_owned())
                .username(TenantSlug::try_from("alice-2".to_owned())?)
                .build(),
        )
        .await?;
        until(LONG_WAIT, async || {
            let person = read_person(&harness, alice.persons[0].0, alice.persons[0].1).await?;
            Ok(person.filter(|person| person.name == "One"))
        })
        .await?;
        wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
            waiting[0].contains("space_tenant") && waiting[0].contains("FOR NO KEY UPDATE")
        })
        .await?;

        change_profile(
            &harness.state,
            alice.account,
            ProfileChange::builder()
                .name("Two".to_owned())
                .username(TenantSlug::try_from("alice-3".to_owned())?)
                .build(),
        )
        .await?;
        held_b.rollback().await?;

        wait_for_people_and_commits(&harness, &alice, ("alice-3", "Two"), 7, LONG_WAIT).await?;
        runner.stop().await;

        let commits = harness.take_records();
        let expected = vec![
            vec![tenant_record(alice.personal), profile_record(alice.account)],
            vec![person_record(alice.persons[0].0, alice.persons[0].1)],
            vec![tenant_record(alice.personal), profile_record(alice.account)],
            vec![person_record(alice.persons[0].0, alice.persons[0].1)],
            vec![person_record(alice.persons[1].0, alice.persons[1].1)],
            vec![person_record(alice.persons[2].0, alice.persons[2].1)],
            vec![],
        ];
        assert_commits(&commits, &expected);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn account_change_job_resumes_from_last_finished_tenant_when_stopped_between_tenants()
-> Result<()> {
    for newer_save in [false, true] {
        with_database(async |db| {
            let (harness, alice, _org_a, _org_b) = setup_alice_two_orgs(db).await?;
            change_profile(
                &harness.state,
                alice.account,
                ProfileChange::builder()
                    .name("Alice Resumed".to_owned())
                    .username(TenantSlug::try_from("alice-2".to_owned())?)
                    .build(),
            )
            .await?;
            harness.take_records();

            verify_first_pass_stops(db, &harness, &alice).await?;
            if newer_save {
                change_profile(
                    &harness.state,
                    alice.account,
                    ProfileChange::builder()
                        .name("Alice Latest".to_owned())
                        .username(TenantSlug::try_from("alice-3".to_owned())?)
                        .build(),
                )
                .await?;
                assert_commits(
                    &harness.take_records(),
                    &[vec![
                        tenant_record(alice.personal),
                        profile_record(alice.account),
                    ]],
                );
            }

            verify_resumed_profile(db, &harness, &alice, newer_save).await?;
            Ok(())
        })
        .await?;
    }
    Ok(())
}

async fn verify_resumed_profile(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
    newer_save: bool,
) -> Result<()> {
    let runner = harness.start_job(db).await?;
    let expected = if newer_save {
        ("alice-3", "Alice Latest")
    } else {
        ("alice-2", "Alice Resumed")
    };
    wait_for_people_and_commits(
        harness,
        alice,
        expected,
        if newer_save { 4 } else { 3 },
        WAKE_WAIT,
    )
    .await?;
    runner.stop().await;
    let run2 = harness.take_records();
    let mut expected = Vec::new();
    if newer_save {
        expected.push(vec![person_record(alice.persons[0].0, alice.persons[0].1)]);
    }
    expected.extend([
        vec![person_record(alice.persons[1].0, alice.persons[1].1)],
        vec![person_record(alice.persons[2].0, alice.persons[2].1)],
        vec![],
    ]);
    assert_commits(&run2, &expected);
    Ok(())
}

async fn verify_first_pass_stops(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
) -> Result<()> {
    let aborted = harness.hold.arm(2);
    let runner = harness.start_job(db).await?;
    harness.hold.wait_entered().await?;
    drop(runner);
    let _ = aborted.await;

    for (&(tenant, person_id), expected_name) in
        alice
            .persons
            .iter()
            .zip(["Alice Resumed", "alice", "alice"])
    {
        let person = read_person(harness, tenant, person_id)
            .await?
            .context("missing person")?;
        assert_eq!(person.name, expected_name);
    }
    let run1 = harness.take_records();
    assert_commits(
        &run1,
        &[vec![person_record(alice.persons[0].0, alice.persons[0].1)]],
    );

    Ok(())
}

#[derive(Clone, Copy)]
enum LockedWriter {
    ChangeProfile,
    DeleteStart,
    DeletionFinalWrite,
    DeletionOrgWrite,
    DeletionPersonalWrite,
    JobTenantWrite,
}

#[tokio::test]
async fn account_change_writes_lock_account_then_tenant_then_change() -> Result<()> {
    for writer in [
        LockedWriter::ChangeProfile,
        LockedWriter::JobTenantWrite,
        LockedWriter::DeleteStart,
        LockedWriter::DeletionOrgWrite,
        LockedWriter::DeletionPersonalWrite,
        LockedWriter::DeletionFinalWrite,
    ] {
        run_lock_order_row(writer).await?;
    }
    run_concurrent_delete_starts().await
}

async fn run_lock_order_row(writer: LockedWriter) -> Result<()> {
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let org_a = past_org_id(1);
        harness.create_org(org_a, "org-a").await?;
        let only_personal = matches!(
            writer,
            LockedWriter::DeletionPersonalWrite | LockedWriter::DeletionFinalWrite
        );
        let users = if only_personal {
            &["alice", "bob"][..]
        } else {
            &["alice"][..]
        };
        harness.apply_users(org_a, "org-a", users).await?;
        let alice = subject(&harness, "alice", &[org_a]).await?;
        if only_personal {
            harness.apply_users(org_a, "org-a", &["bob"]).await?;
        }
        if matches!(
            writer,
            LockedWriter::ChangeProfile | LockedWriter::JobTenantWrite | LockedWriter::DeleteStart
        ) {
            change_profile(
                &harness.state,
                alice.account,
                ProfileChange::builder()
                    .name("Alice Pending".to_owned())
                    .build(),
            )
            .await?;
        } else {
            delete_account(&harness.state, alice.account).await?;
        }
        harness.take_records();
        let Some(observer) = &db.observer else {
            return verify_sqlite_lock_row(db, &harness, &alice, writer).await;
        };
        if matches!(writer, LockedWriter::DeletionFinalWrite) {
            return verify_final_deletion_lock_order(db, &harness, observer, &alice).await;
        }
        verify_lock_order(db, &harness, observer, &alice, writer).await
    })
    .await
}

async fn verify_lock_order(
    db: &TestDatabase,
    harness: &AuthHarness,
    observer: &DatabaseConnection,
    alice: &Subject,
    writer: LockedWriter,
) -> Result<()> {
    let held_account =
        hold_row(observer, "account", ("id", alice.account), LockType::Update).await?;
    let held_change = hold_row(
        observer,
        "account_change",
        ("account_id", alice.account),
        LockType::Update,
    )
    .await?;

    let (target_tenant, account_mode) = match writer {
        LockedWriter::ChangeProfile => (alice.personal, "FOR NO KEY UPDATE"),
        LockedWriter::DeleteStart => (alice.personal, "FOR UPDATE"),
        LockedWriter::JobTenantWrite | LockedWriter::DeletionOrgWrite => {
            (alice.persons[0].0, "FOR KEY SHARE")
        }
        LockedWriter::DeletionPersonalWrite | LockedWriter::DeletionFinalWrite => {
            (alice.personal, "FOR KEY SHARE")
        }
    };
    let task = start_locked_writer(db, harness, alice, writer).await?;

    wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account\"")
            && !waiting[0].contains("account_change")
            && !waiting[0].contains("account_person")
            && waiting[0].contains(account_mode)
    })
    .await?;
    assert!(
        probe_nowait(
            observer,
            "space_tenant",
            ("id", target_tenant),
            LockType::Update
        )
        .await?,
        "tenant lock must still be free while writer waits on account"
    );

    held_account.rollback().await?;
    wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account_change\"")
            && (matches!(writer, LockedWriter::ChangeProfile) || waiting[0].contains("FOR UPDATE"))
    })
    .await?;
    assert_tenant_and_link_modes(observer, target_tenant, alice.persons[0].1, writer).await?;

    held_change.rollback().await?;
    task.await??;
    assert_commits(
        &harness.take_records(),
        &expected_writer_commits(alice, writer),
    );
    Ok(())
}

async fn start_locked_writer(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
    writer: LockedWriter,
) -> Result<JoinHandle<Result<()>>> {
    let state = harness.state.clone();
    let account = alice.account;
    match writer {
        LockedWriter::ChangeProfile => {
            let slug = TenantSlug::try_from("alice-2".to_owned())?;
            Ok(spawn(async move {
                change_profile(
                    &state,
                    account,
                    ProfileChange::builder().username(slug).build(),
                )
                .await
                .map_err(Into::into)
            }))
        }
        LockedWriter::DeleteStart => Ok(spawn(async move {
            delete_account(&state, account).await.map_err(Into::into)
        })),
        LockedWriter::JobTenantWrite => {
            let alice = alice.clone();
            let records = harness.records.clone();
            let runner = harness.start_job(db).await?;
            Ok(spawn(async move {
                wait_for_people_and_commits_on(
                    &state,
                    &records,
                    &alice,
                    ("alice", "Alice Pending"),
                    (3, LONG_WAIT),
                )
                .await?;
                runner.stop().await;
                Ok(())
            }))
        }
        LockedWriter::DeletionOrgWrite
        | LockedWriter::DeletionPersonalWrite
        | LockedWriter::DeletionFinalWrite => {
            let expected_len = expected_writer_commits(alice, writer).len();
            let records = harness.records.clone();
            let runner = harness.start_job(db).await?;
            Ok(spawn(async move {
                wait_for_commit_count(&records, expected_len).await?;
                runner.stop().await;
                Ok(())
            }))
        }
    }
}

async fn assert_tenant_and_link_modes(
    observer: &DatabaseConnection,
    tenant: Uuid,
    person_a: Uuid,
    writer: LockedWriter,
) -> Result<()> {
    match writer {
        LockedWriter::ChangeProfile => {
            assert_tenant_no_key_update(observer, tenant).await?;
            let free = probe_nowait(
                observer,
                "space_tenant",
                ("id", tenant),
                LockType::NoKeyUpdate,
            )
            .await?;
            assert!(
                !free,
                "personal tenant must block FOR NO KEY UPDATE NOWAIT (at least FOR SHARE)"
            );
        }
        LockedWriter::DeletionOrgWrite => {
            assert_tenant_no_key_update(observer, tenant).await?;
            let free = probe_nowait(
                observer,
                "account_person",
                ("person_id", person_a),
                LockType::KeyShare,
            )
            .await?;
            assert!(!free, "deletion link must be locked FOR UPDATE");
        }
        LockedWriter::DeletionPersonalWrite => {
            let free =
                probe_nowait(observer, "space_tenant", ("id", tenant), LockType::KeyShare).await?;
            assert!(!free, "personal tenant must be locked FOR UPDATE");
        }
        LockedWriter::JobTenantWrite => {
            assert_tenant_no_key_update(observer, tenant).await?;
            let link = ("person_id", person_a);
            assert!(
                !probe_nowait(observer, "account_person", link, LockType::NoKeyUpdate).await?,
                "link must be locked at least FOR SHARE",
            );
            assert!(
                probe_nowait(observer, "account_person", link, LockType::Share).await?,
                "link must be locked FOR SHARE",
            );
        }
        LockedWriter::DeleteStart | LockedWriter::DeletionFinalWrite => {}
    }
    Ok(())
}

async fn assert_tenant_no_key_update(observer: &DatabaseConnection, tenant: Uuid) -> Result<()> {
    assert!(
        !probe_nowait(observer, "space_tenant", ("id", tenant), LockType::Share).await?,
        "tenant must be locked at least FOR NO KEY UPDATE"
    );
    assert!(
        probe_nowait(observer, "space_tenant", ("id", tenant), LockType::KeyShare).await?,
        "tenant must not be locked FOR UPDATE"
    );
    Ok(())
}

async fn verify_final_deletion_lock_order(
    db: &TestDatabase,
    harness: &AuthHarness,
    observer: &DatabaseConnection,
    alice: &Subject,
) -> Result<()> {
    let held_account = hold_row(
        observer,
        "account",
        ("id", alice.account),
        LockType::NoKeyUpdate,
    )
    .await?;
    let expected_len = expected_writer_commits(alice, LockedWriter::DeletionFinalWrite).len();
    let runner = harness.start_job(db).await?;
    wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account\"")
            && !waiting[0].contains("account_change")
            && waiting[0].contains("FOR UPDATE")
    })
    .await?;
    let held_change = hold_row(
        observer,
        "account_change",
        ("account_id", alice.account),
        LockType::Update,
    )
    .await?;
    held_account.rollback().await?;
    wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account_change\"") && waiting[0].contains("FOR UPDATE")
    })
    .await?;
    held_change.rollback().await?;
    wait_for_commit_count(&harness.records, expected_len).await?;
    runner.stop().await;
    assert_commits(
        &harness.take_records(),
        &expected_writer_commits(alice, LockedWriter::DeletionFinalWrite),
    );
    Ok(())
}

async fn verify_sqlite_lock_row(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
    writer: LockedWriter,
) -> Result<()> {
    if matches!(
        writer,
        LockedWriter::ChangeProfile | LockedWriter::JobTenantWrite
    ) {
        return Ok(());
    }
    start_locked_writer(db, harness, alice, writer)
        .await?
        .await??;
    assert_commits(
        &harness.take_records(),
        &expected_writer_commits(alice, writer),
    );
    Ok(())
}

async fn run_concurrent_delete_starts() -> Result<()> {
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let org_a = past_org_id(1);
        harness.create_org(org_a, "org-a").await?;
        harness.apply_users(org_a, "org-a", &["alice"]).await?;
        let alice = subject(&harness, "alice", &[org_a]).await?;
        harness.take_records();
        let (first, second) = tokio::join!(
            delete_account(&harness.state, alice.account),
            delete_account(&harness.state, alice.account),
        );
        first?;
        second?;
        let commits = harness.take_records();
        assert_eq!(commits.len(), 2);
        let expected = delete_account_record(alice.account);
        assert!(
            commit_fields(&commits) == commit_fields(&[vec![expected.clone()], vec![]])
                || commit_fields(&commits) == commit_fields(&[vec![], vec![expected]]),
            "expected one DeleteAccount commit and one empty commit: {commits:?}"
        );
        Ok(())
    })
    .await
}

fn expected_writer_commits(
    alice: &Subject,
    writer: LockedWriter,
) -> Vec<Vec<OperationWriteRecord>> {
    match writer {
        LockedWriter::ChangeProfile => vec![vec![
            tenant_record(alice.personal),
            profile_record(alice.account),
        ]],
        LockedWriter::JobTenantWrite => vec![
            vec![person_record(alice.persons[0].0, alice.persons[0].1)],
            vec![person_record(alice.persons[1].0, alice.persons[1].1)],
            vec![],
        ],
        LockedWriter::DeleteStart => vec![vec![delete_account_record(alice.account)]],
        LockedWriter::DeletionOrgWrite => vec![
            vec![remove_person_record(alice.persons[0].0, alice.persons[0].1)],
            vec![delete_tenant_record(alice.personal)],
            vec![],
            vec![delete_account_record(alice.account)],
            vec![],
        ],
        LockedWriter::DeletionPersonalWrite | LockedWriter::DeletionFinalWrite => vec![
            vec![delete_tenant_record(alice.personal)],
            vec![],
            vec![delete_account_record(alice.account)],
            vec![],
        ],
    }
}

async fn wait_for_commit_count(records: &Records, expected: usize) -> Result<()> {
    until(LONG_WAIT, async || {
        let len = records
            .lock()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .len();
        Ok((len >= expected).then_some(()))
    })
    .await
}

#[tokio::test]
async fn change_profile_refuses_invalid_name() -> Result<()> {
    with_database(async |db| {
        let (harness, org_a, bob) = setup_bob_in_org(db, &["bob"]).await?;
        harness.take_records();
        for (name, form_error) in [("Bob\0Park".to_owned(), true), ("b".repeat(101), false)] {
            let err = change_profile(
                &harness.state,
                bob.account,
                ProfileChange::builder().name(name).build(),
            )
            .await
            .expect_err("invalid name must be refused");
            assert!(
                if form_error {
                    matches!(err, ProfileError::Person(PersonError::InvalidName))
                } else {
                    matches!(
                        err,
                        ProfileError::Person(PersonError::NameTooLong(lorebay_core::OverLimit {
                            actual: 101,
                            limit: 100
                        }))
                    )
                },
                "{err:?}"
            );
            assert!(harness.take_records().is_empty());
        }
        assert_bob_unchanged(&harness, &bob, org_a).await
    })
    .await
}

#[tokio::test]
async fn users_file_apply_adds_person_with_current_profile_when_rename_is_in_flight() -> Result<()>
{
    with_database(async |db| {
        let harness = rename_harness(db).await?;
        let (org_b1, org_b2, org_a, org_c) = (
            past_org_id(1),
            past_org_id(2),
            past_org_id(3),
            past_org_id(4),
        );
        for (id, slug) in [
            (org_b1, "org-b1"),
            (org_b2, "org-b2"),
            (org_a, "org-a"),
            (org_c, "org-c"),
        ] {
            harness.create_org(id, slug).await?;
        }
        harness.apply_users(org_a, "org-a", &["alice"]).await?;
        let mut alice = subject(&harness, "alice", &[org_a]).await?;
        assert!(org_b1 < org_b2 && org_b2 < org_a && org_a < org_c && org_c < alice.personal);
        harness.take_records();

        verify_window_one_join(db, &harness, &mut alice, org_b1).await?;
        verify_window_two_join(db, &harness, &mut alice, org_b2).await?;
        verify_join_profile_lock_fence(db, &harness, &alice, org_c).await
    })
    .await
}

async fn verify_window_one_join(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &mut Subject,
    org_b1: Uuid,
) -> Result<()> {
    change_profile(
        &harness.state,
        alice.account,
        ProfileChange::builder()
            .name("Alice Two".to_owned())
            .username(TenantSlug::try_from("alice-2".to_owned())?)
            .build(),
    )
    .await?;
    harness.take_records();

    let aborted = harness.hold.arm(2);
    let runner = harness.start_job(db).await?;
    harness.hold.wait_entered().await?;
    drop(runner);
    let _ = aborted.await;

    let [(org_a, alice_a), (personal, personal_p)] = alice.persons.as_slice() else {
        anyhow::bail!("expected 2 alice persons");
    };
    assert_commits(
        &harness.take_records(),
        &[vec![person_record(*org_a, *alice_a)]],
    );

    harness.apply_users(org_b1, "org-b1", &["alice"]).await?;
    let b1_person = assert_single_added_person(harness, org_b1, ("alice-2", "Alice Two")).await?;
    let a_person = read_person(harness, *org_a, *alice_a)
        .await?
        .context("missing alice in org A")?;
    assert_eq!(
        (a_person.username.as_str(), a_person.name.as_str()),
        ("alice-2", "Alice Two")
    );
    let p_person = read_person(harness, *personal, *personal_p)
        .await?
        .context("missing alice in personal")?;
    assert_eq!(
        (p_person.username.as_str(), p_person.name.as_str()),
        ("alice", "alice")
    );

    let runner = harness.start_job(db).await?;
    wait_for_people_and_commits(harness, alice, ("alice-2", "Alice Two"), 2, LONG_WAIT).await?;
    runner.stop().await;
    assert_commits(
        &harness.take_records(),
        &[vec![person_record(*personal, *personal_p)], vec![]],
    );
    let b1_after = read_person(harness, org_b1, b1_person)
        .await?
        .context("missing alice in org B1 after job")?;
    assert_eq!(
        (b1_after.username.as_str(), b1_after.name.as_str()),
        ("alice-2", "Alice Two")
    );
    alice.persons.insert(0, (org_b1, b1_person));
    Ok(())
}

async fn verify_window_two_join(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &mut Subject,
    org_b2: Uuid,
) -> Result<()> {
    change_profile(
        &harness.state,
        alice.account,
        ProfileChange::builder()
            .name("Alice Three".to_owned())
            .username(TenantSlug::try_from("alice-3".to_owned())?)
            .build(),
    )
    .await?;
    harness.take_records();

    let aborted = harness.hold.arm(4);
    let runner = harness.start_job(db).await?;
    harness.hold.wait_entered().await?;
    drop(runner);
    let _ = aborted.await;

    let prior: Vec<_> = alice
        .persons
        .iter()
        .map(|&(tenant, person)| vec![person_record(tenant, person)])
        .collect();
    assert_commits(&harness.take_records(), &prior);

    harness.apply_users(org_b2, "org-b2", &["alice"]).await?;
    let b2_person = assert_single_added_person(harness, org_b2, ("alice-3", "Alice Three")).await?;

    let runner = harness.start_job(db).await?;
    until(LONG_WAIT, async || {
        Ok((harness.snapshot_records().len() == 1).then_some(()))
    })
    .await?;
    runner.stop().await;
    assert_commits(&harness.take_records(), &[vec![]]);

    alice.persons.insert(1, (org_b2, b2_person));
    assert!(people_match(&harness.state, alice, "alice-3", "Alice Three").await?);
    Ok(())
}

async fn verify_join_profile_lock_fence(
    db: &TestDatabase,
    harness: &AuthHarness,
    alice: &Subject,
    org_c: Uuid,
) -> Result<()> {
    let Some(observer) = &db.observer else {
        return Ok(());
    };
    let held = hold_row(
        observer,
        "account",
        ("id", alice.account),
        LockType::NoKeyUpdate,
    )
    .await?;
    let join_harness = harness.clone();
    let join = spawn(async move { join_harness.apply_users(org_c, "org-c", &["alice"]).await });
    wait_for_database_lock_waiters(db.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account\"")
            && !waiting[0].contains("account_change")
            && !waiting[0].contains("account_person")
            && waiting[0].contains("FOR NO KEY UPDATE")
    })
    .await?;
    assert!(!join.is_finished());
    held.rollback().await?;
    join.await??;

    let _c_person = assert_single_added_person(harness, org_c, ("alice-3", "Alice Three")).await?;
    assert!(people_match(&harness.state, alice, "alice-3", "Alice Three").await?);
    Ok(())
}

async fn assert_single_added_person(
    harness: &AuthHarness,
    org: Uuid,
    expected: (&str, &str),
) -> Result<Uuid> {
    let people = harness.people_in(&org.to_string()).await?;
    assert_eq!(
        people.len(),
        1,
        "unexpected people in org {org}: {people:?}"
    );
    let person_id = Uuid::parse_str(&people[0].id)?;
    assert_commits(
        &harness.take_records(),
        &[vec![expected_record(
            WriteOperation::AddPerson,
            WriteScope::Tenant(org.to_string()),
            "person",
            person_id,
        )]],
    );
    let found = read_person(harness, org, person_id)
        .await?
        .context("missing joined person")?;
    assert_eq!((found.username.as_str(), found.name.as_str()), expected);
    Ok(person_id)
}

async fn setup_bob_in_org(
    db: &TestDatabase,
    users: &[&str],
) -> Result<(AuthHarness, Uuid, Subject)> {
    let harness = rename_harness(db).await?;
    let org_a = past_org_id(1);
    harness.create_org(org_a, "org-a").await?;
    harness.apply_users(org_a, "org-a", users).await?;
    let bob = subject(&harness, "bob", &[org_a]).await?;
    Ok((harness, org_a, bob))
}

async fn assert_bob_unchanged(harness: &AuthHarness, bob: &Subject, org_a: Uuid) -> Result<()> {
    assert_eq!(personal_slug(harness, bob.personal).await?, "bob");
    let bob_a = read_person(harness, org_a, bob.persons[0].1)
        .await?
        .context("missing bob")?;
    assert_eq!(
        (bob_a.username.as_str(), bob_a.name.as_str()),
        ("bob", "bob")
    );
    Ok(())
}

async fn setup_alice_two_orgs(db: &TestDatabase) -> Result<(AuthHarness, Subject, Uuid, Uuid)> {
    let harness = rename_harness(db).await?;
    let (org_a, org_b) = (past_org_id(1), past_org_id(2));
    harness.create_org(org_a, "org-a").await?;
    harness.create_org(org_b, "org-b").await?;
    harness.apply_users(org_a, "org-a", &["alice"]).await?;
    harness.apply_users(org_b, "org-b", &["alice"]).await?;
    let alice = subject(&harness, "alice", &[org_a, org_b]).await?;
    harness.take_records();
    Ok((harness, alice, org_a, org_b))
}

async fn subject(harness: &AuthHarness, username: &str, orgs: &[Uuid]) -> Result<Subject> {
    let personal = Uuid::parse_str(&harness.personal_tenant(username).await?.id)?;
    let account = harness.account_id_from_records(&personal.to_string())?;
    let mut persons = Vec::with_capacity(orgs.len() + 1);
    for &org in orgs {
        persons.push((org, person_id_in(harness, org, username).await?));
    }
    persons.push((personal, person_id_in(harness, personal, username).await?));
    Ok(Subject::builder()
        .account(account)
        .personal(personal)
        .persons(persons)
        .build())
}

async fn read_person(harness: &AuthHarness, tenant: Uuid, person: Uuid) -> Result<Option<Person>> {
    read_person_on(&harness.state, tenant, person).await
}

async fn read_person_on(state: &AuthState, tenant: Uuid, person: Uuid) -> Result<Option<Person>> {
    let tx = state.database.connection().begin().await?;
    let found = person_by_id(&tx, &tenant.to_string(), &person.to_string()).await?;
    tx.commit().await?;
    Ok(found)
}

async fn personal_slug(harness: &AuthHarness, tenant: Uuid) -> Result<String> {
    let tx = harness.state.database.connection().begin().await?;
    let id = tenant.to_string();
    let slug = tenants_by_id(&tx, from_ref(&id))
        .await?
        .remove(&id)
        .context("missing personal tenant")?
        .slug;
    tx.commit().await?;
    Ok(slug)
}

async fn wait_for_people_and_commits(
    harness: &AuthHarness,
    subject: &Subject,
    expected: (&str, &str),
    min_commits: usize,
    wait: Duration,
) -> Result<()> {
    wait_for_people_and_commits_on(
        &harness.state,
        &harness.records,
        subject,
        expected,
        (min_commits, wait),
    )
    .await
}

async fn wait_for_people_and_commits_on(
    state: &AuthState,
    records: &Records,
    subject: &Subject,
    (expected_username, expected_name): (&str, &str),
    (min_commits, wait): (usize, Duration),
) -> Result<()> {
    until(wait, async || {
        let len = records
            .lock()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .len();
        Ok((len >= min_commits
            && people_match(state, subject, expected_username, expected_name).await?)
            .then_some(()))
    })
    .await
}

async fn people_match(
    state: &AuthState,
    subject: &Subject,
    expected_username: &str,
    expected_name: &str,
) -> Result<bool> {
    for &(tenant, person) in &subject.persons {
        let Some(found) = read_person_on(state, tenant, person).await? else {
            return Ok(false);
        };
        if found.username != expected_username || found.name != expected_name {
            return Ok(false);
        }
    }
    Ok(true)
}

fn profile_record(account: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::ChangeProfile,
        WriteScope::Account(account.to_string()),
        "account",
        account,
    )
}

fn tenant_record(personal: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::ChangeTenant,
        WriteScope::Tenant(personal.to_string()),
        "tenant",
        personal,
    )
}

fn person_record(tenant: Uuid, person: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::ChangePerson,
        WriteScope::Tenant(tenant.to_string()),
        "person",
        person,
    )
}

fn expected_propagation_commits(
    subject: &Subject,
    first_commit: Vec<OperationWriteRecord>,
) -> Vec<Vec<OperationWriteRecord>> {
    let mut commits = Vec::with_capacity(subject.persons.len() + 2);
    commits.push(first_commit);
    for &(tenant, person) in &subject.persons {
        commits.push(vec![person_record(tenant, person)]);
    }
    commits.push(vec![]);
    commits
}

#[tokio::test]
async fn change_profile_refuses_username_change_when_store_has_no_feature() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (state, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice = subject(&harness, "alice", &[org]).await?;
        let unconfirmed = open_sign_up(&harness)
            .ensure_account(outside_alice())
            .await?;
        harness.take_records();
        let chosen = TenantSlug::try_from("chosen".to_owned())?;
        let change = ProfileChange::builder().username(chosen).build();
        let refused = change_profile(&state, unconfirmed, change).await;
        assert!(
            matches!(refused, Err(ProfileError::UsernameFixed)),
            "{refused:?}"
        );
        let result = change_profile(
            &state,
            alice.account,
            ProfileChange::builder()
                .name("Unchanged".to_owned())
                .username(TenantSlug::try_from("renamed".to_owned())?)
                .build(),
        )
        .await;
        assert!(
            matches!(result, Err(ProfileError::UsernameFixed)),
            "{result:?}"
        );
        assert!(harness.take_records().is_empty());
        assert_eq!(harness.personal_tenant("alice").await?.slug, "alice");
        Ok(())
    })
    .await
}

pub(super) async fn rename_harness(db: &TestDatabase) -> Result<AuthHarness> {
    AuthHarness::open_with(
        db,
        None,
        default_bases()?,
        Some(Arc::new(identity_fixture::FakeHostedStore::new(
            "http://127.0.0.1:1".to_owned(),
        ))),
        None,
    )
    .await
}
