use std::future::ready;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AuthState, ClaimsConfig, ConfirmLinkEmail, NewOrg, NewSetupLink, OrgRole, SetupLinkAcceptance,
    SetupLinkError, SetupLinkJoined, SetupLinkUsed, SetupLinkUsedCallback,
    accept_setup_link_in_transaction, confirm_link_send_in, create_org, create_setup_link,
    end_setup_links_in, give_setup_link, read_setup_link_by_confirm_code_in, read_setup_link_in,
};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, AskHostRequest, CallContext, Caller, CallerPolicy,
    ChangeConsumer, Event, HostRequestKind, HostRequestWords, KindDecision, KindDecisionAsk,
    KindOperation, PersonAddOffer, PersonAddVia, PersonRequestError, Refusal, RequestApproval,
    RequestForm, RequestKinds, RouteAsk, TenantDetails, TenantKind, Write,
    approve_request_in_namespace, ask_request, lock_tenant_for_person_change, remove_person,
};
use lorebay_database::begin_read;
use lorebay_messages::message;
use lorebay_types::Secret;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::json;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::super::helpers::{
    TestDatabase, auth_request_with_headers, create_browser_session, messages, response_json,
    token, token_sub, wait_for_events, with_database,
};
use super::driver::IdentityDriver;
use crate::org_creation::{TestHostRows, create_host_rows, host_row_count, setup_link_rule};

struct Host {
    offer: PersonAddOffer,
    consumer_refuse: AtomicBool,
}

#[derive(Default)]
struct UsedLinks {
    refuse: AtomicBool,
    uses: Mutex<Vec<(Uuid, Uuid, Uuid, bool)>>,
}

impl SetupLinkUsedCallback for UsedLinks {
    fn setup_link_used<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            save(tx, Uuid::now_v7()).await?;
            let added = matches!(used.joined, SetupLinkJoined::Added(_));
            let seen = (used.tenant_id, used.link, used.account_id, added);
            self.uses.lock().await.push(seen);
            anyhow::ensure!(!self.refuse.swap(false, Ordering::SeqCst), "host refused");
            Ok(())
        })
    }
}

impl CallerPolicy for Host {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }
    fn allow<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        assert_eq!(call.caller.channel, Some(ActorChannel::Web));
        assert_eq!(call.person_add, Some(self.offer.via));
        Box::pin(async { Ok(Allowance::Allowed) })
    }
}

impl ChangeConsumer for Host {
    fn name(&self) -> &str {
        "setup_host"
    }
    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            for event in events.iter().filter(|event| event.kind == "person.added") {
                let PersonAddVia::SetupLink { id, .. } = self.offer.via else {
                    anyhow::bail!("setup offer")
                };
                assert_eq!(event.metadata["setup_link"], json!(id));
                assert_eq!(
                    event.actor.as_ref().context("actor")?.channel,
                    ActorChannel::Web
                );
                save(tx, id).await?;
                anyhow::ensure!(
                    !self.consumer_refuse.load(Ordering::SeqCst),
                    "consumer refused"
                );
            }
            Ok(())
        })
    }
}

async fn fixture(db: &TestDatabase) -> Result<(IdentityDriver, Arc<UsedLinks>, Uuid, Uuid)> {
    let used = Arc::new(UsedLinks::default());
    let driver = IdentityDriver::hosted(db, ClaimsConfig::default(), Some(used.clone())).await?;
    let account = driver
        .account_store()
        .check_password(None, "alice", &Secret::from("test-password".to_owned()))
        .await?;
    let account = Uuid::parse_str(&account.context("alice")?)?;
    let org = Uuid::now_v7();
    driver.create_org(org, "offer-org").await?;
    create_host_rows(driver.state()).await?;
    Ok((driver, used, org, account))
}

fn offer(org: Uuid, role: OrgRole) -> NewSetupLink {
    NewSetupLink::builder()
        .tenant_id(org)
        .role(role)
        .email(Some(" Alice@EXAMPLE.com ".to_owned()))
        .build()
}

fn request(org: Uuid, account: Uuid, link: Uuid, revision: i32) -> SetupLinkAcceptance {
    SetupLinkAcceptance::builder()
        .tenant_id(org)
        .account_id(account)
        .link(link)
        .revision(revision)
        .channel(ActorChannel::Web)
        .build()
}

async fn check_offer_view(
    driver: &IdentityDriver,
    org: Uuid,
    account: Uuid,
    id: Uuid,
) -> Result<()> {
    let other = Uuid::now_v7();
    driver.create_org(other, "other-offer-org").await?;
    let bob = driver
        .account_store()
        .check_password(None, "bob", &Secret::from("test-password".to_owned()))
        .await?;
    let bob = Uuid::parse_str(&bob.context("bob")?)?;
    let read = begin_read(driver.state().database.connection()).await?;
    assert!(matches!(
        read_setup_link_in(&read, driver.state(), other, id, Some(account)).await,
        Err(SetupLinkError::NotFound)
    ));
    for (account, eligible) in [
        (Some(account), true),
        (None, false),
        (Some(bob), false),
        (Some(Uuid::now_v7()), false),
    ] {
        let view = read_setup_link_in(&read, driver.state(), org, id, account).await?;
        assert_eq!((view.revision, view.role), (1, OrgRole::Member));
        assert!(!view.ended);
        assert_eq!(view.can_accept_without_code, eligible);
    }
    read.commit().await?;
    Ok(())
}

async fn save(tx: &DatabaseTransaction, id: Uuid) -> Result<()> {
    tx.execute(
        &Query::insert()
            .into_table(TestHostRows::Table)
            .columns([TestHostRows::Id])
            .values_panic([id.into()])
            .to_owned(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn setup_link_accept_in_host_write_commits_person_and_host_effects_together() -> Result<()> {
    with_database(async |db| {
        let (driver, used, org, account) = fixture(db).await?;
        let link = create_setup_link(driver.state(), offer(org, OrgRole::Member)).await?;
        let host = Arc::new(Host {
            offer: PersonAddOffer {
                account,
                role: OrgRole::Member,
                via: PersonAddVia::SetupLink {
                    id: link.id,
                    revision: link.revision,
                },
            },
            consumer_refuse: AtomicBool::new(false),
        });
        check_offer_view(&driver, org, account, link.id).await?;
        let (rules, _) = setup_link_rule(host.offer);
        let state = driver.host_state(host.clone(), rules)?;
        for consumer_refuse in [true, false] {
            host.consumer_refuse
                .store(consumer_refuse, Ordering::SeqCst);
            let tx = state.database.begin_write().await?;
            let outcome = accept_setup_link_in_transaction(
                &state,
                &tx,
                request(org, account, link.id, link.revision),
            )
            .await?;
            let seen = used.uses.lock().await.pop();
            assert_eq!(seen, Some((org, link.id, account, true)));
            let result = state
                .library
                .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
                .await;
            assert_eq!(result.is_err(), consumer_refuse);
            let read = begin_read(state.database.connection()).await?;
            let view = read_setup_link_in(&read, &state, org, link.id, Some(account)).await?;
            assert_eq!(view.ended, !consumer_refuse);
            read.commit().await?;
            let rows = 2 * i64::from(!consumer_refuse);
            assert_eq!(host_row_count(&state).await?, rows);
        }
        let events = wait_for_events(state.database.connection(), 1, |event| {
            event.tenant_id == Some(org) && event.kind == "person.added"
        })
        .await?;
        assert_eq!(events.len(), 1);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn setup_link_accept_by_org_id_answers_not_found_for_used_link_or_dead_code() -> Result<()> {
    with_database(async |db| {
        let (driver, _, org, account) = fixture(db).await?;
        let mut state = driver.state().clone();
        // The confirm-link route answers only where its email is set up.
        state.confirm_link_email = ConfirmLinkEmail(true);
        let state = &state;
        let link = create_setup_link(state, offer(org, OrgRole::Member)).await?;
        let holder = create_browser_session(state, "bob").await?;
        let key = Uuid::now_v7().to_string();
        let code = confirm_code(state, link.id, token(&holder)?, &key).await?;
        let tx = state.database.begin_write().await?;
        let accepted = request(org, account, link.id, link.revision);
        let outcome = accept_setup_link_in_transaction(state, &tx, accepted).await?;
        let SetupLinkJoined::Added(person) = outcome.value.joined else {
            anyhow::bail!("the link adds alice");
        };
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        state
            .library
            .run_write(async |write| remove_person(write, &org.to_string(), &person.id).await)
            .await?;
        let former = create_browser_session(state, "alice").await?;
        let spent = [("Idempotency-Key", key.as_str())];
        for (session, code, headers) in [
            (&former, None, &[][..]),
            (&holder, Some(code.expose()), &spent[..]),
        ] {
            let response = auth_request_with_headers(
                state,
                (Method::POST, &format!("/namespaces/{org}/people")),
                json!({"setup_link": link.id, "revision": link.revision, "code": code}),
                Some(token(session)?),
                headers,
            )
            .await?;
            let body = response_json(response, StatusCode::NOT_FOUND).await?;
            assert_eq!(body["code"], "not_found.generic");
        }
        driver.finish().await
    })
    .await
}

/// Asks for a confirm link and reads the code its email would carry.
async fn confirm_code(
    state: &AuthState,
    link: Uuid,
    bearer: &str,
    key: &str,
) -> Result<Secret<String>> {
    let response = auth_request_with_headers(
        state,
        (
            Method::POST,
            &format!("/me/setup-links/{link}/confirm-links"),
        ),
        json!({}),
        Some(bearer),
        &[("Idempotency-Key", key)],
    )
    .await?;
    anyhow::ensure!(response.status() == StatusCode::OK);
    let events = wait_for_events(state.database.connection(), 1, |event| {
        event.kind == "setup_links.confirm_link"
    })
    .await?;
    let confirm = events[0].refs.record.as_ref().context("confirm record")?.id;
    let read = begin_read(state.database.connection()).await?;
    let hash_key = state.identity.hash_key();
    let send = confirm_link_send_in(&read, &hash_key, confirm, SystemTime::now()).await?;
    let code = send.context("owed confirm email")?.code;
    read.commit().await?;
    Ok(code)
}

/// Invites one person from the effect of its Approval.
struct InviteKind {
    auth: AuthState,
    fails: AtomicBool,
    given: Mutex<Vec<Uuid>>,
    people: bool,
    /// Another organization to give the link in, in place of the request's.
    elsewhere: Option<Uuid>,
}

impl InviteKind {
    fn new(driver: &IdentityDriver) -> Self {
        Self {
            auth: driver.state().clone(),
            fails: AtomicBool::new(false),
            given: Mutex::default(),
            people: true,
            elsewhere: None,
        }
    }
}

impl HostRequestKind for InviteKind {
    fn name(&self) -> &'static str {
        "test.invite"
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn changes_people(&self) -> bool {
        self.people
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![KindDecision {
            operation: KindOperation::Approve,
            label: message!(messages, "test-invite"),
            required_parts: Vec::new(),
        }]
    }

    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, Result<Option<Uuid>>> {
        ready(Ok(Some(ask.sponsor))).boxed()
    }

    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<Option<Refusal>>> {
        ready(Ok(None)).boxed()
    }

    fn effect<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        async move {
            let tenant = self.elsewhere.unwrap_or(decision.decider.tenant_id);
            let link = offer(tenant, OrgRole::Member);
            let given = give_setup_link(&self.auth, write, link).await?;
            self.given.lock().await.push(given.id);
            anyhow::ensure!(!self.fails.swap(false, Ordering::SeqCst), "host failed");
            Ok(())
        }
        .boxed()
    }
}

#[tokio::test]
async fn approve_request_gives_no_setup_link_in_another_organization() -> Result<()> {
    with_database(async |db| {
        let (driver, _, other, account) = fixture(db).await?;
        let kind = InviteKind {
            elsewhere: Some(other),
            ..InviteKind::new(&driver)
        };
        refuses_to_give(&driver, account, kind).await
    })
    .await
}

#[tokio::test]
async fn approve_request_commits_readable_setup_link() -> Result<()> {
    with_database(async |db| {
        let (driver, _, org, account) = fixture(db).await?;
        let kind = Arc::new(InviteKind::new(&driver));
        let kinds: Vec<Arc<dyn HostRequestKind>> = vec![kind.clone()];
        let state = driver.state_with_kinds(Arc::new(AllowAll), RequestKinds::from(kinds))?;
        let (_, owner) = invite_owner(&state, account).await?;
        let owner_org = Uuid::parse_str(&owner.tenant_id)?;
        let request = ask_invite(&state, &owner, &owner.person_id).await?;
        approve(&state, &owner, &request).await?;
        let ids = kind.given.lock().await;
        let [id] = ids.as_slice() else {
            anyhow::bail!("expected one given setup link");
        };
        let read = begin_read(state.database.connection()).await?;
        let view = read_setup_link_in(&read, &state, owner_org, *id, Some(account)).await?;
        assert!(!view.ended);
        let _ = org;
        read.commit().await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn end_setup_links_scopes_revocation_to_owner_organization() -> Result<()> {
    with_database(async |db| {
        let (driver, _, org, _account) = fixture(db).await?;
        let mut state = driver.state().clone();
        state.confirm_link_email = ConfirmLinkEmail(true);
        let state = &state;
        let link = create_setup_link(state, offer(org, OrgRole::Member)).await?;
        let holder = create_browser_session(state, "bob").await?;
        let key = Uuid::now_v7().to_string();
        let confirm = confirm_code(state, link.id, token(&holder)?, &key).await?;
        let bob = token_sub(&holder)?;
        let other = Uuid::now_v7();
        driver.create_org(other, "other-offer-org").await?;
        for (tenant, expected) in [(other, Ok(())), (org, Err("not_found.generic"))] {
            let tx = state.database.begin_write().await?;
            lock_tenant_for_person_change(&tx, &tenant.to_string()).await?;
            end_setup_links_in(&tx, state, tenant, &[link.id]).await?;
            let found = read_setup_link_by_confirm_code_in(&tx, state, org, bob, &confirm).await;
            assert_eq!(found.map(drop).map_err(|error| error.code()), expected);
            tx.commit().await?;
        }
        driver.finish().await
    })
    .await
}

async fn refuses_to_give(driver: &IdentityDriver, account: Uuid, kind: InviteKind) -> Result<()> {
    let kind = Arc::new(kind);
    let kinds: Vec<Arc<dyn HostRequestKind>> = vec![kind.clone()];
    let state = driver.state_with_kinds(Arc::new(AllowAll), RequestKinds::from(kinds))?;
    let (_, owner) = invite_owner(&state, account).await?;
    let request = ask_invite(&state, &owner, &owner.person_id).await?;
    assert!(approve(&state, &owner, &request).await.is_err());
    assert!(kind.given.lock().await.is_empty());
    Ok(())
}

async fn approve(
    state: &AuthState,
    caller: &Caller,
    request: &str,
) -> Result<(), PersonRequestError> {
    let input = RequestApproval::default();
    state
        .library
        .run_write(async |w| approve_request_in_namespace(w, caller, request, input).await)
        .await
        .map(drop)
}

async fn invite_owner(state: &AuthState, account: Uuid) -> Result<(Uuid, Caller)> {
    let details = TenantDetails::new("Invites".to_owned(), "invites".to_owned().try_into()?)?;
    let created = create_org(
        state,
        NewOrg {
            creator: account,
            channel: ActorChannel::Web,
            details,
            first_space: None,
        },
    )
    .await?;
    let org = Uuid::parse_str(&created.tenant.id)?;
    let owner = Caller::builder()
        .person_id(created.person.id)
        .tenant_id(created.tenant.id)
        .tenant_kind(TenantKind::Org)
        .org_role(None)
        .agent(None)
        .agent_sign_in_id(None)
        .channel(Some(ActorChannel::Web))
        .build();
    Ok((org, owner))
}

async fn ask_invite(state: &AuthState, owner: &Caller, to: &str) -> Result<String> {
    let ask = AskHostRequest {
        kind: "test.invite".into(),
        space: None,
        to: to.to_owned(),
        target: None,
        words: HostRequestWords::Approval {
            action: "Invite one person".into(),
            values: Vec::new(),
            meanwhile: None,
        },
        task_id: None,
        blocking: None,
    };
    let library = &state.library;
    let asked = library
        .run_write(async |w| ask_request(w, owner, ask).await)
        .await?;
    Ok(asked.request.details.id)
}
