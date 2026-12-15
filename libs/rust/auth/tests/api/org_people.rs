use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, AuthState, ChangedOrgPerson, CreatedOrg, NewOrg, OrgPersonChange,
    OrgPersonError, PersonCaller, PersonSignIn, ProfileChange, VerifiedCaller,
    active_org_admins_in, change_org_person_in, change_profile, create_org, delete_account,
    org_members_in, org_role_in,
};
use lorebay_core::{
    ActorChannel, CallerError, Entitlements, Event, Namespace, OrgRole, PersonError, Position,
    Refusal, RefusalKind, RoleChange, TenantDetails, TenantError, TenantKind, Write, WriteAsk,
    WriteOperation, WriteSubject, person_by_id, read_events, read_namespace, remove_person,
};
use lorebay_database::begin_read;
use lorebay_problem::ExitCodes;
use sea_orm::sea_query::{Alias, ColumnDef, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseExecutor};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::PeopleEntitlements;
use super::helpers::{
    AuthHarness, TestDatabase, auth_request, create_browser_session, person_id_in, response_json,
    token, with_database,
};

#[tokio::test]
async fn org_role_read_returns_none_for_removed_person() -> Result<()> {
    with_database(async |db| {
        let (harness, org, other) = fixture(db).await?;
        let state = &harness.state;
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
        let (harness, org, other) = fixture(db).await?;
        let state = &harness.state;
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

async fn fixture(db: &TestDatabase) -> Result<(AuthHarness, CreatedOrg, CreatedOrg)> {
    let harness = AuthHarness::with_people(db, &["alice", "bob"]).await?;
    let org = make_org(&harness, "alice", "first").await?;
    let other = make_org(&harness, "bob", "second").await?;
    harness
        .apply_users(Uuid::parse_str(&org.tenant.id)?, "first", &["alice", "bob"])
        .await?;
    Ok((harness, org, other))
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
async fn org_role_change_rolls_back_with_host_write_when_host_write_fails() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db).await?;
        let tx = f.state.database.begin_write().await?;
        let result = f
            .state
            .library
            .run_write_in_transaction(&tx, async |write| {
                f.change_in(write, patch(Some("Changed"), Some(OrgRole::Admin)))
                    .await?;
                host_note(write.transaction()).await?;
                host_note(write.transaction()).await?;
                Ok::<_, OrgPersonError>(())
            })
            .await;
        assert!(matches!(result, Err(OrgPersonError::Database(_))));
        tx.rollback().await?;
        f.assert_state(OrgRole::Member, "bob", 0).await?;
        assert_eq!(f.notes().await?, 0);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_role_change_records_person_changed_with_roles_before_and_after() -> Result<()> {
    with_database(async |db| {
        let mut f = RoleFixture::new(db).await?;
        let port = Arc::new(PeopleEntitlements::new(false));
        f.state = f.h.with_entitlements(&f.state, port.clone())?;
        let tx = f.state.database.begin_write().await?;
        let outcome = f
            .state
            .library
            .run_write_in_transaction(&tx, async |write| {
                let changed = f
                    .change_in(write, patch(Some("Changed"), Some(OrgRole::Admin)))
                    .await?;
                assert_eq!(changed.role, Some(OrgRole::Admin));
                host_note(write.transaction()).await?;
                Ok::<_, OrgPersonError>(changed)
            })
            .await?;
        assert_eq!(outcome.records.len(), 1);
        f.state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        f.assert_state(OrgRole::Admin, "Changed", 1).await?;
        assert_eq!(f.notes().await?, 1);
        let events = f.events().await?;
        let event = &events[0];
        assert_eq!(event.tenant_id, Some(Uuid::parse_str(&f.org.id)?));
        assert_eq!(
            event.refs.record.as_ref().context("changed target")?.id,
            f.target
        );
        assert_eq!(
            event.metadata,
            serde_json::from_value::<Map<String, Value>>(
                json!({"before":{"role":"member"},"after":{"role":"admin"}})
            )?
        );
        let actor = event.actor.as_ref().context("change actor")?;
        assert_eq!(
            (actor.person_id.to_string(), actor.channel),
            (f.caller.person_id.clone(), ActorChannel::Mcp)
        );
        f.change(patch(Some("Changed"), Some(OrgRole::Admin)))
            .await?;
        assert!(
            f.h.snapshot_records()
                .last()
                .context("no-op commit")?
                .is_empty()
        );
        f.change(patch(Some("Rename only"), None)).await?;
        f.assert_state(OrgRole::Admin, "Rename only", 2).await?;
        f.assert_patch(&port).await
    })
    .await
}

#[tokio::test]
async fn org_role_change_returns_personal_namespace_refusal() -> Result<()> {
    with_database(async |db| {
        let f = RoleFixture::new(db).await?;
        f.assert_boundaries().await?;
        let mut personal = f.clone();
        let tenant = f.h.personal_tenant("alice").await?;
        personal.caller.tenant_id = tenant.id.clone();
        personal.caller.person_id = f.h.people_in(&tenant.id).await?.remove(0).id;
        personal.caller.tenant_kind = TenantKind::Personal;
        personal.caller.org_role = None;
        personal.org = read_namespace(
            &f.state.library,
            &VerifiedCaller::Person(personal.caller.clone()).library_caller(),
            &tenant.slug,
        )
        .await?;
        personal.target = Uuid::parse_str(&personal.caller.person_id)?;
        let error = personal
            .change(patch(None, Some(OrgRole::Admin)))
            .await
            .unwrap_err();
        assert!(matches!(error, OrgPersonError::PersonalNamespaceRole));
        assert_eq!(error.code(), "validation.failed");
        let mut forged = personal.clone();
        forged.org.kind = TenantKind::Org;
        forged.caller.tenant_kind = TenantKind::Org;
        assert!(matches!(
            forged.change(patch(None, Some(OrgRole::Admin))).await,
            Err(OrgPersonError::PersonalNamespaceRole)
        ));
        let body = personal
            .request(
                Method::PATCH,
                json!({"role":"admin"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
        assert_eq!(body["code"], "validation.failed");
        assert_eq!(body["exit_code"], 2);
        assert_eq!(body["errors"][0]["field"], "role");
        assert_eq!(
            body["errors"][0]["detail"],
            "Personal namespaces have no roles."
        );
        f.assert_deleting_target().await
    })
    .await
}

#[tokio::test]
async fn org_role_change_rolls_back_when_host_rule_refuses_and_records_no_event() -> Result<()> {
    with_database(async |db| {
        let mut f = RoleFixture::new(db).await?;
        let port = Arc::new(PeopleEntitlements::new(true));
        f.state = f.h.with_entitlements(&f.state, port.clone())?;
        let tx = f.state.database.begin_write().await?;
        let error = f
            .state
            .library
            .run_write_in_transaction(&tx, async |write| {
                let result = f
                    .change_in(write, patch(Some("Refused"), Some(OrgRole::Admin)))
                    .await?;
                host_note(write.transaction()).await?;
                Ok::<_, OrgPersonError>(result)
            })
            .await
            .unwrap_err();
        tx.rollback().await?;
        let refusal = role_refusal(error)?;
        assert_eq!(refusal.kind, RefusalKind::Conflict);
        assert_eq!(refusal.code, "test.role_refused");
        assert_eq!(refusal.sentence, "Role change refused by entitlements.");
        assert_change_ask(
            &port,
            &f,
            RoleChange::between(OrgRole::Member, Some(OrgRole::Admin)),
            Some(OrgRole::Member),
        );
        let body = f
            .request(
                Method::PATCH,
                json!({"role":"admin","name":"Refused"}),
                StatusCode::CONFLICT,
            )
            .await?;
        assert_eq!(
            body,
            serde_json::to_value(
                CallerError::Refused(refusal)
                    .problem()
                    .document(ExitCodes::Include)
            )?
        );
        assert_eq!(f.notes().await?, 0);
        f.assert_state(OrgRole::Member, "bob", 0).await
    })
    .await
}

#[tokio::test]
async fn org_role_change_preview_returns_host_refusal() -> Result<()> {
    with_database(async |db| {
        let mut f = RoleFixture::new(db).await?;
        let port = Arc::new(PeopleEntitlements::new(true));
        f.state = f.h.with_entitlements(&f.state, port.clone())?;
        let caller = VerifiedCaller::Person(f.caller.clone()).library_caller();
        let person = f.target.to_string();
        for (name, proposed) in [
            (None, Some(OrgRole::Admin)),
            (Some("Rename"), None),
            (None, Some(OrgRole::Member)),
        ] {
            let read = begin_read(f.state.database.connection()).await?;
            let current = org_role_in(&read, &f.org.id, &person)
                .await?
                .role
                .context("current role")?;
            let role = RoleChange::between(current, proposed);
            let ask = WriteAsk {
                operation: WriteOperation::ChangePerson,
                caller: Some(&caller),
                space_id: None,
                subject: Some(WriteSubject::PersonChange {
                    person_id: &person,
                    role,
                }),
            };
            let preview = port.preview(&(&read).into(), &ask).await?;
            read.commit().await?;
            let error = f.change(patch(name, proposed)).await.unwrap_err();
            assert_eq!(preview.refusal, Some(role_refusal(error)?));
            let asks = port.asks();
            let pair = &asks[asks.len() - 2..];
            assert_eq!(pair[0].caller, pair[1].caller);
            for ask in pair {
                assert_eq!(ask.person, person);
                assert_eq!(ask.role, role);
                assert_eq!(ask.stored, Some(OrgRole::Member));
            }
        }
        f.assert_state(OrgRole::Member, "bob", 0).await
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
}

impl RoleFixture {
    async fn new(db: &TestDatabase) -> Result<Self> {
        let (h, org, other) = fixture(db).await?;
        let (state, _) = h
            .apply_org(
                Uuid::parse_str(&org.tenant.id)?,
                &org.tenant.slug,
                &["alice", "bob"],
            )
            .await?;
        let caller = PersonCaller::builder()
            .tenant_id(org.tenant.id.clone())
            .account_id(
                h.account_id_from_records(&h.personal_tenant("alice").await?.id)?
                    .to_string(),
            )
            .person_id(org.person.id)
            .tenant_kind(TenantKind::Org)
            .org_role(Some(OrgRole::Admin))
            .sign_in(PersonSignIn::Cli("credential".to_owned()))
            .channel(Some(ActorChannel::Mcp))
            .build();
        let namespace = read_namespace(
            &state.library,
            &VerifiedCaller::Person(caller.clone()).library_caller(),
            &org.tenant.slug,
        )
        .await?;
        let target = person_id_in(&h, Uuid::parse_str(&namespace.id)?, "bob").await?;
        let tx = state.database.begin_write().await?;
        tx.execute(
            Table::create().table(Alias::new("host_role_note")).col(
                ColumnDef::new(Alias::new("id"))
                    .integer()
                    .not_null()
                    .primary_key(),
            ),
        )
        .await?;
        state.database.commit_write(tx).await?;
        Ok(Self {
            state,
            h,
            caller,
            org: namespace,
            target,
            foreign: Uuid::parse_str(&other.person.id)?,
        })
    }

    async fn change_in(
        &self,
        write: &mut Write<'_>,
        change: OrgPersonChange,
    ) -> Result<ChangedOrgPerson, OrgPersonError> {
        change_org_person_in(write, &self.caller, &self.org, self.target, change).await
    }

    async fn change(&self, patch: OrgPersonChange) -> Result<ChangedOrgPerson, OrgPersonError> {
        self.state
            .library
            .run_write(async |write| self.change_in(write, patch).await)
            .await
    }

    fn path(&self) -> String {
        format!("/namespaces/{}/people/{}", self.org.slug, self.target)
    }

    async fn events(&self) -> Result<Vec<Event>> {
        Ok(
            read_events(self.state.database.connection(), Position::default(), 1000)
                .await?
                .into_iter()
                .filter(|event| event.kind == "person.changed")
                .collect(),
        )
    }

    async fn assert_state(&self, role: OrgRole, name: &str, events: usize) -> Result<()> {
        let read = begin_read(self.state.database.connection()).await?;
        let state = org_role_in(&read, &self.org.id, &self.target.to_string()).await?;
        assert_eq!((state.role, state.active), (Some(role), true));
        assert_eq!(
            person_by_id(&read, &self.org.id, &self.target.to_string())
                .await?
                .context("target person")?
                .name,
            name
        );
        read.commit().await?;
        assert_eq!(self.events().await?.len(), events);
        Ok(())
    }

    async fn assert_patch(&self, port: &PeopleEntitlements) -> Result<()> {
        for _ in 0..2 {
            let body = self
                .request(
                    Method::PATCH,
                    json!({"name":"Renamed","role":"member"}),
                    StatusCode::OK,
                )
                .await?;
            assert_eq!(body["person"]["role"], "member");
            assert_eq!(body["person"]["name"], "Renamed");
        }
        self.assert_state(OrgRole::Member, "Renamed", 3).await?;
        let asks = port.asks();
        assert_eq!(asks.len(), 5);
        assert_eq!(
            asks[0].role,
            RoleChange::between(OrgRole::Member, Some(OrgRole::Admin))
        );
        assert_eq!(
            asks[0].caller.account_id.as_deref(),
            Some(self.caller.account_id.as_str())
        );
        for index in [1, 2, 4] {
            assert_eq!(asks[index].role, RoleChange::Unchanged);
        }
        assert_eq!(
            asks[3].role,
            RoleChange::between(OrgRole::Admin, Some(OrgRole::Member))
        );
        assert!(self.events().await?[1].metadata.is_empty());
        Ok(())
    }

    async fn refused(&self, role: OrgRole, code: &str) -> Result<()> {
        let error = self
            .change(patch(None, Some(role)))
            .await
            .err()
            .context("expected role refusal")?;
        assert_eq!(error.code(), code);
        Ok(())
    }

    async fn assert_boundaries(&self) -> Result<()> {
        for target in [self.foreign, Uuid::now_v7()] {
            Self {
                target,
                ..self.clone()
            }
            .refused(OrgRole::Admin, "not_found.generic")
            .await?;
        }
        let mut bad = self.clone();
        bad.caller.tenant_id = Uuid::now_v7().to_string();
        bad.refused(OrgRole::Admin, "not_found.generic").await?;
        bad = self.clone();
        bad.caller = self.bob().await?;
        bad.refused(OrgRole::Admin, "access.role_not_allowed")
            .await?;
        self.request(Method::DELETE, json!({}), StatusCode::OK)
            .await?;
        self.refused(OrgRole::Admin, "not_found.generic").await?;
        bad.target = Uuid::parse_str(&self.caller.person_id)?;
        bad.refused(OrgRole::Admin, "not_found.generic").await?;
        self.h
            .apply_users(
                Uuid::parse_str(&self.org.id)?,
                &self.org.slug,
                &["alice", "bob"],
            )
            .await?;
        assert!(matches!(
            self.change(patch(None, None)).await,
            Err(OrgPersonError::InvalidChange { field: "body", .. })
        ));
        self.assert_state(OrgRole::Member, "bob", 0).await
    }

    async fn assert_deleting_target(&self) -> Result<()> {
        let bob = self.bob().await?;
        delete_account(&self.state, Uuid::parse_str(&bob.account_id)?).await?;
        self.refused(OrgRole::Member, "not_found.generic").await?;
        self.assert_state(OrgRole::Member, "bob", 0).await?;
        self.change(patch(Some("Deleting"), None)).await?;
        self.assert_state(OrgRole::Member, "Deleting", 1).await?;
        self.request(Method::DELETE, json!({}), StatusCode::OK)
            .await?;
        let deleted = Self {
            caller: bob,
            ..self.clone()
        };
        assert!(matches!(
            deleted.change(patch(None, Some(OrgRole::Admin))).await,
            Err(OrgPersonError::AccountDeleted)
        ));
        assert_eq!(self.events().await?.len(), 1);
        Ok(())
    }

    async fn bob(&self) -> Result<PersonCaller> {
        let mut caller = self.caller.clone();
        caller.account_id = self
            .h
            .account_id_from_records(&self.h.personal_tenant("bob").await?.id)?
            .to_string();
        caller.person_id = self.target.to_string();
        Ok(caller)
    }

    async fn request(&self, method: Method, body: Value, status: StatusCode) -> Result<Value> {
        let session = create_browser_session(&self.state, "alice").await?;
        response_json(
            auth_request(
                &self.state,
                method,
                &self.path(),
                body,
                Some(token(&session)?),
            )
            .await?,
            status,
        )
        .await
    }

    async fn notes(&self) -> Result<usize> {
        Ok(self
            .state
            .database
            .connection()
            .query_all(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("host_role_note")),
            )
            .await?
            .len())
    }
}

fn patch(name: Option<&str>, role: Option<OrgRole>) -> OrgPersonChange {
    OrgPersonChange {
        name: name.map(str::to_owned),
        role,
    }
}

async fn host_note(tx: &sea_orm::DatabaseTransaction) -> Result<(), sea_orm::DbErr> {
    tx.execute(
        Query::insert()
            .into_table(Alias::new("host_role_note"))
            .columns([Alias::new("id")])
            .values_panic([1.into()]),
    )
    .await?;
    Ok(())
}

fn role_refusal(error: OrgPersonError) -> Result<Refusal> {
    match error {
        OrgPersonError::Person(PersonError::Caller(CallerError::Refused(refusal))) => Ok(refusal),
        other => anyhow::bail!("expected host refusal, received {other}"),
    }
}

fn assert_change_ask(
    port: &PeopleEntitlements,
    f: &RoleFixture,
    role: RoleChange,
    stored: Option<OrgRole>,
) {
    let asks = port.asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(
        asks[0].caller,
        VerifiedCaller::Person(f.caller.clone()).library_caller()
    );
    assert_eq!(asks[0].person, f.target.to_string());
    assert_eq!((asks[0].role, asks[0].stored), (role, stored));
}
