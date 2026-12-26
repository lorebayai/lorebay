use std::cell::RefCell;
use std::collections::HashSet;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::Utc;
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, TryFutureExt};
use lorebay_auth::{
    AccountInbound, AddOrgPersonError, AuthState, ChangedOrgPerson, CheckedOrgPerson, CreatedOrg,
    InviteOrgPersonError, NewOrg, NewSetupLink, OrgPersonChange, OrgPersonError,
    OrgPersonInvitation, OrgPersonTarget, PersonCaller, ProfileChange, SetupLinkGiven,
    VerifiedCaller, WEB_API_SURFACE, caller_resolver, change_org_person_checked_in,
    change_org_person_in, change_profile, create_org, create_setup_link, delete_account,
    invite_org_person, org_member_by_address_in, org_members_in, org_role_in,
    previous_account_addresses_in,
};
use lorebay_core::OrgRole::{Admin, Member};
use lorebay_core::RoleChange::{Changed, Unchanged};
use lorebay_core::WriteOperation::{ChangePerson, ChangePersonGrants};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, AuditNamesRequest, CallContext, Caller, CallerError,
    CallerPolicy, Entitlements, Event, Namespace, OrgRole, Person, PersonError, PersonGrantChanges,
    PersonIdentities, Refusal, RefusalKind, RoleChange, TenantDetails, TenantError, TenantKind,
    Write, WriteAsk, WriteOperation, WriteSubject, change_person_grants, person_by_id,
    read_audit_names, read_namespace, remove_person,
};
use lorebay_database::begin_read;
use lorebay_problem::ExitCodes;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction, SqlErr};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::sleep;
use tokio::{select, try_join};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::{PeopleEntitlements, org_person_identity, seed_org_goal};
use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request, auth_request_with_headers,
    create_browser_session, person_id_in, response_json, token, wait_for_database_lock_waiters,
    wait_for_events, with_database,
};
use super::org_creation::{TestHostRows, create_host_rows, host_row_count};
use super::tokens::token_caller;

const RIVAL_WAITS: Duration = Duration::from_millis(100);
const ROLE_PEOPLE: &[&str] = &["alice", "bob", "charlie"];

struct FreshRemovalPolicy;

impl CallerPolicy for FreshRemovalPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        CallerPolicy::allow(&AllowAll, transaction, call)
    }

    fn removal_needs_fresh_sign_in<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _person_id: &'a str,
    ) -> BoxFuture<'a, Result<bool>> {
        async { Ok(true) }.boxed()
    }
}

#[tokio::test]
async fn org_person_removal_refuses_ownerless_goal() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::new(db).await?;
        let (state, caller, _) = seed_org_goal(&h).await?;
        let state = h.with_policy(&state, Arc::new(FreshRemovalPolicy))?;
        let session = create_browser_session(&state, "alice").await?;
        let key = Uuid::now_v7().to_string();
        h.take_records();
        let response = auth_request_with_headers(
            &state,
            (
                Method::DELETE,
                &format!("/namespaces/goal-org/people/{}", caller.person_id()),
            ),
            json!({"confirm": true}),
            Some(token(&session)?),
            &[("Idempotency-Key", &key)],
        )
        .await?;
        let problem = response_json(response, StatusCode::CONFLICT).await?;
        assert_eq!(problem["code"], "goal.owner_required");
        assert_eq!(problem["exit_code"], 1);
        assert!(h.take_records().is_empty());
        assert!(
            person_by_id(
                state.database.connection(),
                &caller.tenant_id,
                caller.person_id()
            )
            .await?
            .context("person")?
            .removed_at
            .is_none()
        );
        Ok(())
    })
    .await
}

async fn delete_person_keyed(
    state: &AuthState,
    path: &str,
    bearer: &str,
    key: &str,
) -> Result<Response> {
    auth_request_with_headers(
        state,
        (Method::DELETE, path),
        json!({"confirm": true}),
        Some(bearer),
        &[("Idempotency-Key", key)],
    )
    .await
}

async fn assert_removal_fresh_refusal(
    state: &AuthState,
    path: &str,
    bearer: &str,
    key: &str,
) -> Result<String> {
    let stale = delete_person_keyed(state, path, bearer, key).await?;
    let refused = response_json(stale, StatusCode::FORBIDDEN).await?;
    assert_eq!(refused["code"], "session.fresh_sign_in_required");
    Ok(refused["challenge"]
        .as_str()
        .context("missing challenge")?
        .to_owned())
}

async fn assert_bob_removed(
    state: &AuthState,
    tenant_id: &str,
    bob_id: &str,
    removed: bool,
) -> Result<()> {
    let person = person_by_id(state.database.connection(), tenant_id, bob_id)
        .await?
        .context("bob")?;
    assert_eq!(person.removed_at.is_some(), removed);
    Ok(())
}

async fn assert_keyless_removal_refused(state: &AuthState, path: &str, bearer: &str) -> Result<()> {
    let keyless = auth_request(
        state,
        Method::DELETE,
        path,
        json!({"confirm": true}),
        Some(bearer),
    )
    .await?;
    let missing = response_json(keyless, StatusCode::UNPROCESSABLE_ENTITY).await?;
    assert_eq!(missing["code"], "validation.failed");
    assert_eq!(missing["errors"][0]["field"], "Idempotency-Key");
    Ok(())
}

#[tokio::test]
async fn remove_person_asks_fresh_sign_in_when_policy_requires_one() -> Result<()> {
    with_database(async |db| {
        let (h, configured, org, _) = fixture(db, &["alice", "bob"]).await?;
        let state = h.with_policy(&configured, Arc::new(FreshRemovalPolicy))?;
        let bob = person_id_in(&h, Uuid::parse_str(&org.tenant.id)?, "bob").await?;
        let (path, bob_id) = (format!("/namespaces/first/people/{bob}"), bob.to_string());
        let alice = create_browser_session(&state, "alice").await?;
        let alice_token = token(&alice)?;
        let bob_session = create_browser_session(&state, "bob").await?;

        assert_keyless_removal_refused(&state, &path, alice_token).await?;
        let key = Uuid::now_v7().to_string();
        let challenge = assert_removal_fresh_refusal(&state, &path, alice_token, &key).await?;
        assert_bob_removed(&state, &org.tenant.id, &bob_id, false).await?;
        let leave_key = Uuid::now_v7().to_string();
        let _ =
            assert_removal_fresh_refusal(&state, &path, token(&bob_session)?, &leave_key).await?;

        let fresh = auth_json(
            &state,
            (Method::POST, "/me/sessions"),
            json!({"method":"password","login":"alice","password":"test-password","fresh_challenge":challenge}),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let fresh_token = token(&fresh)?;
        let other_key = Uuid::now_v7().to_string();
        let _ = assert_removal_fresh_refusal(&state, &path, fresh_token, &other_key).await?;

        for bearer in [fresh_token, alice_token] {
            let done = delete_person_keyed(&state, &path, bearer, &key).await?;
            assert_eq!(done.headers()["Lorebay-Namespace-Id"], org.tenant.id);
            assert_eq!(done.headers()["Lorebay-Person-Id"], bob_id);
            assert_eq!(response_json(done, StatusCode::OK).await?, json!({"outcome": "done"}));
        }
        assert_bob_removed(&state, &org.tenant.id, &bob_id, true).await?;
        Ok(())
    })
    .await
}

async fn fresh_alice_session(state: &AuthState, challenge: &str) -> Result<Value> {
    auth_json(
        state,
        (Method::POST, "/me/sessions"),
        json!({"method":"password","login":"alice","password":"test-password","fresh_challenge":challenge}),
        None,
        StatusCode::CREATED,
    )
    .await
}

async fn delete_person_at(
    state: &AuthState,
    path: &str,
    bearer: &str,
    added_at: &str,
) -> Result<Response> {
    let key = Uuid::now_v7().to_string();
    auth_request_with_headers(
        state,
        (Method::DELETE, path),
        json!({"confirm": true, "added_at": added_at}),
        Some(bearer),
        &[("Idempotency-Key", &key)],
    )
    .await
}

#[tokio::test]
async fn remove_person_refuses_when_added_at_does_not_match() -> Result<()> {
    with_database(async |db| {
        let (h, configured, org, _) = fixture(db, &["alice", "bob"]).await?;
        let state = h.with_policy(&configured, Arc::new(FreshRemovalPolicy))?;
        let bob = person_id_in(&h, Uuid::parse_str(&org.tenant.id)?, "bob").await?;
        let (path, bob_id) = (format!("/namespaces/first/people/{bob}"), bob.to_string());
        let alice = create_browser_session(&state, "alice").await?;
        let alice_token = token(&alice)?;
        let list = auth_json(
            &state,
            (
                Method::GET,
                &format!("/namespaces/first/people?person_id={bob_id}"),
            ),
            Value::Null,
            Some(alice_token),
            StatusCode::OK,
        )
        .await?;
        let added_at = list["items"][0]["added_at"]
            .as_str()
            .context("missing added_at")?;

        let wrong =
            delete_person_at(&state, &path, alice_token, "2020-01-01T00:00:00.000Z").await?;
        assert_eq!(
            response_json(wrong, StatusCode::CONFLICT).await?["code"],
            "person.membership_changed"
        );
        assert_bob_removed(&state, &org.tenant.id, &bob_id, false).await?;

        let match_key = Uuid::now_v7().to_string();
        let matching = auth_request_with_headers(
            &state,
            (Method::DELETE, &path),
            json!({"confirm": true, "added_at": added_at}),
            Some(alice_token),
            &[("Idempotency-Key", &match_key)],
        )
        .await?;
        let refused = response_json(matching, StatusCode::FORBIDDEN).await?;
        assert_eq!(refused["code"], "session.fresh_sign_in_required");
        let challenge = refused["challenge"].as_str().context("missing challenge")?;
        let fresh = fresh_alice_session(&state, challenge).await?;
        let _ = assert_removal_fresh_refusal(&state, &path, token(&fresh)?, &match_key).await?;
        assert_bob_removed(&state, &org.tenant.id, &bob_id, false).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_read_returns_none_for_removed_person() -> Result<()> {
    with_database(async |db| {
        let (harness, configured, org, other) = fixture(db, &["alice", "bob"]).await?;
        let state = &configured;
        let (tenant, person) = (&org.tenant.id, &org.person.id);
        let tx = state.database.begin_write().await?;
        let people = [person.as_str(), other.person.id.as_str()];
        let identities = mention_identities(&harness, &tx, tenant, people).await?;
        assert_eq!(identities.len(), 1);
        assert_eq!(
            identities[&Uuid::parse_str(person)?].1,
            Some(OrgRole::Admin)
        );
        let role = org_role_in(&tx, tenant, person).await?;
        assert_eq!((role.role, role.active), (Some(OrgRole::Admin), true));
        for person in [&other.person.id, "invalid"] {
            let role = org_role_in(&tx, tenant, person).await?;
            assert_eq!((role.role, role.active), (None, false));
        }
        let outcome = state
            .library
            .run_write_in_transaction(&tx, async |write| {
                remove_person(write, tenant, person).await
            })
            .await?;
        let connection: DatabaseExecutor<'_> = (&tx).into();
        let role = org_role_in(&connection, tenant, person).await?;
        assert_eq!((role.role, role.active), (None, false));
        assert!(
            mention_identities(&harness, &tx, tenant, people)
                .await?
                .is_empty()
        );
        let members = org_members_in(&connection, tenant).await?;
        assert_eq!(members.len(), 1);
        assert_ne!(members[0].person_id, *person);
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        let read = begin_read(state.database.connection()).await?;
        let role = org_role_in(&read, tenant, person).await?;
        assert_eq!((role.role, role.active), (None, false));
        let other_members = org_members_in(&read, &other.tenant.id).await?;
        assert!(other_members.iter().any(
            |member| member.person_id == other.person.id && member.role == Some(OrgRole::Admin)
        ));
        read.commit().await?;
        harness
            .delete_org(Uuid::parse_str(&other.tenant.id)?)
            .await?;
        assert!(matches!(
            org_members_in(state.database.connection(), &other.tenant.id).await,
            Err(TenantError::NotFound)
        ));
        Ok(())
    })
    .await
}

async fn mention_identities(
    harness: &AuthHarness,
    tx: &DatabaseTransaction,
    tenant: &str,
    people: [&str; 2],
) -> Result<PersonIdentities> {
    let [member, other] = people.map(Uuid::parse_str);
    caller_resolver(&harness.parts, WEB_API_SURFACE)?
        .person_identities_in_transaction(tx, Uuid::parse_str(tenant)?, &[member?, other?])
        .await
}

#[tokio::test]
async fn member_read_returns_address_and_deleting_state_for_tenant_alone() -> Result<()> {
    with_database(async |db| {
        let (harness, configured, org, other) = fixture(db, &["alice", "bob"]).await?;
        let state = &configured;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        assign_first_verified_email(state, account).await?;
        let bob = harness.personal_tenant("bob").await?;
        change_profile(
            state,
            harness.account_id_from_records(&bob.id)?,
            ProfileChange::builder().name("Bobby".to_owned()).build(),
        )
        .await?;
        let personal = harness.people_in(&alice.id).await?.remove(0);
        let read = begin_read(state.database.connection()).await?;
        let role = org_role_in(&read, &alice.id, &personal.id).await?;
        assert_eq!((role.role, role.active), (None, true));
        read.commit().await?;
        let mut expected = harness
            .people_in(&org.tenant.id)
            .await?
            .into_iter()
            .map(|person| person.id)
            .collect::<Vec<_>>();
        expected.sort();
        delete_account(state, account).await?;
        let read = begin_read(state.database.connection()).await?;
        let connection: DatabaseExecutor<'_> = (&read).into();
        let members = org_members_in(&connection, &org.tenant.id).await?;
        assert_eq!(
            members
                .iter()
                .map(|member| member.person_id.clone())
                .collect::<Vec<_>>(),
            expected
        );
        for member in members {
            let alice = member.person_id == org.person.id;
            assert_eq!(
                member.role,
                Some(if alice {
                    OrgRole::Admin
                } else {
                    OrgRole::Member
                })
            );
            assert_eq!(member.deleting, alice);
            assert_eq!(
                member.verified_address.as_deref(),
                alice.then_some("alice@example.com")
            );
            assert_ne!(member.person_id, other.person.id);
        }
        read.commit().await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_member_by_address_finds_verified_address_in_mixed_case() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, _) = fixture(db, &["alice", "bob"]).await?;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        assign_first_verified_email(&state, account).await?;
        delete_account(&state, account).await?;

        let read = begin_read(state.database.connection()).await?;
        let member = org_member_by_address_in(&read, &state, &org.tenant.id, "ALIce@example.com")
            .await?
            .context("verified member")?;
        assert_eq!(member.person_id, org.person.id);
        assert_eq!(member.role, Some(OrgRole::Admin));
        assert_eq!(
            member.verified_address.as_deref(),
            Some("alice@example.com")
        );
        assert!(member.deleting);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_member_by_address_hides_members_in_other_organizations() -> Result<()> {
    with_database(async |db| {
        let (harness, state, _, other) = fixture(db, &["alice", "bob"]).await?;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        assign_first_verified_email(&state, account).await?;

        let read = begin_read(state.database.connection()).await?;
        let member =
            org_member_by_address_in(&read, &state, &other.tenant.id, "alice@example.com").await?;
        assert!(member.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn read_audit_names_marks_person_former_until_added_back() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, ROLE_PEOPLE).await?;
        let request = AuditNamesRequest {
            tenant_id: Uuid::parse_str(&f.org.id)?,
            person_ids: &[f.target],
            ..AuditNamesRequest::default()
        };
        let former = async || {
            read_audit_names(f.state.database.connection(), &request)
                .await
                .map(|names| names.former)
        };
        f.request(Method::DELETE, json!({"confirm":true}), StatusCode::OK)
            .await?;
        assert_eq!(former().await?, HashSet::from([f.target]));
        f.h.apply_users(request.tenant_id, &f.org.slug, ROLE_PEOPLE)
            .await?;
        assert!(former().await?.is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn list_people_returns_grants_when_caller_is_admin() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, ROLE_PEOPLE).await?;
        let (tenant, kind) = (&f.org.id, TenantKind::Org);
        let charlie = person_id_in(&f.h, Uuid::parse_str(tenant)?, "charlie").await?;
        let first = PersonGrantChanges::new(Some(Some("first".to_owned())))?.reach(Some(true));
        f.state
            .library
            .run_write(async |write| {
                change_person_grants(write, tenant, kind, &charlie.to_string(), first).await
            })
            .await?;
        assert_eq!(
            f.listed_grants(&f.bearer).await?,
            json!([
                {"username":"alice","reach":false,"takes_ownerless":null},
                {"username":"bob","reach":false,"takes_ownerless":null},
                {"username":"charlie","reach":true,"takes_ownerless":"first"},
            ])
        );
        let member = create_browser_session(&f.state, "charlie").await?;
        assert_eq!(
            f.listed_grants(token(&member)?).await?,
            json!([{"username":"alice"}, {"username":"bob"}, {"username":"charlie"}])
        );
        Ok(())
    })
    .await
}

async fn fixture(
    db: &TestDatabase,
    people: &[&str],
) -> Result<(AuthHarness, AuthState, CreatedOrg, CreatedOrg)> {
    let harness = AuthHarness::with_people(db, people).await?;
    let org = make_org(&harness, "alice", "first").await?;
    let other = make_org(&harness, "bob", "second").await?;
    let (state, _) = harness
        .apply_org(Uuid::parse_str(&org.tenant.id)?, "first", people)
        .await?;
    Ok((harness, state, org, other))
}

pub(super) async fn make_org(
    harness: &AuthHarness,
    username: &str,
    slug: &str,
) -> Result<CreatedOrg> {
    let personal = harness.personal_tenant(username).await?;
    Ok(create_org(
        &harness.state,
        NewOrg {
            creator: harness.account_id_from_records(&personal.id)?,
            channel: ActorChannel::WebApi,
            details: TenantDetails::new(slug.to_owned(), slug.to_owned().try_into()?)?,
            first_space: None,
        },
    )
    .await?)
}

async fn member_link(harness: &AuthHarness, tenant_id: &str) -> Result<SetupLinkGiven> {
    let offer = NewSetupLink::builder()
        .tenant_id(Uuid::parse_str(tenant_id)?)
        .role(Member)
        .build();
    Ok(create_setup_link(&harness.state, offer).await?)
}

async fn assign_first_verified_email(state: &AuthState, account: Uuid) -> Result<()> {
    AccountInbound::new(state.clone())
        .change_account_email(account, "alice@example.com", Utc::now())
        .await?;
    let changes = wait_for_events(state.database.connection(), 1, |event| {
        event.kind == "account.email_changed" && event.account_id == Some(account)
    })
    .await?;
    assert_eq!(
        json!(changes[0].metadata),
        json!({"had_previous_address": false})
    );
    assert!(
        previous_account_addresses_in(state.database.connection(), &[changes[0].id])
            .await?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn org_role_change_records_person_changed_with_roles_before_and_after() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, &["alice", "bob"]).await?;
        let both = [ChangePerson, ChangePersonGrants];
        f.joint_write([None, Some("first")], (Member, "bob", 0), &both)
            .await?;
        f.joint_write([Some("first"), None], (Admin, "Changed", 1), &both[1..])
            .await?;
        let events = f.assert_state(Some(Admin), "Changed", 1).await?;
        let event = &events[0];
        assert_eq!(event.tenant_id, Some(Uuid::parse_str(&f.org.id)?));
        assert_eq!(event.refs.record.as_ref().unwrap().id, f.target);
        assert_eq!(
            json!(event.metadata),
            json!({"before":{"role":"member"},"after":{"role":"admin"}})
        );
        let actor = event.actor.as_ref().unwrap();
        assert_eq!(actor.person_id.to_string(), f.caller.person_id);
        assert_eq!(actor.channel, ActorChannel::Mcp);
        for records in [1, 0] {
            let rename = patch(Some("Rename only"), Some(Admin));
            f.check(rename, async |_| Ok(())).await?;
            assert_eq!(f.checks.take(), [(Admin, Admin)]);
            assert_eq!(f.port.asks().last().unwrap().role, Unchanged);
            assert_eq!(f.h.snapshot_records().last().unwrap().len(), records);
            let events = f.assert_state(Some(Admin), "Rename only", 2).await?;
            assert!(events[1].metadata.is_empty());
        }
        for role in [
            Changed {
                before: Admin,
                after: Member,
            },
            Unchanged,
        ] {
            let body = f
                .request(
                    Method::PATCH,
                    json!({"name":"Renamed","role":"member"}),
                    StatusCode::OK,
                )
                .await?;
            assert_eq!(body["person"]["role"], "member");
            assert_eq!(body["person"]["name"], "Renamed");
            assert_eq!(f.port.asks().last().unwrap().role, role);
        }
        assert!(f.h.snapshot_records().last().unwrap().is_empty());
        f.assert_state(Some(Member), "Renamed", 3).await?;
        let db = f.state.database.connection();
        let grants = wait_for_events(db, 2, |e| e.kind == "person.grants_changed").await?;
        assert_eq!(grants.len(), 2);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_change_rolls_back_when_host_rule_refuses_and_records_no_event() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, Some(RefusalKind::Conflict), &["alice", "bob"]).await?;
        let caller = VerifiedCaller::Person(f.caller.clone()).library_caller();
        let person = f.target.to_string();
        for (name, proposed) in [
            (None, Some(Admin)),
            (Some("Rename"), None),
            (None, Some(Member)),
        ] {
            let read = begin_read(f.state.database.connection()).await?;
            let current = org_role_in(&read, &f.org.id, &person).await?.role.unwrap();
            let ask = WriteAsk {
                operation: WriteOperation::ChangePerson,
                caller: Some(&caller),
                space_id: None,
                subject: Some(WriteSubject::PersonChange {
                    person_id: &person,
                    role: RoleChange::between(current, proposed),
                }),
            };
            let preview = f.port.preview(&(&read).into(), &ask).await?;
            read.commit().await?;
            let error = f.change(patch(name, proposed)).await.unwrap_err();
            assert_eq!(error.code(), "test.people_refused");
            let OrgPersonError::Person(PersonError::Caller(CallerError::Refused(refusal))) = error
            else {
                panic!("expected host refusal")
            };
            assert_eq!(refusal.kind, RefusalKind::Conflict);
            assert_eq!(refusal.sentence, "People change refused by entitlements.");
            assert_eq!(preview.refusal.as_ref(), Some(&refusal));
            let asks = f.port.asks();
            assert_eq!(asks[asks.len() - 2], asks[asks.len() - 1]);
            if proposed == Some(Admin) {
                let body = f
                    .request(Method::PATCH, json!({"role":"admin"}), StatusCode::CONFLICT)
                    .await?;
                assert_eq!(
                    body,
                    serde_json::to_value(
                        CallerError::Refused(refusal)
                            .problem()
                            .document(ExitCodes::Include)
                    )?
                );
            }
        }
        f.check_refusal().await?;
        f.assert_state(Some(Member), "bob", 0).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_change_check_holds_locks_until_commit_when_changes_race() -> Result<()> {
    with_database(async |db| {
        let mut f = RoleFixture::new(db, None, ROLE_PEOPLE).await?;
        f.change(patch(None, Some(Admin))).await?;
        let (tenant, bob) = (Uuid::parse_str(&f.org.id)?, f.target);
        f.bearer = token(&create_browser_session(&f.state, "bob").await?)?.to_owned();
        f.caller = org_person_identity(&f.state, &f.bearer, &f.org.slug).await?;
        for (name, held, changes) in [("alice", Admin, 4), ("charlie", Member, 7)] {
            let role = if held == Admin { Member } else { Admin };
            f.target = person_id_in(&f.h, tenant, name).await?;
            assert_eq!(f.target < bob, name == "alice");
            let back = f.check(patch(None, Some(held)), async |_| Ok(()));
            f.race(db, role, back.err_into()).await?;
            assert_eq!(f.checks.take(), [(held, role), (role, held)]);
            let removal = f.request(Method::DELETE, json!({"confirm":true}), StatusCode::OK);
            f.race(db, role, removal).await?;
            assert_eq!(f.checks.take(), [(held, role)]);
            let events = f.assert_state(None, name, changes).await?;
            let after = &events[changes - 1].metadata["after"];
            assert_eq!(after, &json!({"role": role.as_str()}));
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_accept_names_personal_org_only_to_its_owner() -> Result<()> {
    with_database(async |db| {
        let (_harness, state, ..) = fixture(db, &["alice", "bob"]).await?;
        for (username, status, code) in [
            ("bob", StatusCode::NOT_FOUND, "not_found.generic"),
            ("alice", StatusCode::CONFLICT, "tenant.personal_namespace"),
        ] {
            let session = create_browser_session(&state, username).await?;
            let response = auth_request(
                &state,
                Method::POST,
                "/namespaces/alice/people",
                json!({"setup_link": Uuid::now_v7(), "revision": 1}),
                Some(token(&session)?),
            )
            .await?;
            assert_eq!(response_json(response, status).await?["code"], code);
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_accept_by_org_id_answers_not_found_to_outsider_without_code() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, other) = fixture(db, &["alice", "bob"]).await?;
        let link = member_link(&harness, &other.tenant.id).await?;
        let alice = create_browser_session(&state, "alice").await?;
        let former = person_id_in(&harness, Uuid::parse_str(&org.tenant.id)?, "bob").await?;
        let removal = auth_request(
            &state,
            Method::DELETE,
            &format!("/namespaces/first/people/{former}"),
            json!({"confirm": true}),
            Some(token(&alice)?),
        )
        .await?;
        response_json(removal, StatusCode::OK).await?;
        let bob = create_browser_session(&state, "bob").await?;
        for (session, namespace) in [
            (&alice, other.tenant.id),
            (&alice, Uuid::now_v7().to_string()),
            (&bob, org.tenant.id),
        ] {
            let response = auth_request(
                &state,
                Method::POST,
                &format!("/namespaces/{namespace}/people"),
                json!({"setup_link": link.id, "revision": link.revision}),
                Some(token(session)?),
            )
            .await?;
            let body = response_json(response, StatusCode::NOT_FOUND).await?;
            assert_eq!(body["code"], "not_found.generic");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_accept_answers_by_id_as_by_slug_to_member_or_code_holder() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, other) = fixture(db, &["alice", "bob"]).await?;
        let link = member_link(&harness, &other.tenant.id).await?;
        let personal = harness.personal_tenant("alice").await?;
        let session = create_browser_session(&state, "alice").await?;
        for (namespace, code, expected) in [
            (personal.id, None, "tenant.personal_namespace"),
            (org.tenant.id, None, "setup_link.not_offered"),
            (other.tenant.id, link.code, "setup_link.not_offered"),
        ] {
            let response = auth_request(
                &state,
                Method::POST,
                &format!("/namespaces/{namespace}/people"),
                json!({"setup_link": link.id, "revision": link.revision, "code": code}),
                Some(token(&session)?),
            )
            .await?;
            let body = response_json(response, StatusCode::CONFLICT).await?;
            assert_eq!(body["code"], expected);
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn invite_org_person_answers_another_org_id_like_missing_one() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, other) = fixture(db, &["alice", "bob"]).await?;
        let session = create_browser_session(&state, "alice").await?;
        let caller = token_caller(&state, token(&session)?, &org.tenant.slug).await?;
        let actor = harness.account_id_from_records(&harness.personal_tenant("alice").await?.id)?;
        for namespace in [other.tenant.id, Uuid::now_v7().to_string()] {
            let invitation = OrgPersonInvitation::builder()
                .namespace(namespace)
                .actor_account_id(actor)
                .email("carol@example.com")
                .username("carol")
                .name("Carol")
                .role(Member)
                .caller(caller.clone())
                .build();
            let refused = invite_org_person(
                &state,
                invitation,
                || async { anyhow::bail!("a refused invitation must not call the provider") },
                |_| async { Ok(()) },
            )
            .await;
            assert!(matches!(
                refused,
                Err(InviteOrgPersonError::AddPerson(AddOrgPersonError::Tenant(
                    TenantError::NotFound
                )))
            ));
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_change_returns_personal_namespace_refusal() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, ROLE_PEOPLE).await?;
        let bob = f.boundaries().await?;
        let error = f.refuse(patch(Some(" Bob"), None)).await?;
        assert!(matches!(
            error,
            OrgPersonError::InvalidChange { field: "name", .. }
        ));
        let body = f
            .request(
                Method::PATCH,
                json!({"name":" Bob"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
        assert_eq!(body["code"], error.code());
        assert_eq!(
            body["errors"][0],
            json!({"field":"name","code":"invalid","detail":error.to_string()})
        );
        let tenant = f.h.personal_tenant("alice").await?;
        let mut personal = f.clone();
        personal.caller.tenant_id = tenant.id.clone();
        personal.caller.person_id = f.h.people_in(&tenant.id).await?.remove(0).id;
        personal.caller.org_role = None;
        personal.caller.tenant_kind = TenantKind::Personal;
        personal.org = read_namespace(
            &f.state.library,
            &VerifiedCaller::Person(personal.caller.clone()).library_caller(),
            &tenant.slug,
        )
        .await?;
        personal.target = Uuid::parse_str(&personal.caller.person_id)?;
        for kind in [TenantKind::Personal, TenantKind::Org] {
            personal.caller.tenant_kind = kind;
            personal.org.kind = kind;
            let error = personal.refuse(patch(None, Some(Admin))).await?;
            assert!(matches!(error, OrgPersonError::PersonalNamespaceRole));
            assert_eq!(error.code(), "validation.failed");
        }
        let body = personal
            .request(
                Method::PATCH,
                json!({"role":"admin"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
        assert_eq!(body["code"], "validation.failed");
        assert_eq!(body["errors"][0]["field"], "role");
        assert_eq!(
            body["errors"][0]["detail"],
            "A person's own org has no roles."
        );
        f.deleting_target(&bob).await?;
        Ok(())
    })
    .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RoleFixture {
    h: AuthHarness,
    state: AuthState,
    caller: PersonCaller,
    org: Namespace,
    target: Uuid,
    foreign: Uuid,
    bearer: String,
    port: Arc<PeopleEntitlements>,
    checks: RefCell<Vec<(OrgRole, OrgRole)>>,
}

impl RoleFixture {
    async fn new(db: &TestDatabase, refusal: Option<RefusalKind>, people: &[&str]) -> Result<Self> {
        let (h, configured, org, other) = fixture(db, people).await?;
        let port = Arc::new(PeopleEntitlements::new(refusal));
        let state = h.with_entitlements(&configured, port.clone())?;
        let session = create_browser_session(&state, "alice").await?;
        let bearer = token(&session)?.to_owned();
        let mut caller = org_person_identity(&state, &bearer, &org.tenant.slug).await?;
        caller.channel = Some(ActorChannel::Mcp);
        let namespace = read_namespace(
            &state.library,
            &VerifiedCaller::Person(caller.clone()).library_caller(),
            &org.tenant.slug,
        )
        .await?;
        let target = person_id_in(&h, Uuid::parse_str(&namespace.id)?, "bob").await?;
        create_host_rows(&state).await?;
        Ok(Self {
            h,
            state,
            caller,
            org: namespace,
            target,
            foreign: Uuid::parse_str(&other.person.id)?,
            bearer,
            port,
            checks: RefCell::default(),
        })
    }

    async fn joint_write(
        &self,
        [stored, grant]: [Option<&str>; 2],
        (role, name, events): (OrgRole, &str, usize),
        operations: &[WriteOperation],
    ) -> Result<()> {
        let state = &self.state;
        let rows = host_row_count(state).await?;
        for fails in [true, false] {
            let (key, id, tenant) = (Uuid::now_v7(), self.target.to_string(), &self.org.id);
            let grants = PersonGrantChanges::new(Some(grant.map(str::to_owned)))?;
            let tx = self.state.database.begin_write().await?;
            let change = patch(Some("Changed"), Some(Admin));
            let result = state
                .library
                .run_write_in_transaction(&tx, async |write| {
                    let changed = self
                        .change_in(write, change, async |tx| insert_host_row(tx, key).await)
                        .await
                        .context("role change")?;
                    change_person_grants(write, tenant, TenantKind::Org, &id, grants)
                        .await
                        .context("grant change")?;
                    if fails {
                        insert_host_row(write.transaction(), key).await?;
                    }
                    Ok::<_, OrgPersonError>(changed)
                })
                .await;
            assert_eq!(self.checks.take(), [(role, Admin)]);
            match (fails, result) {
                (true, Err(OrgPersonError::Database(error))) => {
                    assert!(matches!(
                        error.sql_err(),
                        Some(SqlErr::UniqueConstraintViolation(_))
                    ));
                    tx.rollback().await?;
                    assert_eq!(host_row_count(&self.state).await?, rows);
                    self.assert_state(Some(role), name, events).await?;
                }
                (false, Ok(outcome)) => {
                    let recorded = outcome.records.iter().map(|record| record.operation);
                    assert_eq!(recorded.collect::<Vec<_>>(), operations);
                    assert_eq!(outcome.value.changed.role, Some(Admin));
                    let before = &outcome.value.before;
                    assert_eq!((before.role, &*before.person.name), (role, name));
                    self.state
                        .library
                        .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                        .await?;
                    assert_eq!(host_row_count(&self.state).await?, rows + 1);
                }
                (_, other) => anyhow::bail!("unexpected host write: {other:?}"),
            }
            let held = self.person().await?.grants.takes_ownerless;
            assert_eq!(held.as_deref(), if fails { stored } else { grant });
            let ask = self.port.asks().pop().context("role ask")?;
            assert_eq!(
                ask.caller,
                VerifiedCaller::Person(self.caller.clone()).library_caller()
            );
            assert_eq!(ask.role, RoleChange::between(role, Some(Admin)));
        }
        Ok(())
    }

    async fn boundaries(&self) -> Result<PersonCaller> {
        let mut bob = self.caller.clone();
        bob.account_id = self
            .h
            .account_id_from_records(&self.h.personal_tenant("bob").await?.id)?
            .to_string();
        bob.person_id = self.target.to_string();
        let promote = || patch(None, Some(Admin));
        let mut f = self.clone();
        for (caller, target, code) in [
            (&self.caller, self.foreign, "not_found.generic"),
            (&bob, self.target, "access.role_not_allowed"),
        ] {
            (f.caller, f.target) = (caller.clone(), target);
            assert_eq!(f.refuse(promote()).await?.code(), code);
        }
        self.request(Method::DELETE, json!({"confirm":true}), StatusCode::OK)
            .await?;
        for (caller, target) in [
            (&self.caller, self.target),
            (&bob, Uuid::parse_str(&self.caller.person_id)?),
        ] {
            (f.caller, f.target) = (caller.clone(), target);
            assert_eq!(f.refuse(promote()).await?.code(), "not_found.generic");
        }
        self.h
            .apply_users(Uuid::parse_str(&self.org.id)?, &self.org.slug, ROLE_PEOPLE)
            .await?;
        Ok(bob)
    }

    async fn deleting_target(&self, bob: &PersonCaller) -> Result<()> {
        delete_account(&self.state, Uuid::parse_str(&bob.account_id)?).await?;
        let browser = create_browser_session(&self.state, "charlie").await?;
        let path = format!("/namespaces/{}/people/{}", self.org.slug, self.target);
        let response = auth_request(
            &self.state,
            Method::PATCH,
            &path,
            json!({"role":"admin"}),
            Some(token(&browser)?),
        )
        .await?;
        assert_eq!(
            response_json(response, StatusCode::FORBIDDEN).await?["code"],
            "access.role_not_allowed"
        );
        let error = self.refuse(patch(None, Some(Member))).await?;
        assert!(matches!(error, OrgPersonError::NotFound));
        self.check(patch(Some("Deleting"), None), async |_| Ok(()))
            .await?;
        assert_eq!(self.checks.take(), [(Member, Member)]);
        self.assert_state(Some(Member), "Deleting", 1).await?;
        let mut f = self.clone();
        f.caller = bob.clone();
        let error = f.refuse(patch(None, Some(Admin))).await?;
        assert!(matches!(error, OrgPersonError::AccountDeleted));
        self.request(Method::DELETE, json!({"confirm":true}), StatusCode::OK)
            .await?;
        self.assert_state(None, "Deleting", 1).await?;
        Ok(())
    }

    async fn change_in(
        &self,
        write: &mut Write<'_>,
        change: OrgPersonChange,
        check: impl AsyncFnOnce(&DatabaseTransaction) -> Result<(), OrgPersonError>,
    ) -> Result<CheckedOrgPerson, OrgPersonError> {
        let caller = VerifiedCaller::Person(self.caller.clone()).library_caller();
        let target = OrgPersonTarget::builder().namespace(&self.org);
        let target = target.person_id(self.target).build();
        change_org_person_checked_in(write, &self.caller, target, change, async |tx, ask| {
            assert_eq!(ask.caller, &caller);
            let saw = (ask.held.role, ask.proposed_role);
            self.checks.borrow_mut().push(saw);
            check(tx).await
        })
        .await
    }

    async fn check(
        &self,
        change: OrgPersonChange,
        check: impl AsyncFnOnce(&DatabaseTransaction) -> Result<(), OrgPersonError>,
    ) -> Result<CheckedOrgPerson, OrgPersonError> {
        self.state
            .library
            .run_write(async |write| self.change_in(write, change, check).await)
            .await
    }

    async fn check_refusal(&self) -> Result<()> {
        let refusal = Refusal::builder()
            .kind(RefusalKind::Conflict)
            .code("test.host_refused")
            .sentence("The host keeps this role.")
            .build();
        let refused = self.check(patch(None, Some(Admin)), async |tx| {
            insert_host_row(tx, self.target).await?;
            Err(CallerError::Refused(refusal.clone()).into())
        });
        let Err(OrgPersonError::Caller(error)) = refused.await else {
            anyhow::bail!("expected check refusal")
        };
        let problem = error.problem().document(ExitCodes::Include);
        assert_eq!((problem.status, problem.exit_code), (409, Some(1)));
        assert_eq!(problem.code, refusal.code);
        assert_eq!(problem.detail, refusal.sentence.english());
        assert_eq!(host_row_count(&self.state).await?, 0);
        Ok(())
    }

    async fn refuse(&self, change: OrgPersonChange) -> Result<OrgPersonError> {
        let checked = self.check(change.clone(), async |_| Ok(())).await.err();
        assert!(self.checks.take().is_empty());
        let error = self.change(change).await.err().context("refusal")?;
        assert_eq!(checked.map(|checked| checked.code()), Some(error.code()));
        Ok(error)
    }

    async fn race<T>(
        &self,
        db: &TestDatabase,
        role: OrgRole,
        rival: impl Future<Output = Result<T>>,
    ) -> Result<()> {
        let (entered, reached) = oneshot::channel();
        let (release, released) = oneshot::channel();
        let first = self.check(patch(None, Some(role)), async |_| {
            entered.send(()).ok().context("contest ended")?;
            Ok(released.await.context("contest ended")?)
        });
        let second = async {
            reached.await?;
            let mut rival = pin!(rival);
            select! {
                ended = &mut rival => anyhow::bail!("the rival did not wait: {:?}", ended.err()),
                waited = rival_waits(db) => waited?,
            }
            release.send(()).ok().context("first change ended")?;
            rival.await
        };
        try_join!(first.err_into(), second)?;
        Ok(())
    }

    async fn change(&self, patch: OrgPersonChange) -> Result<ChangedOrgPerson, OrgPersonError> {
        self.state
            .library
            .run_write(async |write| {
                change_org_person_in(write, &self.caller, &self.org, self.target, patch).await
            })
            .await
    }

    async fn person(&self) -> Result<Person> {
        let db = self.state.database.connection();
        let person = person_by_id(db, &self.org.id, &self.target.to_string()).await?;
        person.context("target")
    }

    async fn assert_state(
        &self,
        role: Option<OrgRole>,
        name: &str,
        count: usize,
    ) -> Result<Vec<Event>> {
        let db = self.state.database.connection();
        let id = self.target.to_string();
        let member = org_role_in(db, &self.org.id, &id).await?;
        assert_eq!((member.role, member.active), (role, role.is_some()));
        let members = org_members_in(db, &self.org.id).await?;
        assert_eq!(
            members
                .iter()
                .any(|item| item.person_id == id && item.role == Some(Admin)),
            role == Some(Admin)
        );
        assert_eq!(self.person().await?.name, name);
        let records = self.h.snapshot_records();
        assert_eq!(
            records
                .iter()
                .flatten()
                .filter(|r| r.operation == WriteOperation::ChangePerson)
                .count(),
            count
        );
        let events = wait_for_events(db, count, |e| e.kind == "person.changed").await?;
        assert_eq!(events.len(), count);
        Ok(events)
    }

    /// Each listed person's username, with whichever of the two admin-only keys came with it.
    async fn listed_grants(&self, bearer: &str) -> Result<Value> {
        let path = format!("/namespaces/{}/people", self.org.slug);
        let response =
            auth_request(&self.state, Method::GET, &path, Value::Null, Some(bearer)).await?;
        let mut page = response_json(response, StatusCode::OK).await?;
        for item in page["items"].as_array_mut().context("items")? {
            let keys = ["username", "reach", "takes_ownerless"];
            let item = item.as_object_mut().context("person")?;
            item.retain(|key, _| keys.contains(&key.as_str()));
        }
        Ok(page["items"].take())
    }

    async fn request(&self, method: Method, body: Value, status: StatusCode) -> Result<Value> {
        response_json(
            auth_request(
                &self.state,
                method,
                &format!("/namespaces/{}/people/{}", self.org.slug, self.target),
                body,
                Some(&self.bearer),
            )
            .await?,
            status,
        )
        .await
    }
}

fn patch(name: Option<&str>, role: Option<OrgRole>) -> OrgPersonChange {
    OrgPersonChange {
        name: name.map(str::to_owned),
        role,
    }
}

async fn rival_waits(db: &TestDatabase) -> Result<()> {
    let Some(observer) = &db.observer else {
        sleep(RIVAL_WAITS).await;
        return Ok(());
    };
    wait_for_database_lock_waiters(observer, 1, |waiting| waiting[0].contains("space_tenant")).await
}

async fn insert_host_row(tx: &DatabaseTransaction, id: Uuid) -> Result<(), OrgPersonError> {
    tx.execute(
        Query::insert()
            .into_table(TestHostRows::Table)
            .columns([TestHostRows::Id])
            .values_panic([id.into()]),
    )
    .await?;
    Ok(())
}
