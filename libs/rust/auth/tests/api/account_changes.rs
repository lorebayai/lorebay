use super::helpers::default_bases;
use std::slice::from_ref;
use std::sync::Arc;
lorebay_testkit::identity_fixture!();
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{AuthState, ProfileChange, ProfileError, change_profile};
use lorebay_core::{
    OperationWriteRecord, Person, PersonError, TenantError, TenantSlug, WriteOperation, WriteScope,
    person_by_id, tenants_by_id,
};
use sea_orm::TransactionTrait;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_events::{open_sign_up, outside_alice};
use super::helpers::{
    AuthHarness, Records, TestDatabase, assert_commits, expected_record, past_org_id, person_id_in,
    until, with_database,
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
