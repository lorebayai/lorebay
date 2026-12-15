use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, AuthState, ChangedOrgPerson, CreatedOrg, NewOrg, OrgPersonChange,
    OrgPersonError, PersonCaller, ProfileChange, VerifiedCaller, active_org_admins_in,
    change_org_person_in, change_profile, create_org, delete_account, org_members_in, org_role_in,
};
use lorebay_core::OrgRole::{Admin, Member};
use lorebay_core::RoleChange::{Changed, Unchanged};
use lorebay_core::{
    ActorChannel, CallerError, Entitlements, Event, Namespace, OrgRole, PersonError, RefusalKind,
    RoleChange, TenantDetails, TenantError, TenantKind, Write, WriteAsk, WriteOperation,
    WriteSubject, person_by_id, read_namespace, remove_person,
};
use lorebay_database::begin_read;
use lorebay_problem::ExitCodes;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DbErr, SqlErr};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::{PeopleEntitlements, org_person_identity};
use super::helpers::{
    AuthHarness, TestDatabase, auth_request, create_browser_session, person_id_in, response_json,
    token, wait_for_events, with_database,
};
use super::org_creation::{TestHostRows, create_host_rows, host_row_count};

const ROLE_PEOPLE: &[&str] = &["alice", "bob", "charlie"];

#[tokio::test]
async fn org_role_read_returns_none_for_removed_person() -> Result<()> {
    with_database(async |db| {
        let (harness, configured, org, other) = fixture(db, &["alice", "bob"]).await?;
        let state = &configured;
        let (tenant, person) = (&org.tenant.id, &org.person.id);
        let tx = state.database.begin_write().await?;
        let role = org_role_in(&tx, tenant, person).await?;
        assert_eq!((role.role, role.active), (Some(OrgRole::Admin), true));
        assert_eq!(active_org_admins_in(&tx, tenant).await?, from_ref(person));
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
        assert!(active_org_admins_in(&connection, tenant).await?.is_empty());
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
        assert_eq!(
            active_org_admins_in(&read, &other.tenant.id).await?,
            from_ref(&other.person.id)
        );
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

#[tokio::test]
async fn member_read_returns_address_and_deleting_state_for_tenant_alone() -> Result<()> {
    with_database(async |db| {
        let (harness, configured, org, other) = fixture(db, &["alice", "bob"]).await?;
        let state = &configured;
        let alice = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&alice.id)?;
        AccountInbound::new(state.clone())
            .change_account_email(account, "alice@example.com", Utc::now())
            .await?;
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
        assert!(active_org_admins_in(&read, &alice.id).await?.is_empty());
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

async fn make_org(harness: &AuthHarness, username: &str, slug: &str) -> Result<CreatedOrg> {
    let personal = harness.personal_tenant(username).await?;
    Ok(create_org(
        &harness.state,
        NewOrg {
            creator: harness.account_id_from_records(&personal.id)?,
            details: TenantDetails::new(slug.to_owned(), slug.to_owned().try_into()?)?,
            first_space: None,
        },
    )
    .await?)
}

#[tokio::test]
async fn org_role_change_records_person_changed_with_roles_before_and_after() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, &["alice", "bob"]).await?;
        f.joint_write().await?;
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
        f.change(patch(Some("Rename only"), None)).await?;
        assert_eq!(f.port.asks().last().unwrap().role, Unchanged);
        let events = f.assert_state(Some(Admin), "Rename only", 2).await?;
        assert!(events[1].metadata.is_empty());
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
        f.assert_state(Some(Member), "bob", 0).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_change_returns_personal_namespace_refusal() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db, None, ROLE_PEOPLE).await?;
        let bob = f.boundaries().await?;
        let error = f.change(patch(Some(" Bob"), None)).await.unwrap_err();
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
            let error = personal.change(patch(None, Some(Admin))).await.unwrap_err();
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
            "Personal namespaces have no roles."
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
        Ok(Self {
            h,
            state,
            caller,
            org: namespace,
            target,
            foreign: Uuid::parse_str(&other.person.id)?,
            bearer,
            port,
        })
    }

    async fn joint_write(&self) -> Result<()> {
        let state = &self.state;
        create_host_rows(state).await?;
        for duplicate in [Some(self.target), None] {
            let tx = self.state.database.begin_write().await?;
            let change = patch(Some("Changed"), Some(Admin));
            let result = state
                .library
                .run_write_in_transaction(&tx, async |write| {
                    let changed = self.change_in(write, change).await.context("role change")?;
                    insert_host_row(write.transaction(), self.target)
                        .await
                        .context("first host insert")?;
                    if let Some(id) = duplicate {
                        insert_host_row(write.transaction(), id).await?;
                    }
                    Ok::<_, OrgPersonError>(changed)
                })
                .await;
            match (duplicate, result) {
                (Some(_), Err(OrgPersonError::Database(error))) => {
                    assert!(matches!(
                        error.sql_err(),
                        Some(SqlErr::UniqueConstraintViolation(_))
                    ));
                    tx.rollback().await?;
                    assert_eq!(host_row_count(&self.state).await?, 0);
                    self.assert_state(Some(Member), "bob", 0).await?;
                }
                (None, Ok(outcome)) => {
                    assert_eq!(outcome.records.len(), 1);
                    assert_eq!(outcome.value.role, Some(Admin));
                    self.state
                        .library
                        .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                        .await?;
                    assert_eq!(host_row_count(&self.state).await?, 1);
                }
                (_, other) => anyhow::bail!("unexpected host write: {other:?}"),
            }
            let asks = self.port.asks();
            let ask = asks.last().context("role ask")?;
            assert_eq!(
                ask.caller,
                VerifiedCaller::Person(self.caller.clone()).library_caller()
            );
            assert_eq!(
                ask.role,
                Changed {
                    before: Member,
                    after: Admin
                }
            );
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
        for (caller, target, code) in [
            (&self.caller, self.foreign, "not_found.generic"),
            (&bob, self.target, "access.role_not_allowed"),
        ] {
            let result = self.change_as(caller, target, promote()).await;
            assert_eq!(result.err().map(|error| error.code()), Some(code));
        }
        self.request(Method::DELETE, json!({}), StatusCode::OK)
            .await?;
        for (caller, target) in [
            (&self.caller, self.target),
            (&bob, Uuid::parse_str(&self.caller.person_id)?),
        ] {
            let result = self.change_as(caller, target, promote()).await;
            assert_eq!(
                result.err().map(|error| error.code()),
                Some("not_found.generic")
            );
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
        assert!(matches!(
            self.change(patch(None, Some(Member))).await,
            Err(OrgPersonError::NotFound)
        ));
        self.change(patch(Some("Deleting"), None)).await?;
        self.assert_state(Some(Member), "Deleting", 1).await?;
        assert!(matches!(
            self.change_as(bob, self.target, patch(None, Some(Admin)))
                .await,
            Err(OrgPersonError::AccountDeleted)
        ));
        self.request(Method::DELETE, json!({}), StatusCode::OK)
            .await?;
        self.assert_state(None, "Deleting", 1).await?;
        Ok(())
    }

    async fn change_in(
        &self,
        write: &mut Write<'_>,
        change: OrgPersonChange,
    ) -> Result<ChangedOrgPerson, OrgPersonError> {
        change_org_person_in(write, &self.caller, &self.org, self.target, change).await
    }

    async fn change(&self, patch: OrgPersonChange) -> Result<ChangedOrgPerson, OrgPersonError> {
        self.change_as(&self.caller, self.target, patch).await
    }

    async fn change_as(
        &self,
        caller: &PersonCaller,
        target: Uuid,
        patch: OrgPersonChange,
    ) -> Result<ChangedOrgPerson, OrgPersonError> {
        self.state
            .library
            .run_write(async |write| {
                change_org_person_in(write, caller, &self.org, target, patch).await
            })
            .await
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
        assert_eq!(
            person_by_id(db, &self.org.id, &id)
                .await?
                .context("target")?
                .name,
            name
        );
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

async fn insert_host_row(tx: &DatabaseTransaction, id: Uuid) -> Result<(), DbErr> {
    tx.execute(
        Query::insert()
            .into_table(TestHostRows::Table)
            .columns([TestHostRows::Id])
            .values_panic([id.into()]),
    )
    .await?;
    Ok(())
}
