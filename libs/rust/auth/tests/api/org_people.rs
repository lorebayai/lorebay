use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::Utc;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AddOrgPersonError, AuthState, CheckedOrgPerson, CreatedOrg,
    InviteOrgPersonError, NewOrg, NewSetupLink, OrgPersonChange, OrgPersonError,
    OrgPersonInvitation, OrgPersonTarget, PersonCaller, SetupLinkGiven, VerifiedCaller,
    change_org_person_checked_in, create_org, create_setup_link, invite_org_person,
    org_member_by_address_in, org_members_in, org_role_in, previous_account_addresses_in,
};
use lorebay_core::OrgRole::{Admin, Member};
use lorebay_core::RoleChange::{Changed, Unchanged};
use lorebay_core::WriteOperation::{ChangePerson, ChangePersonGrants};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, Caller, CallerPolicy, Event, Namespace,
    NewSpace, OrgRole, Person, PersonGrantChanges, RefusalKind, RoleChange, SpaceVisibility,
    TenantDetails, TenantError, TenantKind, Write, WriteOperation, change_person_grants,
    create_space_as_owner, get_space_join_prompt, person_by_id, read_namespace,
};
use lorebay_database::begin_read;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseTransaction, SqlErr};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::{PeopleEntitlements, org_person_identity, seed_org_goal};
use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request, auth_request_with_headers,
    create_browser_session, person_id_in, preview_person_removal, resolve_agent, response_json,
    token, wait_for_events, with_database,
};
use super::org_creation::{TestHostRows, create_host_rows, host_row_count};
use super::tokens::token_caller;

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
        let preview = auth_request(
            &state,
            Method::DELETE,
            &format!("/namespaces/goal-org/people/{}", caller.person_id()),
            json!({"confirm": false}),
            Some(token(&session)?),
        )
        .await?;
        let confirmation =
            response_json(preview, StatusCode::UNPROCESSABLE_ENTITY).await?["confirmation"]
                .as_str()
                .context("missing confirmation")?
                .to_owned();
        h.take_records();
        let response = auth_request_with_headers(
            &state,
            (
                Method::DELETE,
                &format!("/namespaces/goal-org/people/{}", caller.person_id()),
            ),
            json!({"confirm": true, "confirmation": confirmation}),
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
    confirmation: &str,
) -> Result<Response> {
    auth_request_with_headers(
        state,
        (Method::DELETE, path),
        json!({"confirm": true, "confirmation": confirmation}),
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
    confirmation: &str,
) -> Result<String> {
    let stale = delete_person_keyed(state, path, bearer, key, confirmation).await?;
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

async fn assert_keyless_removal_refused(
    state: &AuthState,
    path: &str,
    bearer: &str,
    confirmation: &str,
) -> Result<()> {
    let keyless = auth_request(
        state,
        Method::DELETE,
        path,
        json!({"confirm": true, "confirmation": confirmation}),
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
        let (mut h, mut configured, org, _) = fixture(db, &["alice", "bob"]).await?;
        configured.settings.fresh_sign_in_for = Duration::ZERO;
        Arc::get_mut(&mut h.parts)
            .context("harness parts already shared")?
            .insert(configured.settings.clone());
        let state = h.with_policy(&configured, Arc::new(FreshRemovalPolicy))?;
        let bob = person_id_in(&h, Uuid::parse_str(&org.tenant.id)?, "bob").await?;
        let (path, bob_id) = (format!("/namespaces/first/people/{bob}"), bob.to_string());
        let alice = create_browser_session(&state, "alice").await?;
        let alice_token = token(&alice)?;
        let bob_session = create_browser_session(&state, "bob").await?;

        let alice_confirmation = preview_person_removal(&state, &path, alice_token).await?;
        assert_keyless_removal_refused(&state, &path, alice_token, &alice_confirmation).await?;
        let key = Uuid::now_v7().to_string();
        let challenge =
            assert_removal_fresh_refusal(&state, &path, alice_token, &key, &alice_confirmation)
                .await?;
        assert_bob_removed(&state, &org.tenant.id, &bob_id, false).await?;
        let leave_key = Uuid::now_v7().to_string();
        let bob_bearer = token(&bob_session)?;
        let bob_confirmation = preview_person_removal(&state, &path, bob_bearer).await?;
        let _ = assert_removal_fresh_refusal(
            &state,
            &path,
            bob_bearer,
            &leave_key,
            &bob_confirmation,
        )
        .await?;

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
        let _ = assert_removal_fresh_refusal(
            &state,
            &path,
            fresh_token,
            &other_key,
            &alice_confirmation,
        )
        .await?;

        for bearer in [fresh_token, alice_token] {
            let done =
                delete_person_keyed(&state, &path, bearer, &key, &alice_confirmation).await?;
            assert_eq!(done.headers()["Lorebay-Namespace-Id"], org.tenant.id);
            assert_eq!(done.headers()["Lorebay-Person-Id"], bob_id);
            assert_eq!(response_json(done, StatusCode::OK).await?, json!({"outcome": "done"}));
        }
        assert_bob_removed(&state, &org.tenant.id, &bob_id, true).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_member_by_address_hides_members_in_other_organizations() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, other) = fixture(db, &["alice", "bob"]).await?;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        assign_first_verified_email(&state, account).await?;

        let read = begin_read(state.database.connection()).await?;
        let own =
            org_member_by_address_in(&read, &state, &org.tenant.id, "alice@example.com").await?;
        assert_eq!(
            own.as_ref().map(|m| m.person_id.as_str()),
            Some(org.person.id.as_str())
        );
        let foreign =
            org_member_by_address_in(&read, &state, &other.tenant.id, "alice@example.com").await?;
        assert!(foreign.is_none());
        let local_members = org_members_in(&read, &org.tenant.id).await?;
        assert!(local_members.iter().any(|m| m.person_id == org.person.id));
        assert!(local_members.iter().all(|m| m.person_id != other.person.id));
        let other_members = org_members_in(&read, &other.tenant.id).await?;
        assert!(other_members.iter().all(|m| {
            m.person_id != org.person.id
                && m.verified_address.as_deref() != Some("alice@example.com")
        }));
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
async fn setup_link_accept_by_org_id_answers_not_found_to_outsider_without_code() -> Result<()> {
    with_database(async |db| {
        let (harness, state, org, other) = fixture(db, &["alice", "bob"]).await?;
        let link = member_link(&harness, &other.tenant.id).await?;
        let alice = create_browser_session(&state, "alice").await?;
        let former = person_id_in(&harness, Uuid::parse_str(&org.tenant.id)?, "bob").await?;
        let removal_path = format!("/namespaces/first/people/{former}");
        let confirmation = preview_person_removal(&state, &removal_path, token(&alice)?).await?;
        let removal = auth_request(
            &state,
            Method::DELETE,
            &removal_path,
            json!({"confirm": true, "confirmation": confirmation}),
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RoleFixture {
    h: AuthHarness,
    state: AuthState,
    caller: PersonCaller,
    org: Namespace,
    target: Uuid,
    bearer: String,
    port: Arc<PeopleEntitlements>,
    checks: RefCell<Vec<(OrgRole, OrgRole)>>,
}

impl RoleFixture {
    async fn new(db: &TestDatabase, refusal: Option<RefusalKind>, people: &[&str]) -> Result<Self> {
        let (h, configured, org, _) = fixture(db, people).await?;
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

#[tokio::test]
async fn remove_person_preview_includes_agent_vendor() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = super::named_agents::agent_org(db, &["alice", "bob"]).await?;
        let alice = super::helpers::cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        super::named_agents::seed_org_admin(&harness, &owner.person_id).await?;
        let prompt = super::named_agents::team_prompt(&auth, &alice).await?;
        let bob = super::helpers::cli_sign_in(&auth, "bob").await?;
        let tool = super::named_agents::connection(&auth, token(&bob)?, "Claude Code").await?;
        let agent_id =
            super::named_agents::seed_joined_agent(&auth, &prompt, &tool, "Harbor").await?;
        let sponsor = token_caller(&auth, token(&bob)?, "org-a").await?;
        let private =
            NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
        let private = create_space_as_owner(&auth.library, &sponsor, private).await?;
        let private_prompt = get_space_join_prompt(&auth.library, &sponsor, &private.id).await?;
        super::named_agents::seed_joined_agent(&auth, &private_prompt, &tool, "Harbor").await?;
        let caller = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("agent caller")?;
        super::named_agents::create_named_task(
            &auth.library,
            &caller,
            &prompt.space.id,
            "Visible work",
        )
        .await?;
        super::named_agents::create_named_task(&auth.library, &caller, &private.id, "Private work")
            .await?;
        let expected = space_agent_vendor(&auth, &owner, &prompt.space.id, &agent_id).await?;
        let bob_id = person_id_in(&harness, Uuid::parse_str(&owner.tenant_id)?, "bob").await?;
        let mut accounts = auth.clone();
        accounts.people_source = lorebay_auth::PeopleSource::Accounts;
        let preview = auth_json(
            &accounts,
            (
                Method::DELETE,
                &format!("/namespaces/org-a/people/{bob_id}"),
            ),
            json!({}),
            Some(token(&alice)?),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        let agent = preview["preview"]
            .as_array()
            .context("preview array")?
            .iter()
            .find(|item| item["kind"] == "agent" && item["agent_id"] == agent_id)
            .context("agent preview item")?;
        assert_eq!(agent["vendor"], serde_json::to_value(&expected)?);
        assert_readable_task_names(&preview, agent, &private.slug)
    })
    .await
}

fn assert_readable_task_names(preview: &Value, agent: &Value, private_slug: &str) -> Result<()> {
    let tasks = agent["canceled_tasks"]
        .as_array()
        .context("canceled tasks")?;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["title"], "Visible work");
    assert_eq!(tasks[0]["space_slug"], "team");
    let serialized = preview.to_string();
    assert!(!serialized.contains("Private work"));
    assert!(!serialized.contains(private_slug));
    Ok(())
}

async fn space_agent_vendor(
    auth: &AuthState,
    owner: &Caller,
    space_id: &str,
    agent_id: &str,
) -> Result<Option<lorebay_core::KnowledgeProposalVendor>> {
    let roster = lorebay_core::list_space_members(
        &auth.library,
        owner,
        space_id,
        lorebay_core::PageOptions::new(None, None, lorebay_http::PageSizes::default())?,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    let member = roster
        .items
        .into_iter()
        .flat_map(|row| row.agents)
        .find(|row| row.agent.id == agent_id)
        .context("space agent member")?;
    Ok(member.agent.vendor)
}
