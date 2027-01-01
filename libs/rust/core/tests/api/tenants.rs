use lorebay_core::StorageOrigin;
use lorebay_http::PageSizes;
use lorebay_types::Clock;
mod agent_controls;
mod agent_removal_reruns;
mod space_role_caps;

use std::mem::take;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, FixedOffset, TimeDelta, Utc};

use anyhow::Context;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AgentMembershipError, Allowance, AuditLog, CallContext, CallOperation, Caller,
    CallerError, CallerPolicy, CallerResolver, ConnectStep, CreatedTask, GoalHealthValue,
    GoalVerdict, JoinPromptRequest, LibraryState, ListedSpace, MEMBER_FORMER_OWNER_RETURNED,
    NewFinding, NewGoalUpdate, NewSpace, NewTenant, NotificationObjectKind,
    NotificationReadCandidate, NotificationReadDecision, OrgRole, PageOptions, PeopleListOptions,
    PeopleSort, Person, PersonAddOffer, PersonAddVia, PersonDetails, PersonError, Preview,
    PursuitTarget, Refusal, RefusalKind, RemovalConfirmation, Settings, SetupLinkSpaceOffer,
    SpaceAccessError, SpaceAdders, SpaceChanges, SpaceError, SpaceGoalHealth, SpaceHoldScope,
    SpaceInputError, SpaceJoinPrompt, SpaceMemberError, SpaceRole, SpaceRoleCapInput,
    SpaceVisibility, Tenant, TenantDetails, TenantError, TenantInputError, TenantKind, TenantSlug,
    ToolNaming, Write, WriteAsk, WriteOperation, WriteScope, WriteSubject, active_open_space_ids,
    active_space_count_in, add_finding, add_goal_update, add_person, add_person_from_setup_link,
    add_setup_link_spaces_in, add_space_member, archive_space, change_person, change_space,
    change_space_hold, change_space_role_cap, change_tenant, count_private_spaces,
    create_space_as_owner, create_tenant, default_entitlements, delete_space, delete_tenant,
    first_connect_tool_named_at, get_space_join_prompt_for_tool, list_directory_people,
    list_namespace_tasks, list_people, list_spaces, lock_tenant_for_rename, people_in_tenant,
    person_by_id, preview_add_member, private_space_ids_in, pursue_goal, read_namespace,
    read_notifications_in, read_role, read_space, release_tenant_slug, remove_person,
    resolve_space, restore_space, set_goal, tenant_slug_availability, tenants_by_id,
    tenants_by_slug, tenants_without_creator,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{ErasureCause, PurgeClass, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::{Alias, ColumnDef, Expr, ExprTrait, Func, Query, Table};
use sea_orm::{
    ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DbBackend, TransactionTrait,
};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use super::agent_file_stores::erase_storage_scope;
use super::helpers::messages as hold_messages;
use super::helpers::{
    FIRST_TENANT_ID, Fixture, Gates, OTHER_TENANT_ID, PERSON_ID, Pause, Records, RefuseRead,
    SECOND_TENANT_ID, SPACE, TENANT_ID, TIMEOUT, TestCallerResolver, change_space_member_role,
    new_space, next_pid, org_member, page, spawn_tenant, uid, wait_for_events, with_postgres,
    with_sqlite,
};
use super::isolation::other_tenant;
use super::person_requests::archive_requests;
use super::space_hold::hold_for_review;

#[tokio::test]
async fn create_tenant_refuses_duplicate_slug_when_creates_race() {
    with_postgres(async |fixture| {
        let held = Pause::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let winner = Caller {
            tenant_id: FIRST_TENANT_ID.to_owned(),
            ..fixture.person.clone()
        };
        let creating = spawn_tenant(first, winner.clone());
        held.reached().await;
        let (second, mut pid) = fixture.state_reporting_pid();
        let loser = Caller {
            tenant_id: SECOND_TENANT_ID.to_owned(),
            ..fixture.person.clone()
        };
        let duplicate = spawn_tenant(second, loser);
        fixture
            .wait_for_slug_lock(next_pid(&mut pid).await, "acme")
            .await;
        held.release();
        let tenant = creating.await.unwrap().unwrap();
        let TenantError::SlugTaken { suggestion } = duplicate.await.unwrap().unwrap_err() else {
            panic!("expected a refused slug with a suggestion");
        };
        let transaction = fixture.database.begin().await.unwrap();
        let read = tenants_by_slug(&transaction, &["acme".to_owned()])
            .await
            .unwrap();
        assert_eq!(read["acme"].id, winner.tenant_id);
        assert_eq!(read["acme"].name, "Acme");
        assert_eq!(
            read["acme"].creator_person_id,
            Some(winner.person_id.clone())
        );
        assert_eq!(read["acme"].created_at, tenant.created_at);
        assert!(tenant.created_at > 0);
        let ids = tenants_by_id(
            &transaction,
            &[winner.tenant_id, SECOND_TENANT_ID.to_owned()],
        )
        .await
        .unwrap();
        assert_eq!(ids.len(), 1);
        assert_ne!(suggestion, "acme");
        let availability = tenant_slug_availability(
            &transaction,
            &suggestion.try_into().unwrap(),
            TenantKind::Org,
            lorebay_core::Settings::default().new_name_tries,
        )
        .await
        .unwrap();
        assert!(availability.available);
        assert!(availability.suggestion.is_none());
        transaction.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn tenant_keeps_old_slugs_and_takes_one_back() {
    for kind in [TenantKind::Org, TenantKind::Personal] {
        let scenario =
            async |fixture: &Fixture| verify_kept_tenant_slugs(fixture, kind).await.unwrap();
        with_sqlite(async |fixture, _| scenario(fixture).await).await;
        with_postgres(scenario).await;
    }
}

async fn verify_kept_tenant_slugs(fixture: &Fixture, kind: TenantKind) -> anyhow::Result<()> {
    let created = create(fixture, FIRST_TENANT_ID, "Acme", "acme").await?;
    rename_as(fixture, &created.id, "acme-hq", kind).await?;
    assert_slugs_held(fixture, &created.id, kind).await?;
    assert!(matches!(
        create(fixture, SECOND_TENANT_ID, "Other", "acme").await,
        Err(TenantError::SlugTaken { .. })
    ));
    let reclaimed = rename_as(fixture, &created.id, "acme", kind).await?;
    assert_eq!(reclaimed.slug, "acme");
    assert_eq!(reclaimed.id, created.id);
    assert_eq!(reclaimed.created_at, created.created_at);
    assert_slugs_held(fixture, &created.id, kind).await?;
    if kind == TenantKind::Personal {
        let transaction = fixture.database.begin().await?;
        let current = lock_tenant_for_rename(&transaction, &created.id).await?;
        release_tenant_slug(&transaction, &current, "acme-hq").await?;
        transaction.commit().await?;
        create(fixture, SECOND_TENANT_ID, "Other", "acme-hq").await?;
    }
    assert_long_slug_suggestion(fixture, kind).await?;
    Ok(())
}

async fn assert_slugs_held(
    fixture: &Fixture,
    tenant: &str,
    kind: TenantKind,
) -> anyhow::Result<()> {
    let transaction = fixture.database.begin().await?;
    let slugs = ["acme".to_owned(), "acme-hq".to_owned()];
    let found = tenants_by_slug(&transaction, &slugs).await?;
    for slug in slugs {
        assert_eq!(found[&slug].id, tenant);
        let slug = TenantSlug::try_from(slug)?;
        let availability = tenant_slug_availability(
            &transaction,
            &slug,
            kind,
            lorebay_core::Settings::default().new_name_tries,
        )
        .await?;
        assert!(!availability.available);
    }
    transaction.commit().await?;
    Ok(())
}

#[tokio::test]
async fn tenant_keeps_only_so_many_old_slugs() {
    let scenario = async |fixture: &Fixture| {
        create(fixture, FIRST_TENANT_ID, "Acme", "acme")
            .await
            .unwrap();
        for number in 1..=Settings::default().spaces.old_names_kept.get() {
            let slug = format!("acme-{number}");
            rename(fixture, FIRST_TENANT_ID, &slug).await.unwrap();
        }
        let refused = rename(fixture, FIRST_TENANT_ID, "acme-hq").await;
        assert_eq!(refused.unwrap_err().code(), "tenant.slug_limit");
        rename(fixture, FIRST_TENANT_ID, "acme").await.unwrap();
    };
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
    with_postgres(scenario).await;
}

#[tokio::test]
async fn tenant_operations_keep_explicit_ids_and_actor_attribution() {
    let scenario = async |fixture: &Fixture| {
        let creator = Uuid::now_v7().to_string();
        assert_ne!(creator, fixture.person.person_id);
        assert_ne!(FIRST_TENANT_ID, fixture.person.tenant_id);
        for (operation, slug) in [
            (WriteOperation::CreateTenant, "acme"),
            (WriteOperation::ChangeTenant, "acme-hq"),
        ] {
            let input = NewTenant::builder()
                .kind(TenantKind::Org)
                .creator_account_id(None)
                .id(FIRST_TENANT_ID)
                .creator_person_id(creator.clone())
                .details(details("Acme", slug).unwrap())
                .build();
            let transaction = fixture.database.begin().await.unwrap();
            let outcome = fixture
                .state
                .run_write_in_transaction(&transaction, async |write| {
                    apply_tenant_operation(write, &fixture.person, input, operation).await
                })
                .await
                .unwrap();
            assert_eq!(outcome.value.id, FIRST_TENANT_ID);
            assert_eq!(
                outcome.value.creator_person_id.as_deref(),
                Some(creator.as_str())
            );
            assert_eq!(outcome.value.slug, slug);
            assert_eq!(outcome.records.len(), 1);
            let record = &outcome.records[0];
            assert_eq!(record.operation, operation);
            assert!(record.space_id.is_none());
            let actor = record.caller.as_ref().unwrap();
            assert_eq!(actor.person_id, fixture.person.person_id);
            assert_eq!(actor.tenant_id, fixture.person.tenant_id);
            assert_eq!(actor.agent, fixture.person.agent);
            transaction.commit().await.unwrap();
            assert_tenant_readback(fixture, &outcome.value)
                .await
                .unwrap();
        }
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn tenant_operations_refuse_agent_callers_without_changing_tenants() {
    with_postgres(async |fixture| assert_agent_refuses_tenants(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_agent_refuses_tenants(fixture).await.unwrap()).await;
}

async fn assert_agent_refuses_tenants(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let original = create(fixture, FIRST_TENANT_ID, "Acme", "acme").await?;
    let (agent, state) = (Some(&fixture.agent), &fixture.state);
    let new = new_tenant(SECOND_TENANT_ID, "Forbidden", "forbidden")?;
    let e1 = state
        .run_write(async |w| create_tenant(w, agent, new).await)
        .await
        .err()
        .context("create accepted")?;
    let ch = details("Forbidden", "forbidden")?;
    let e2 = state
        .run_write(async |w| change_tenant(w, agent, FIRST_TENANT_ID, ch, TenantKind::Org).await)
        .await
        .err()
        .context("change accepted")?;
    let reg = &fixture.registry;
    let e3 = state
        .run_write(async |w| delete_tenant(w, agent, FIRST_TENANT_ID, TenantKind::Org, reg).await)
        .await
        .err()
        .context("delete accepted")?;
    for err in [e1, e2, e3] {
        assert!(matches!(
            err,
            TenantError::Caller(CallerError::PersonRequired)
        ));
    }
    assert_tenant_readback(fixture, &original).await?;
    let tx = fixture.database.begin().await?;
    assert!(
        tenants_by_id(&tx, &[SECOND_TENANT_ID.to_owned()])
            .await?
            .is_empty()
    );
    let tries = lorebay_core::Settings::default().new_name_tries;
    let slug = "forbidden".to_owned().try_into()?;
    assert!(
        tenant_slug_availability(&tx, &slug, TenantKind::Org, tries)
            .await?
            .available
    );
    tx.commit().await?;
    Ok(())
}

fn details(name: &str, slug: &str) -> Result<TenantDetails, TenantInputError> {
    TenantDetails::new(name.to_owned(), slug.to_owned().try_into()?)
}

fn new_tenant(id: &str, name: &str, slug: &str) -> Result<NewTenant, TenantInputError> {
    Ok(NewTenant::builder()
        .kind(TenantKind::Org)
        .creator_account_id(None)
        .id(id)
        .details(details(name, slug)?)
        .creator_person_id(Some(PERSON_ID.to_owned()))
        .build())
}

pub(super) async fn create(
    fixture: &Fixture,
    id: &str,
    name: &str,
    slug: &str,
) -> Result<Tenant, TenantError> {
    fixture
        .state
        .run_write(async |write| create_tenant(write, None, new_tenant(id, name, slug)?).await)
        .await
}

async fn rename(fixture: &Fixture, id: &str, slug: &str) -> Result<Tenant, TenantError> {
    rename_as(fixture, id, slug, TenantKind::Org).await
}

async fn rename_as(
    fixture: &Fixture,
    id: &str,
    slug: &str,
    kind: TenantKind,
) -> Result<Tenant, TenantError> {
    fixture
        .state
        .run_write(async |write| change_tenant(write, None, id, details("Acme", slug)?, kind).await)
        .await
}

async fn assert_long_slug_suggestion(fixture: &Fixture, kind: TenantKind) -> anyhow::Result<()> {
    let stem = "a".repeat(60);
    let slug = format!("{stem}-aa");
    assert_eq!(slug.len(), 63);
    create(fixture, OTHER_TENANT_ID, "Long slug", &slug).await?;
    let transaction = fixture.database.begin().await?;
    let taken = tenant_slug_availability(
        &transaction,
        &slug.try_into()?,
        kind,
        lorebay_core::Settings::default().new_name_tries,
    )
    .await?;
    assert!(!taken.available);
    let suffix = match kind {
        TenantKind::Org => "-hq",
        TenantKind::Personal => "-2",
    };
    assert_eq!(
        taken.suggestion.as_deref(),
        Some(format!("{stem}{suffix}").as_str())
    );
    let suggestion = taken
        .suggestion
        .ok_or_else(|| anyhow::anyhow!("expected a suggestion"))?;
    let valid = TenantSlug::try_from(suggestion)?;
    let free = tenant_slug_availability(
        &transaction,
        &valid,
        kind,
        lorebay_core::Settings::default().new_name_tries,
    )
    .await?;
    assert!(free.available);
    assert!(free.suggestion.is_none());
    transaction.commit().await?;
    Ok(())
}

async fn assert_tenant_readback(fixture: &Fixture, expected: &Tenant) -> anyhow::Result<()> {
    let transaction = fixture.database.begin().await?;
    let tenants = tenants_by_id(&transaction, from_ref(&expected.id)).await?;
    let actual = &tenants[&expected.id];
    assert_eq!(actual.id, expected.id);
    assert_eq!(actual.name, expected.name);
    assert_eq!(actual.slug, expected.slug);
    assert_eq!(actual.creator_person_id, expected.creator_person_id);
    assert_eq!(actual.created_at, expected.created_at);
    transaction.commit().await?;
    Ok(())
}

async fn apply_tenant_operation(
    write: &mut Write<'_>,
    caller: &Caller,
    input: NewTenant,
    operation: WriteOperation,
) -> Result<Tenant, TenantError> {
    if operation == WriteOperation::CreateTenant {
        return create_tenant(write, Some(caller), input).await;
    }
    change_tenant(
        write,
        Some(caller),
        &input.id,
        input.details,
        TenantKind::Org,
    )
    .await
}

#[tokio::test]
async fn tenants_without_creator_finds_the_creatorless_tenant() {
    async fn scenario(fixture: &Fixture) {
        let mut input = new_tenant(FIRST_TENANT_ID, "Bootstrap", "bootstrap-org").unwrap();
        input.creator_person_id = None;
        let created = fixture
            .state
            .run_write(async |write| create_tenant(write, None, input).await)
            .await
            .unwrap();
        create(fixture, SECOND_TENANT_ID, "Personal", "personal-org")
            .await
            .unwrap();
        let transaction = fixture.database.begin().await.unwrap();
        use sea_orm::{
            ConnectionTrait,
            sea_query::{Alias, Expr, ExprTrait, Query},
        };
        let ids =
            [TENANT_ID, FIRST_TENANT_ID, SECOND_TENANT_ID].map(|id| Uuid::parse_str(id).unwrap());
        let rows = transaction
            .query_all(
                Query::select()
                    .expr(Expr::col(Alias::new("deleted_at")).is_null())
                    .from(Alias::new("space_tenant"))
                    .and_where(Expr::col(Alias::new("id")).is_in(ids)),
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), ids.len());
        assert!(
            rows.iter()
                .all(|row| row.try_get_by_index::<bool>(0).unwrap())
        );
        let error = lorebay_core::person_by_id(&transaction, OTHER_TENANT_ID, PERSON_ID)
            .await
            .unwrap_err();
        assert!(matches!(error, TenantError::NotFound));
        assert_eq!(error.code(), "not_found.generic");
        let tenants = tenants_without_creator(&transaction).await.unwrap();
        assert_eq!(tenants.len(), 1);
        assert_eq!(tenants[0].id, created.id);
        assert_eq!(tenants[0].name, created.name);
        assert_eq!(tenants[0].slug, created.slug);
        assert_eq!(tenants[0].created_at, created.created_at);
        assert_eq!(tenants[0].creator_person_id, None);
        transaction.commit().await.unwrap();
    }
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn active_open_space_ids_keep_held_spaces_in_input_order() {
    async fn scenario(fixture: &Fixture) -> anyhow::Result<()> {
        let (state, owner) = (&fixture.state, &fixture.person);
        let create = async |name: &str, visibility| -> anyhow::Result<String> {
            let input = NewSpace::new(name.to_owned(), None)?.with_visibility(visibility);
            Ok(create_space_as_owner(state, owner, input).await?.id)
        };
        let open = create("Open", SpaceVisibility::Open).await?;
        let held = create("Held", SpaceVisibility::Open).await?;
        let private = create("Private", SpaceVisibility::Private).await?;
        let archived = create("Archived", SpaceVisibility::Open).await?;
        let deleted = create("Deleted", SpaceVisibility::Open).await?;
        let foreign = read_space(state, &other_tenant(fixture).await, SPACE)
            .await?
            .id;
        hold_for_review(state, &owner.tenant_id, SpaceHoldScope::Space(uid(&held))).await?;
        super::helpers::archive_space_confirmed(state, owner, &archived).await?;
        super::helpers::archive_space_confirmed(state, owner, &deleted).await?;
        delete_space(state, owner, &deleted, true, Some("Deleted")).await?;

        let tx = fixture.database.begin().await?;
        let ids = [&held, &foreign, &archived, &open, &deleted, &private].map(|id| uid(id));
        assert_eq!(
            active_open_space_ids(&tx, uid(&owner.tenant_id), &ids).await?,
            [uid(&held), uid(&open)]
        );
        tx.commit().await?;
        Ok(())
    }
    with_postgres(async |fixture| scenario(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| scenario(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn private_space_ids_in_match_count_and_sort_by_id() {
    async fn scenario(fixture: &Fixture) -> anyhow::Result<()> {
        let (state, owner) = (&fixture.state, &fixture.person);
        let other = other_tenant(fixture).await;
        let create = async |c: &Caller, name: &str, v| -> anyhow::Result<Uuid> {
            let input = NewSpace::new(name.to_owned(), None)?.with_visibility(v);
            Ok(uid(&create_space_as_owner(state, c, input).await?.id))
        };
        create(owner, "Open", SpaceVisibility::Open).await?;
        let active = create(owner, "Private", SpaceVisibility::Private).await?;
        let archived = create(owner, "Archived", SpaceVisibility::Private).await?;
        let deleted = create(owner, "Deleted", SpaceVisibility::Private).await?;
        create(&other, "Other", SpaceVisibility::Private).await?;
        super::helpers::archive_space_confirmed(state, owner, &archived.to_string()).await?;
        super::helpers::archive_space_confirmed(state, owner, &deleted.to_string()).await?;
        delete_space(state, owner, &deleted.to_string(), true, Some("Deleted")).await?;
        let mut expected = vec![active, archived];
        expected.sort();
        let tx = fixture.database.begin().await?;
        let tenant = uid(&owner.tenant_id);
        let ids = private_space_ids_in(&tx, tenant).await?;
        let count = count_private_spaces(&tx, tenant).await?;
        assert_eq!(ids, expected);
        assert_eq!(ids.len(), usize::try_from(count)?);
        tx.commit().await?;
        Ok(())
    }
    with_postgres(async |fixture| scenario(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| scenario(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn add_setup_link_spaces_refuses_second_call_in_write() {
    with_postgres(async |fixture| add_spaces_twice(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| add_spaces_twice(fixture).await.unwrap()).await;
}

async fn add_spaces_twice(fixture: &Fixture) -> anyhow::Result<()> {
    let owner = &fixture.person;
    let mut offers = Vec::new();
    for slug in ["design", "launch"] {
        let input = NewSpace::new(slug.to_owned(), None)?;
        let space = create_space_as_owner(&fixture.state, owner, input).await?;
        let offer = SetupLinkSpaceOffer::builder()
            .space_id(Uuid::parse_str(&space.id)?)
            .role(SpaceRole::Contributor)
            .given_at(None)
            .given_by(Uuid::parse_str(owner.person_id())?);
        offers.push(offer.build());
    }
    let caller = Caller {
        person_id: Uuid::now_v7().to_string(),
        org_role: None,
        ..owner.clone()
    };
    let via = PersonAddVia::SetupLink {
        id: Uuid::now_v7(),
        revision: 1,
    };
    let join = PersonAddOffer::builder()
        .account(Uuid::now_v7())
        .role(OrgRole::Member)
        .via(via)
        .build();
    let details = PersonDetails::new("setup-join".to_owned(), "Setup join".to_owned())?;
    fixture
        .state
        .run_write(async |write| {
            write.ask_person_add_policy(&caller, via).await??;
            add_person_from_setup_link(write, &caller, details, join).await?;
            assert_eq!(
                add_setup_link_spaces_in(write, &offers[..1]).await?.len(),
                1
            );
            assert!(add_setup_link_spaces_in(write, &offers[1..]).await.is_err());
            anyhow::Ok(())
        })
        .await?;
    Ok(())
}

#[derive(Default)]
struct PersonWritePolicy {
    armed: AtomicBool,
    asks: AtomicUsize,
}

impl CallerPolicy for PersonWritePolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        caller: &'a lorebay_core::Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        lorebay_core::AllowAll.permissions(transaction, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        if matches!(call.operation, CallOperation::Write(_)) {
            self.asks.fetch_add(1, Ordering::SeqCst);
        }
        if self.armed.load(Ordering::SeqCst) {
            return ready(Ok(Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.policy_refused")
                    .sentence(Message::verbatim("Refused by test policy."))
                    .build(),
            )))
            .boxed();
        }
        ready(Ok(Allowance::Allowed)).boxed()
    }
}

#[tokio::test]
async fn person_removal_cancels_work_and_emits_event() {
    with_postgres(async |fixture| person_removal_checks(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| person_removal_checks(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn person_removal_excludes_erased_spaces() {
    with_postgres(async |fixture| person_removal_erased_check(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| person_removal_erased_check(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn person_history_keeps_identity_when_active_username_is_reused() {
    with_postgres(async |fixture| person_history(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| person_history(fixture).await.unwrap()).await;
}

struct RemovedAlice {
    state: LibraryState,
    records: Records,
    original: Person,
    removed: Person,
    observer: Caller,
    first: CreatedTask,
    request_id: String,
}

async fn seed_alice_space(
    fixture: &Fixture,
) -> anyhow::Result<(LibraryState, Records, Person, Caller, CreatedTask, String)> {
    use lorebay_core::{
        AskQuestion, NewKnowledgeEntry, PersonRequestContent, PersonRequestSource, ask_question,
        submit_person_request,
    };
    let records = Records::default();
    let state = fixture.recording_state(&records);
    create_space_as_owner(&state, &fixture.person, NewSpace::new("Team".into(), None)?).await?;
    let alice = PersonDetails::new("alice".into(), "Original Alice".into())?;
    let original = state
        .run_write(async |w| change_person(w, TENANT_ID, PERSON_ID, alice).await)
        .await?;
    let observer = history_observer(fixture, &state).await?;
    fixture.join_agent(&fixture.agent, SPACE).await;
    let first = fixture.task("Original identity").await;
    assert_eq!(
        read_namespace(&state, &fixture.person, SPACE).await?.id,
        TENANT_ID
    );
    let q = AskQuestion::builder()
        .to(fixture.person.person_id.clone())
        .question("Continue original work?")
        .task_id(Some(first.task_id.clone()))
        .wait(true)
        .build();
    state
        .run_write(async |w| ask_question(w, &fixture.agent, SPACE, q).await)
        .await?;
    let entry = NewKnowledgeEntry::new(
        "history-request".into(),
        None,
        "Review".into(),
        "Body".into(),
    )?;
    let content = PersonRequestContent::Create {
        entry,
        rationale: Some("Publish the guide".into()),
    };
    let src = PersonRequestSource::Task(super::helpers::target(&first));
    let req = state
        .run_write(async |w| submit_person_request(w, &fixture.agent, src, content).await)
        .await?;
    Ok((
        state,
        records,
        original,
        observer,
        first,
        req.person_request.details.id,
    ))
}

async fn seed_removed_alice(fixture: &Fixture) -> anyhow::Result<RemovedAlice> {
    let (state, records, original, observer, first, request_id) = seed_alice_space(fixture).await?;
    let removed = state
        .run_write(async |w| remove_person(w, TENANT_ID, PERSON_ID).await)
        .await?;
    Ok(RemovedAlice {
        state,
        records,
        original,
        removed,
        observer,
        first,
        request_id,
    })
}

async fn person_removal_erased_check(fixture: &Fixture) -> anyhow::Result<()> {
    let (state, records, _, _, _, _) = seed_alice_space(fixture).await?;
    let erased = create_space_as_owner(
        &state,
        &fixture.person,
        NewSpace::new("Erased".into(), None)?,
    )
    .await?;
    fixture.join_agent(&fixture.agent, &erased.id).await;
    super::helpers::new_task_in_space(&state, &fixture.agent, &erased.id, "Erased work").await;
    let erased_space_id = erased.id.parse()?;
    let tx = fixture.database.begin().await?;
    erase_storage_scope(
        &tx,
        Scope {
            kind: ScopeKind::Space,
            id: erased_space_id,
        },
        TENANT_ID,
        ErasureCause::Deletion,
    )
    .await;
    tx.commit().await?;
    let _ = state
        .run_write(async |w| remove_person(w, TENANT_ID, PERSON_ID).await)
        .await?;
    let locked = records.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
    let last = locked.last().context("person removal records")?;
    assert!(
        last.iter()
            .all(|row| row.refs.iter().all(|r| r.space_id != Some(erased_space_id))),
        "departures leave the deleted space outside the write"
    );
    Ok(())
}

async fn person_removal_checks(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{
        FactsReader, PersonRequestStatus, TaskState, moment_facts, read_person_request_by_id,
        read_task_by_id,
    };
    let seeded = seed_removed_alice(fixture).await?;
    let (state, records, observer, first) = (
        &seeded.state,
        &seeded.records,
        &seeded.observer,
        &seeded.first,
    );
    assert!(!seeded.removed.left);
    assert_eq!(
        read_task_by_id(state, observer, first.task_id.expose(), None)
            .await?
            .task
            .state,
        TaskState::Canceled
    );
    let (withdrawn, _) = read_person_request_by_id(state, observer, &seeded.request_id).await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        withdrawn.details.reason.as_deref(),
        Some("Original Alice was removed from Team")
    );
    let events =
        super::helpers::wait_for_events(&fixture.database, 1, |e| e.kind == "person.removed")
            .await?;
    let removal = events
        .iter()
        .rev()
        .find(|e| e.kind == "person.removed")
        .context("person removal event")?;
    assert_eq!(
        removal.metadata["canceled_tasks"],
        serde_json::json!([first.key])
    );
    assert_eq!(
        removal.metadata["canceled_task_spaces"],
        serde_json::json!([{ "space_id": first.space_id.to_string(), "key": first.key }])
    );
    let reader = FactsReader::Audit {
        tenant_id: TENANT_ID.parse()?,
    };
    let facts = moment_facts(&fixture.database, &reader, &[removal.id]).await?;
    assert_eq!(
        facts
            .get(&removal.id)
            .and_then(|n| n.get(&first.space_id))
            .map(String::as_str),
        Some("Team")
    );
    assert_removed_space_refused(state, &fixture.person, records).await?;
    assert_repeated_removal(state, fixture, &seeded.removed).await?;
    assert_person_tasks(fixture, observer, &[(&first.key, "Original Alice")]).await
}

async fn person_history(fixture: &Fixture) -> anyhow::Result<()> {
    let seeded = seed_removed_alice(fixture).await?;
    let (state, observer) = (&seeded.state, &seeded.observer);
    let id = Uuid::now_v7().to_string();
    let replacement = state
        .run_write(async |w| {
            add_person(
                w,
                TENANT_ID,
                TenantKind::Org,
                &id,
                PersonDetails::new("alice".into(), "Replacement Alice".into())?,
            )
            .await
        })
        .await?;
    let caller = Caller {
        account_id: None,
        person_id: id.clone(),
        agent: Some(lorebay_core::AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Replacement agent".into(),
        }),
        ..fixture.agent.clone()
    };
    assert_person_membership(state, fixture, &id, observer).await?;
    fixture.join_agent(&caller, SPACE).await;
    let second = super::helpers::new_task(state, &caller, "Replacement identity").await;
    assert_person_tasks(fixture, observer, &[(&second.key, "Replacement Alice")]).await?;
    assert_preserved_history(
        state,
        fixture,
        &seeded.original,
        &seeded.removed,
        &replacement,
    )
    .await?;
    restore_explicit_history(state, fixture, &seeded.original, &replacement, observer).await?;
    rejoin_original_history(fixture, state, observer, &seeded.first, &second).await?;
    assert_default_directory_people(state, observer).await?;
    assert_partial_person_index(fixture).await?;
    mixed_membership_removal(fixture, &replacement.id).await
}

async fn history_observer(fixture: &Fixture, state: &LibraryState) -> anyhow::Result<Caller> {
    let id = Uuid::now_v7().to_string();
    let person = add_identity(state, TENANT_ID, TenantKind::Org, &id).await?;
    add_space_member(
        state,
        &fixture.person,
        SPACE,
        &person.username,
        SpaceRole::Contributor,
    )
    .await?;
    change_space_member_role(
        state,
        &fixture.person,
        SPACE,
        &person.username,
        SpaceRole::Owner,
    )
    .await?;
    Ok(Caller {
        person_id: id,
        ..fixture.person.clone()
    })
}

async fn rejoin_original_history(
    fixture: &Fixture,
    state: &LibraryState,
    observer: &Caller,
    first: &CreatedTask,
    second: &CreatedTask,
) -> anyhow::Result<()> {
    add_space_member(state, observer, SPACE, "alice", SpaceRole::Contributor).await?;
    change_space_member_role(state, observer, SPACE, "alice", SpaceRole::Owner).await?;
    assert_eq!(fixture.read(first).await.task.person, "Original Alice");
    assert_eq!(fixture.read(second).await.task.person, "Replacement Alice");
    Ok(())
}

async fn assert_default_directory_people(
    state: &LibraryState,
    observer: &Caller,
) -> anyhow::Result<()> {
    for sort in [PeopleSort::Name, PeopleSort::Role] {
        let mut opts = PeopleListOptions::builder()
            .sort(sort)
            .page(PageOptions::new(Some(1), None, PageSizes::default())?)
            .build();
        let first_page = list_directory_people(state, observer, opts.clone()).await?;
        assert_eq!(first_page.total, 2);
        assert_eq!(first_page.items.len(), 1);
        assert_eq!(first_page.items[0].person.name, "Alex");
        assert_eq!(first_page.items[0].role, None);
        assert_eq!(first_page.items[0].agents, 0);
        opts.page.cursor = Some(first_page.next_cursor.context("expected next cursor")?);
        let second_page = list_directory_people(state, observer, opts).await?;
        assert_eq!(second_page.total, 2);
        assert_eq!(second_page.items.len(), 1);
        assert_eq!(second_page.items[0].person.name, "Original Alice");
        assert_eq!(second_page.items[0].role, None);
        assert_eq!(second_page.items[0].agents, 0);
        assert_eq!(second_page.next_cursor, None);
    }
    let filtered = list_directory_people(
        state,
        observer,
        PeopleListOptions::builder()
            .role(Some(OrgRole::Admin))
            .page(page())
            .build(),
    )
    .await?;
    assert!(filtered.items.is_empty());
    assert_eq!(filtered.total, 0);
    assert_eq!(filtered.next_cursor, None);
    assert_people_prepare_precedence(state, observer).await
}

async fn assert_people_prepare_precedence(
    state: &LibraryState,
    observer: &Caller,
) -> anyhow::Result<()> {
    let no_space_agent = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Unspaced agent".into(),
        }),
        ..observer.clone()
    };
    let bad_cursor = PeopleListOptions::builder()
        .page(PageOptions::new(
            Some(1),
            Some("invalid".into()),
            PageSizes::default(),
        )?)
        .build();
    assert!(matches!(
        list_directory_people(state, &no_space_agent, bad_cursor.clone()).await,
        Err(PersonError::InvalidCursor)
    ));
    assert!(matches!(
        list_people(
            state,
            &no_space_agent,
            bad_cursor,
            Query::select().from(Alias::new("space_person")).to_owned(),
        )
        .await,
        Err(PersonError::InvalidCursor)
    ));
    Ok(())
}

async fn assert_preserved_history(
    state: &LibraryState,
    fixture: &Fixture,
    original: &Person,
    removed: &Person,
    replacement: &Person,
) -> anyhow::Result<()> {
    use lorebay_core::{PersonError, person_by_id, person_by_username};
    let error = state
        .run_write(async |write| {
            add_person(
                write,
                TENANT_ID,
                TenantKind::Org,
                PERSON_ID,
                PersonDetails::new("alice".into(), original.name.clone())?,
            )
            .await
        })
        .await
        .err()
        .context("expected active username conflict")?;
    assert!(matches!(error, PersonError::UsernameTaken));
    assert_eq!(error.code(), "person.username_taken");
    let unchanged = state
        .run_write(async |write| {
            change_person(
                write,
                TENANT_ID,
                PERSON_ID,
                PersonDetails::new("other".into(), "Overwrite history".into())?,
            )
            .await
        })
        .await?;
    assert_eq!(unchanged.name, original.name);
    assert_eq!(unchanged.username, original.username);
    assert_eq!(unchanged.removed_at, removed.removed_at);
    let transaction = fixture.database.begin().await?;
    let historical = person_by_id(&transaction, TENANT_ID, PERSON_ID)
        .await?
        .context("expected persisted historical person or index")?;
    assert_eq!(historical.created_at, original.created_at);
    assert_eq!(historical.name, original.name);
    assert_eq!(
        person_by_username(&transaction, TENANT_ID, "alice")
            .await?
            .context("expected active username holder")?
            .id,
        replacement.id
    );
    transaction.commit().await?;
    Ok(())
}

async fn restore_explicit_history(
    state: &LibraryState,
    fixture: &Fixture,
    original: &Person,
    replacement: &Person,
    observer: &Caller,
) -> anyhow::Result<()> {
    use lorebay_core::person_by_username;
    state
        .run_write(async |write| remove_person(write, TENANT_ID, &replacement.id).await)
        .await?;
    let transaction = fixture.database.begin().await?;
    assert!(
        person_by_username(&transaction, TENANT_ID, "alice")
            .await?
            .is_none()
    );
    transaction.commit().await?;
    assert_person_tasks(fixture, observer, &[]).await?;
    let restored = state
        .run_write(async |write| {
            add_person(
                write,
                TENANT_ID,
                TenantKind::Org,
                PERSON_ID,
                PersonDetails::new(original.username.clone(), original.name.clone())?,
            )
            .await
        })
        .await?;
    assert_eq!(restored.id, original.id);
    assert!(restored.created_at >= original.created_at);
    assert_eq!(restored.removed_at, None);
    assert!(!restored.left);
    let spaces = list_spaces(state, &fixture.person, page(), None).await?;
    assert!(
        spaces
            .items
            .iter()
            .all(|space| !matches!(space, lorebay_core::ListedSpace::Member(_))),
        "returning does not restore old memberships"
    );
    Ok(())
}

async fn assert_person_tasks(
    fixture: &Fixture,
    caller: &Caller,
    expected: &[(&str, &str)],
) -> anyhow::Result<()> {
    let page = lorebay_core::list_task_groups(
        &fixture.state,
        caller,
        super::helpers::SPACE,
        lorebay_core::PageOptions {
            page_size: 1,
            cursor: None,
        },
        lorebay_core::TaskGroupQuery {
            filters: alice_filter(),
            group: None,
            without_prompt: false,
        },
    )
    .await?;
    let actual: Vec<_> = page
        .items
        .iter()
        .map(|task| (task.key.as_str(), task.person.as_str()))
        .collect();
    assert_eq!(actual, expected);
    let groups = page.groups.as_deref().context("task groups")?;
    assert!(groups.iter().all(|group| group.next_cursor.is_none()));
    assert_eq!(
        groups.iter().map(|group| group.count).sum::<u64>(),
        expected.len() as u64
    );
    Ok(())
}

async fn assert_partial_person_index(fixture: &Fixture) -> anyhow::Result<()> {
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    use sea_orm::{ConnectionTrait, DbBackend};
    let (table, name, definition) = match fixture.database.get_database_backend() {
        DbBackend::Postgres => ("pg_indexes", "indexname", "indexdef"),
        _ => ("sqlite_master", "name", "sql"),
    };
    let row = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new(definition))
                .from(Alias::new(table))
                .and_where(Expr::col(Alias::new(name)).eq("space_person_tenant_username")),
        )
        .await?
        .context("expected persisted historical person or index")?;
    let definition: String = row.try_get_by_index(0)?;
    let definition = definition.replace(['"', '(', ')'], "").to_ascii_lowercase();
    assert!(definition.contains("unique"), "{definition}");
    assert!(definition.contains("tenant_id, username"), "{definition}");
    assert!(
        definition.contains("where removed_at is null"),
        "{definition}"
    );
    Ok(())
}

fn alice_filter() -> lorebay_core::TaskFilters {
    lorebay_core::TaskFilters {
        person: Some("alice".into()),
        ..super::helpers::filters(None)
    }
}

async fn assert_removed_space_refused(
    state: &LibraryState,
    caller: &Caller,
    records: &Records,
) -> anyhow::Result<()> {
    let before = records.lock().map_err(|e| anyhow::anyhow!("{e}"))?.len();
    let error = create_space_as_owner(state, caller, NewSpace::new("Late".into(), None)?)
        .await
        .err()
        .context("removed caller must not create a space")?;
    assert!(matches!(error, SpaceError::Tenant(TenantError::NotFound)));
    assert_eq!(error.code(), "not_found.generic");
    assert!(
        matches!(list_namespace_tasks(state, caller, page()).await, Err(e) if e.code() == "not_found.generic")
    );
    let committed = records.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(committed.len(), before);
    Ok(())
}

async fn assert_repeated_removal(
    state: &LibraryState,
    fixture: &Fixture,
    removed: &Person,
) -> anyhow::Result<()> {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    fixture
        .database
        .execute(
            Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("left"), true)
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(&removed.id)?)),
        )
        .await?;
    let repeated = state
        .run_write(async |write| remove_person(write, TENANT_ID, PERSON_ID).await)
        .await?;
    assert!(repeated.left);
    assert_eq!(repeated.removed_at, removed.removed_at);
    assert_eq!(repeated.created_at, removed.created_at);
    Ok(())
}

async fn assert_person_membership(
    state: &LibraryState,
    fixture: &Fixture,
    id: &str,
    observer: &Caller,
) -> anyhow::Result<()> {
    let member = lorebay_core::add_space_member(
        state,
        observer,
        super::helpers::SPACE,
        "alice",
        lorebay_core::SpaceRole::Contributor,
    )
    .await?;
    assert_eq!(member.member.username, "alice");
    let transaction = fixture.database.begin().await?;
    let space = lorebay_core::resolve_space(&transaction, observer, super::helpers::SPACE).await?;
    assert_eq!(
        lorebay_core::read_role(&transaction, id, &space.id).await?,
        Some(lorebay_core::SpaceRole::Contributor)
    );
    let caller = Caller {
        person_id: id.to_owned(),
        ..fixture.person.clone()
    };
    transaction.commit().await?;
    let page = lorebay_core::list_spaces(state, &caller, super::helpers::page(), None).await?;
    assert_eq!(page.items.len(), 1);
    let lorebay_core::ListedSpace::Member(space) = &page.items[0] else {
        anyhow::bail!("expected a membership");
    };
    assert_eq!(space.slug, super::helpers::SPACE);
    assert_eq!(space.namespace.id, TENANT_ID);
    assert_eq!(space.namespace.slug, "team");
    assert_eq!(space.role, lorebay_core::SpaceRole::Contributor);
    Ok(())
}

#[tokio::test]
async fn second_person_in_a_personal_namespace_is_refused() {
    with_postgres(async |fixture| personal_identity(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| personal_identity(fixture).await.unwrap()).await;
}

async fn add_identity(
    state: &LibraryState,
    tenant: &str,
    kind: TenantKind,
    id: &str,
) -> Result<Person, lorebay_core::PersonError> {
    state
        .run_write(async |write| {
            add_person(
                write,
                tenant,
                kind,
                id,
                PersonDetails::new(format!("person-{id}"), "Alex".into())?,
            )
            .await
        })
        .await
}

async fn personal_identity(fixture: &Fixture) -> anyhow::Result<()> {
    create(fixture, FIRST_TENANT_ID, "Alex", "alex-own").await?;
    create(fixture, SECOND_TENANT_ID, "Team", "other-team").await?;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let first_id = Uuid::now_v7().to_string();
    let second_id = Uuid::now_v7().to_string();
    let first = add_identity(&state, FIRST_TENANT_ID, TenantKind::Personal, &first_id).await?;
    let retry = add_identity(&state, FIRST_TENANT_ID, TenantKind::Personal, &first_id).await?;
    assert_eq!(first.created_at, retry.created_at);
    assert!(!first.left);
    assert_personal_refusal(
        add_identity(&state, FIRST_TENANT_ID, TenantKind::Personal, &second_id).await,
    )?;
    state
        .run_write(async |write| remove_person(write, FIRST_TENANT_ID, &first_id).await)
        .await?;
    assert_personal_refusal(
        add_identity(&state, FIRST_TENANT_ID, TenantKind::Personal, &second_id).await,
    )?;
    let restored = add_identity(&state, FIRST_TENANT_ID, TenantKind::Personal, &first_id).await?;
    assert_eq!(restored.id, first.id);
    assert!(restored.created_at >= first.created_at);
    assert!(restored.removed_at.is_none());
    assert!(!restored.left);
    for _ in 0..2 {
        add_identity(
            &state,
            SECOND_TENANT_ID,
            TenantKind::Org,
            &Uuid::now_v7().to_string(),
        )
        .await?;
    }
    let personal = people_in_tenant(&fixture.database, FIRST_TENANT_ID).await?;
    assert_eq!(personal.len(), 1);
    assert_eq!(personal[0].id, first_id);
    assert_eq!(
        people_in_tenant(&fixture.database, SECOND_TENANT_ID)
            .await?
            .len(),
        2
    );
    let committed = records
        .lock()
        .map_err(|_| anyhow::anyhow!("recording mutex poisoned"))?;
    assert_eq!(committed.len(), 6);
    assert!(committed[1].is_empty());
    assert_eq!(committed.iter().flatten().count(), 5);
    Ok(())
}

fn assert_personal_refusal(
    result: Result<Person, lorebay_core::PersonError>,
) -> anyhow::Result<()> {
    let error = result
        .err()
        .context("expected a personal namespace refusal")?;
    assert_eq!(error.code(), "tenant.personal_namespace");
    assert_eq!(
        error.to_string(),
        "Alex's org is only for Alex, so no one else can join it."
    );
    Ok(())
}

#[derive(Clone, Copy)]
enum CoreWriter {
    Counter,
    Member,
    Person,
    Task,
}

const LOCK_RACE_WRITERS: [(CoreWriter, &str); 4] = [
    (CoreWriter::Counter, "FOR NO KEY UPDATE"),
    (CoreWriter::Member, "FOR KEY SHARE"),
    (CoreWriter::Person, "FOR NO KEY UPDATE"),
    (CoreWriter::Task, "FOR KEY SHARE"),
];

async fn seed_lock_race_space(
    fixture: &Fixture,
) -> anyhow::Result<(String, lorebay_core::CreatedTask)> {
    use lorebay_core::{SpaceRole, add_space_member, create_space_as_owner};
    create_space_as_owner(
        &fixture.state,
        &fixture.person,
        lorebay_core::NewSpace::new("Team".into(), None)?,
    )
    .await?;
    let bob = Uuid::now_v7().to_string();
    add_identity(&fixture.state, TENANT_ID, TenantKind::Org, &bob).await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        super::helpers::SPACE,
        &format!("person-{bob}"),
        SpaceRole::Viewer,
    )
    .await?;
    fixture
        .join_agent(&fixture.agent, super::helpers::SPACE)
        .await;
    let task = fixture.task("Lock ordering").await;
    Ok((bob, task))
}

#[tokio::test]
async fn tenant_locks_precede_child_writes() {
    let scenario = async |fixture: &Fixture, other: &Fixture| -> anyhow::Result<()> {
        let (bob, task) = seed_lock_race_space(fixture).await?;
        for (writer, mode) in LOCK_RACE_WRITERS {
            for (order, mode) in [
                (RaceOrder::RenameFirst, mode),
                (RaceOrder::ChildFirst, "FOR NO KEY UPDATE"),
            ] {
                active_lock_race(fixture, other, &task, &bob, (writer, order, mode)).await?;
            }
        }
        if fixture.database.get_database_backend() == DbBackend::Postgres {
            bounded_space_creation_completes_under_key_share(fixture, &task, &bob).await?;
        }
        Ok(())
    };
    with_postgres(async |fixture| scenario(fixture, fixture).await.unwrap()).await;
    with_sqlite(async |fixture, other| scenario(fixture, other).await.unwrap()).await;
}

#[tokio::test]
async fn delete_tenant_refuses_personal_namespace_and_missing_tenant() {
    with_postgres(async |fixture| delete_personal_and_missing(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| delete_personal_and_missing(fixture).await.unwrap()).await;
}

async fn delete_personal_and_missing(fixture: &Fixture) -> anyhow::Result<()> {
    let _ = seed_lock_race_space(fixture).await?;
    let state = &fixture.state;
    let original = rename(fixture, TENANT_ID, "team-retained").await?;
    let Err(error) = state
        .run_write(async |w| {
            delete_tenant(w, None, TENANT_ID, TenantKind::Personal, &fixture.registry).await
        })
        .await
    else {
        anyhow::bail!("personal deletion was accepted");
    };
    assert!(
        matches!(&error, TenantError::PersonalNamespaceDeletion { name } if name == &original.name)
    );
    assert_eq!(error.code(), "tenant.personal_namespace");
    assert_tenant_readback(fixture, &original).await?;
    assert!(matches!(
        state
            .run_write(async |w| delete_tenant(
                w,
                None,
                FIRST_TENANT_ID,
                TenantKind::Org,
                &fixture.registry
            )
            .await)
            .await,
        Err(TenantError::NotFound)
    ));
    Ok(())
}

#[tokio::test]
async fn delete_tenant_refuses_mixed_transaction_writes() {
    with_postgres(async |fixture| delete_mixed_tx(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| delete_mixed_tx(fixture).await.unwrap()).await;
}

async fn delete_mixed_tx(fixture: &Fixture) -> anyhow::Result<()> {
    let _ = seed_lock_race_space(fixture).await?;
    let (state, person) = (&fixture.state, &fixture.person);
    let original = rename(fixture, TENANT_ID, "team-retained").await?;
    for (deletion_first, expected) in [
        (false, "first library operation"),
        (true, "complete every library operation"),
    ] {
        let tx = fixture.database.begin().await?;
        let mut created_key = None;
        let slug = format!("s-{}", Uuid::now_v7().simple());
        let result = state
            .run_write_in_transaction(&tx, async |w| {
                if deletion_first {
                    delete_tenant(w, None, TENANT_ID, TenantKind::Org, &fixture.registry).await?;
                    assert!(new_space(w, person, &slug).await.is_err());
                } else {
                    created_key = Some(new_space(w, person, &slug).await?.0.slug);
                    delete_tenant(w, None, TENANT_ID, TenantKind::Org, &fixture.registry).await?;
                }
                Ok::<_, anyhow::Error>(())
            })
            .await;
        assert!(
            result
                .err()
                .context("entry was accepted")?
                .to_string()
                .contains(expected)
        );
        tx.rollback().await?;
        assert_tenant_readback(fixture, &original).await?;
        if let Some(key) = created_key {
            assert!(
                matches!(read_space(state, person, &key).await, Err(e) if e.code() == "space.not_found")
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn delete_tenant_refuses_waiting_writers() {
    with_postgres(async |fixture| delete_waiting_writers(fixture, fixture).await.unwrap()).await;
    with_sqlite(async |fixture, other| delete_waiting_writers(fixture, other).await.unwrap()).await;
}

async fn delete_waiting_writers(fixture: &Fixture, other: &Fixture) -> anyhow::Result<()> {
    use super::helpers::{assert_sqlite_busy, sqlite_no_wait};
    let (bob, task) = seed_lock_race_space(fixture).await?;
    let pause = Pause::default();
    let holder = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Gates::default()
    });
    let (caller, reg) = (fixture.person.clone(), fixture.registry.clone());
    let del = tokio::spawn(async move {
        holder
            .run_write(async |w| {
                delete_tenant(w, Some(&caller), TENANT_ID, TenantKind::Org, &reg).await
            })
            .await
    });
    pause.reached().await;
    let pg = fixture.database.get_database_backend() == DbBackend::Postgres;
    if !pg {
        sqlite_no_wait(&other.database).await?;
    }
    let username = format!("person-{bob}");
    let run_child = |s: LibraryState, w| {
        let (c, tid, u) = (
            fixture.agent.clone(),
            task.task_id.expose().to_owned(),
            username.clone(),
        );
        tokio::spawn(async move { active_child_write(&s, &c, &tid, &u, w).await })
    };
    let mut waiting = Vec::new();
    for (writer, mode) in LOCK_RACE_WRITERS {
        if pg {
            let (s, mut pid) = other.state_reporting_pid();
            let child = run_child(s, writer);
            fixture
                .wait_for_tenant_lock(next_pid(&mut pid).await, mode)
                .await;
            assert!(!child.is_finished());
            waiting.push(child);
        } else {
            let err = run_child(other.state.clone(), writer)
                .await?
                .err()
                .context("SQLite admitted writer")?;
            assert_sqlite_busy(err.as_ref());
        }
    }
    pause.release();
    del.await??;
    if !pg {
        waiting.extend(LOCK_RACE_WRITERS.map(|(w, _)| run_child(other.state.clone(), w)));
    }
    for child in waiting {
        assert_writer_refuses_deleted_tenant(&child.await?.err().context("writer accepted")?);
    }
    Ok(())
}

#[tokio::test]
async fn delete_tenant_erases_only_target_tenant_records() {
    with_postgres(async |fixture| delete_erases_target_only(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| delete_erases_target_only(fixture).await.unwrap()).await;
}

async fn delete_erases_target_only(fixture: &Fixture) -> anyhow::Result<()> {
    use super::helpers::{SPACE, page};
    let _ = seed_lock_race_space(fixture).await?;
    let (state, person) = (&fixture.state, &fixture.person);
    let original = rename(fixture, TENANT_ID, "team-retained").await?;
    let tx = fixture.database.begin().await?;
    let space = resolve_space(&tx, person, SPACE).await?;
    tx.commit().await?;
    create(fixture, SECOND_TENANT_ID, "Other", "other-org").await?;
    let fid = Uuid::now_v7().to_string();
    let foreign = Caller {
        tenant_id: SECOND_TENANT_ID.into(),
        person_id: fid.clone(),
        ..person.clone()
    };
    add_identity(state, SECOND_TENANT_ID, TenantKind::Org, &fid).await?;
    state
        .run_write(async |w| new_space(w, &foreign, SPACE).await)
        .await?;
    let reg = &fixture.registry;
    state
        .run_write(async |w| delete_tenant(w, Some(person), TENANT_ID, TenantKind::Org, reg).await)
        .await?;
    let tx = fixture.database.begin().await?;
    assert!(tenants_by_id(&tx, from_ref(&original.id)).await?.is_empty());
    for s in ["team", "team-retained"] {
        assert!(
            tenants_by_slug(&tx, from_ref(&s.to_owned()))
                .await?
                .is_empty()
        );
    }
    assert!(
        matches!(person_by_id(&tx, TENANT_ID, PERSON_ID).await, Err(e) if e.code() == "not_found.generic")
    );
    assert!(
        matches!(read_role(&tx, PERSON_ID, &space.id).await, Err(e) if e.code() == "not_found.generic")
    );
    tx.commit().await?;
    assert!(
        matches!(list_spaces(state, person, page(), None).await, Err(e) if e.code() == "not_found.generic")
    );
    assert!(
        matches!(list_spaces(state, &fixture.agent, page(), None).await, Err(e) if e.code() == "not_found.generic")
    );
    assert!(
        matches!(list_namespace_tasks(state, person, page()).await, Err(e) if e.code() == "not_found.generic")
    );
    assert!(
        matches!(read_space(state, person, SPACE).await, Err(e) if e.code() == "not_found.generic")
    );
    read_space(state, &foreign, SPACE).await?;
    Ok(())
}

#[tokio::test]
async fn delete_tenant_is_idempotent_and_records_single_tombstone() {
    with_postgres(async |fixture| delete_tombstone_and_record(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| delete_tombstone_and_record(fixture).await.unwrap()).await;
}

async fn delete_tombstone_and_record(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{RecordRef, Refs};
    let _ = seed_lock_race_space(fixture).await?;
    let records = Records::default();
    let recording = fixture.recording_state(&records);
    let person = Some(&fixture.person);
    recording
        .run_write(async |w| {
            delete_tenant(w, person, TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await?;
    let re_erasure = recording
        .run_write(async |w| {
            delete_tenant(w, None, TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await?;
    let committed = records.lock().map_err(|e| anyhow::anyhow!("{e}"))?.clone();
    assert_eq!(committed.len(), 2);
    assert_eq!(committed[0].len(), 1);
    assert!(committed[1].is_empty());
    let id = Uuid::parse_str(TENANT_ID)?;
    let scope = [Scope::builder().kind(ScopeKind::Tenant).id(id).build()];
    let tombstones = covering_tombstones(&fixture.database, &scope).await?;
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].scope.kind, ScopeKind::Tenant);
    assert_eq!(tombstones[0].scope.id, id);
    assert_eq!(tombstones[0].cause, ErasureCause::Deletion);
    assert_eq!(tombstones[0].class, PurgeClass::Day);
    assert_eq!(re_erasure.tombstone_ids, [tombstones[0].id]);
    let record = &committed[0][0];
    assert_eq!(record.operation, WriteOperation::DeleteTenant);
    assert_eq!(record.scope, WriteScope::Tenant(TENANT_ID.into()));
    assert!(record.space_id.is_none());
    let actor = record.caller.as_ref().context("missing actor")?;
    assert_eq!(actor.person_id, fixture.person.person_id);
    assert_eq!(actor.tenant_id, fixture.person.tenant_id);
    assert_eq!(actor.agent, fixture.person.agent);
    assert_eq!(actor.tenant_kind, fixture.person.tenant_kind);
    let tenant = RecordRef::builder().kind("tenant").id(id).build();
    assert_eq!(record.refs, [Refs::builder().record(Some(tenant)).build()]);
    Ok(())
}

fn assert_writer_refuses_deleted_tenant(error: &anyhow::Error) {
    use lorebay_core::{PersonError, SpaceError, SpaceMemberError, TaskError};
    use lorebay_core::{SpaceAccessError::Tenant, TaskAccessError::Space, TenantError::NotFound};
    assert!(
        matches!(error.downcast_ref(), Some(SpaceError::Tenant(NotFound)))
            || matches!(error.downcast_ref(), Some(PersonError::Tenant(NotFound)))
            || matches!(
                error.downcast_ref(),
                Some(SpaceMemberError::Access(Tenant(NotFound)))
            )
            || matches!(
                error.downcast_ref(),
                Some(TaskError::Access(Space(Tenant(NotFound))))
            ),
        "{error:#}"
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RaceOrder {
    ChildFirst,
    RenameFirst,
}

#[derive(Clone, Copy)]
enum ActiveActor {
    Child(CoreWriter),
    Rename,
}

impl RaceOrder {
    fn actors(self, writer: CoreWriter) -> (ActiveActor, ActiveActor) {
        match self {
            Self::ChildFirst => (ActiveActor::Child(writer), ActiveActor::Rename),
            Self::RenameFirst => (ActiveActor::Rename, ActiveActor::Child(writer)),
        }
    }
}

async fn active_lock_race(
    fixture: &Fixture,
    other: &Fixture,
    task: &lorebay_core::CreatedTask,
    bob: &str,
    (writer, order, mode): (CoreWriter, RaceOrder, &str),
) -> anyhow::Result<()> {
    let pause = Pause::default();
    let gates = Gates {
        before_commit: Some(pause.gate()),
        ..Gates::default()
    };
    let state = fixture.state_with(gates);
    let username = format!("person-{bob}");
    let run = |state, actor| {
        spawn_active_writer(
            state,
            &fixture.agent,
            task.task_id.expose(),
            &username,
            actor,
        )
    };
    let (first_actor, second_actor) = order.actors(writer);
    let first = run(state, first_actor);
    pause.reached().await;
    let postgres = fixture.database.get_database_backend() == DbBackend::Postgres;
    if !postgres {
        super::helpers::sqlite_no_wait(&other.database).await?;
    }
    let (state, mut pid) = if postgres {
        other.state_reporting_pid()
    } else {
        (other.state.clone(), mpsc::unbounded_channel().1)
    };
    let competing = run(state.clone(), second_actor);
    let competing = if postgres && !matches!(writer, CoreWriter::Counter | CoreWriter::Person) {
        timeout(TIMEOUT, competing)
            .await
            .context("FOR KEY SHARE child must not block rename")???;
        pause.release();
        first.await??;
        return Ok(());
    } else if postgres {
        fixture
            .wait_for_tenant_lock(next_pid(&mut pid).await, mode)
            .await;
        assert!(!competing.is_finished());
        Some(competing)
    } else {
        let error = competing
            .await?
            .err()
            .context("competing writer was accepted")?;
        super::helpers::assert_sqlite_busy(error.as_ref());
        None
    };
    pause.release();
    first.await??;
    if let Some(competing) = competing {
        competing.await??;
    } else {
        run(state, second_actor).await??;
    }
    Ok(())
}

fn spawn_active_writer(
    state: LibraryState,
    caller: &Caller,
    task_id: &str,
    username: &str,
    actor: ActiveActor,
) -> JoinHandle<anyhow::Result<()>> {
    let caller = caller.clone();
    let task_id = task_id.to_owned();
    let username = username.to_owned();
    tokio::spawn(async move {
        match actor {
            ActiveActor::Child(writer) => {
                active_child_write(&state, &caller, &task_id, &username, writer).await
            }
            ActiveActor::Rename => rename_active_tenant(&state).await,
        }
    })
}

async fn rename_active_tenant(state: &LibraryState) -> anyhow::Result<()> {
    let input = details(&format!("Team {}", Uuid::now_v7()), "team")?;
    state
        .run_write(async |write| {
            change_tenant(write, None, TENANT_ID, input, TenantKind::Org).await
        })
        .await?;
    Ok(())
}

async fn active_child_write(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    username: &str,
    writer: CoreWriter,
) -> anyhow::Result<()> {
    use lorebay_core::{SpaceRole, TaskChanges, TaskTarget, change_task};
    match writer {
        CoreWriter::Counter => {
            let slug = format!("s-{}", Uuid::now_v7().simple());
            state
                .run_write(async |write| new_space(write, caller, &slug).await)
                .await?;
        }
        CoreWriter::Member => {
            let person = Caller {
                agent: None,
                agent_sign_in_id: None,
                ..caller.clone()
            };
            change_space_member_role(
                state,
                &person,
                super::helpers::SPACE,
                username,
                SpaceRole::Contributor,
            )
            .await?;
        }
        CoreWriter::Person => {
            let input = PersonDetails::new("alex".into(), format!("Alex {}", Uuid::now_v7()))?;
            state
                .run_write(async |write| change_person(write, TENANT_ID, PERSON_ID, input).await)
                .await?;
        }
        CoreWriter::Task => {
            let target = TaskTarget {
                path_space: None,
                task_id,
            };
            let changes = TaskChanges::builder()
                .title(Some(format!("Task {}", Uuid::now_v7()).try_into()?))
                .state(None)
                .result(None)
                .build();
            state
                .run_write(async |write| change_task(write, caller, target, changes).await)
                .await?;
        }
    }
    Ok(())
}

async fn mixed_membership_removal(fixture: &Fixture, local: &str) -> anyhow::Result<()> {
    use lorebay_core::{NewSpace, SpaceRole, create_space_as_owner, read_role, resolve_space};
    create(fixture, SECOND_TENANT_ID, "Other", "other-org").await?;
    let mut foreign = fixture.person.clone();
    foreign.tenant_id = SECOND_TENANT_ID.into();
    foreign.person_id = Uuid::now_v7().to_string();
    add_identity(
        &fixture.state,
        SECOND_TENANT_ID,
        TenantKind::Org,
        &foreign.person_id,
    )
    .await?;
    let input = NewSpace::new("Other".into(), None)?;
    let space = create_space_as_owner(&fixture.state, &foreign, input).await?;
    let foreign_missing = fixture
        .state
        .run_write(async |write| remove_person(write, TENANT_ID, &foreign.person_id).await)
        .await;
    assert!(matches!(foreign_missing, Err(error) if error.code() == "person.not_found"));
    fixture
        .state
        .run_write::<_, anyhow::Error>(async |write| {
            remove_person(write, TENANT_ID, local).await?;
            Ok(())
        })
        .await?;
    let transaction = fixture.database.begin().await?;
    let foreign_space = resolve_space(&transaction, &foreign, &space.slug).await?;
    let local_space = resolve_space(&transaction, &fixture.person, super::helpers::SPACE).await?;
    let role = read_role(&transaction, &foreign.person_id, &foreign_space.id).await?;
    assert_eq!(role, Some(SpaceRole::Owner));
    assert_eq!(read_role(&transaction, local, &local_space.id).await?, None);
    transaction.commit().await?;
    Ok(())
}

async fn seed_finite_space_limit(fixture: &Fixture, maximum: i64) -> anyhow::Result<()> {
    let setting_table = Table::create()
        .table(Alias::new("server_setting"))
        .if_not_exists()
        .col(ColumnDef::new(Alias::new("singleton")).boolean().not_null())
        .col(ColumnDef::new(Alias::new("max_spaces")).big_integer())
        .col(
            ColumnDef::new(Alias::new("space_creators"))
                .json_binary()
                .not_null(),
        )
        .to_owned();
    fixture.database.execute(&setting_table).await?;
    let setting_row = Query::insert()
        .into_table(Alias::new("server_setting"))
        .columns([
            Alias::new("singleton"),
            Alias::new("max_spaces"),
            Alias::new("space_creators"),
        ])
        .values_panic([
            true.into(),
            maximum.into(),
            json!({"kind": "everyone"}).into(),
        ])
        .to_owned();
    fixture.database.execute(&setting_row).await?;
    Ok(())
}

async fn bounded_space_creation_completes_under_key_share(
    fixture: &Fixture,
    task: &CreatedTask,
    bob: &str,
) -> anyhow::Result<()> {
    seed_finite_space_limit(fixture, 5).await?;

    let pause = Pause::default();
    let held_state = fixture.state_with(Gates {
        before_commit: Some(pause.gate()),
        ..Gates::default()
    });
    let held = spawn_active_writer(
        held_state,
        &fixture.agent,
        task.task_id.expose(),
        "",
        ActiveActor::Child(CoreWriter::Task),
    );
    pause.reached().await;

    let bounded = fixture.state_with(Gates {
        entitlements: Some(default_entitlements(AuditLog::Off)),
        ..Gates::default()
    });
    let creator = Caller {
        person_id: bob.to_owned(),
        ..fixture.person.clone()
    };
    let slug = format!("s-{}", Uuid::now_v7().simple());
    let created = timeout(
        Duration::from_secs(5),
        bounded.run_write(async |write| new_space(write, &creator, &slug).await),
    )
    .await
    .context("bounded space creation must not block on FOR KEY SHARE tenant lock")??;
    assert_eq!(created.0.slug, slug);

    pause.release();
    held.await??;
    Ok(())
}

#[tokio::test]
async fn namespace_read_returns_role_permissions_and_hides_other_tenants() {
    with_postgres(async |fixture| namespace_defaults(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| namespace_defaults(fixture).await.unwrap()).await;
}

async fn namespace_defaults(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for (role, expected) in [
        (
            OrgRole::Admin,
            vec![
                "read_tenant",
                "manage_tenant",
                "manage_members",
                "manage_agents",
                "read_audit_log",
                "export_org",
                "read_content",
                "write_content",
            ],
        ),
        (
            OrgRole::Member,
            vec!["read_tenant", "read_content", "write_content"],
        ),
    ] {
        for original in [&fixture.person, &fixture.agent] {
            let caller = Caller {
                org_role: Some(role),
                ..original.clone()
            };
            let namespace = read_namespace(&fixture.state, &caller, SPACE).await?;
            assert_eq!(namespace.id, TENANT_ID);
            assert_eq!(namespace.slug, SPACE);
            assert_eq!(namespace.name, "Team");
            assert_eq!(namespace.kind, TenantKind::Org);
            assert_eq!(namespace.address, "http://localhost/team");
            assert_eq!(namespace.role, Some(role));
            assert_namespace_permissions(&namespace.permissions, &expected);
        }
    }
    namespace_personal(fixture).await
}

async fn namespace_personal(fixture: &Fixture) -> anyhow::Result<()> {
    create(fixture, FIRST_TENANT_ID, "Alex", "alex-own").await?;
    let person_id = Uuid::now_v7().to_string();
    add_identity(
        &fixture.state,
        FIRST_TENANT_ID,
        TenantKind::Personal,
        &person_id,
    )
    .await?;
    let personal = Caller {
        person_id,
        tenant_id: FIRST_TENANT_ID.into(),
        tenant_kind: TenantKind::Personal,
        org_role: None,
        ..fixture.person.clone()
    };
    let namespace = read_namespace(&fixture.state, &personal, "alex-own").await?;
    assert_eq!(namespace.id, FIRST_TENANT_ID);
    assert_eq!(namespace.slug, "alex-own");
    assert_eq!(namespace.name, "Alex's org");
    assert_eq!(namespace.person_name.as_deref(), Some("Alex"));
    assert_eq!(namespace.kind, TenantKind::Personal);
    assert_eq!(namespace.address, "http://localhost/alex-own");
    assert_eq!(namespace.role, None);
    assert_namespace_permissions(
        &namespace.permissions,
        &[
            "read_tenant",
            "manage_agents",
            "read_content",
            "write_content",
        ],
    );
    namespace_hidden(fixture).await
}

async fn namespace_hidden(fixture: &Fixture) -> anyhow::Result<()> {
    for slug in ["alex-own", "unknown"] {
        assert!(matches!(
            read_namespace(&fixture.state, &fixture.person, slug).await,
            Err(TenantError::NotFound)
        ));
    }
    let missing = Caller {
        org_role: None,
        ..fixture.person.clone()
    };
    assert!(matches!(
        read_namespace(&fixture.state, &missing, SPACE).await,
        Err(TenantError::Internal(_))
    ));
    fixture
        .state
        .run_write(async |write| remove_person(write, TENANT_ID, PERSON_ID).await)
        .await?;
    assert!(matches!(
        read_namespace(&fixture.state, &fixture.person, SPACE).await,
        Err(TenantError::NotFound)
    ));
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                TENANT_ID,
                TenantKind::Org,
                PERSON_ID,
                PersonDetails::new("alice".into(), "alice".into())?,
            )
            .await
        })
        .await?;
    assert_eq!(
        read_namespace(&fixture.state, &fixture.person, SPACE)
            .await?
            .id,
        TENANT_ID
    );
    fixture
        .state
        .run_write(async |write| {
            delete_tenant(write, None, TENANT_ID, TenantKind::Org, &fixture.registry).await
        })
        .await?;
    assert!(matches!(
        read_namespace(&fixture.state, &fixture.person, SPACE).await,
        Err(TenantError::NotFound)
    ));
    Ok(())
}

fn assert_namespace_permissions(actual: &[String], expected: &[&str]) {
    let mut actual: Vec<_> = actual.iter().map(String::as_str).collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[derive(Default)]
struct NamespacePolicy {
    refused: AtomicBool,
    fail_projection: AtomicBool,
}

impl CallerPolicy for NamespacePolicy {
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        ready(Ok(if self.refused.load(Ordering::SeqCst) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.namespace_refused")
                    .sentence(Message::verbatim("This namespace read is refused."))
                    .build(),
            )
        } else {
            Allowance::Allowed
        }))
        .boxed()
    }

    fn permissions<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        ready(if self.fail_projection.load(Ordering::SeqCst) {
            Err(anyhow::anyhow!("namespace projection failed"))
        } else {
            Ok(vec![
                "read_tenant".into(),
                "read_content".into(),
                "test.review".into(),
            ])
        })
        .boxed()
    }
}

#[tokio::test]
async fn namespace_read_preserves_host_permissions_and_refusals() {
    with_postgres(async |fixture| namespace_policy(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| namespace_policy(fixture).await.unwrap()).await;
}

async fn namespace_policy(fixture: &Fixture) -> anyhow::Result<()> {
    let policy = Arc::new(NamespacePolicy::default());
    let state = fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        ..Gates::default()
    });
    let caller = Caller {
        org_role: Some(OrgRole::Admin),
        ..fixture.person.clone()
    };
    let namespace = read_namespace(&state, &caller, SPACE).await?;
    assert_eq!(namespace.role, Some(OrgRole::Admin));
    assert_namespace_permissions(
        &namespace.permissions,
        &["read_tenant", "read_content", "test.review"],
    );
    let missing = Caller {
        org_role: None,
        ..caller.clone()
    };
    assert!(matches!(
        read_namespace(&state, &missing, SPACE).await,
        Err(TenantError::Internal(_))
    ));
    policy.fail_projection.store(true, Ordering::SeqCst);
    assert!(matches!(
        read_namespace(&state, &caller, SPACE).await,
        Err(TenantError::Internal(_))
    ));
    policy.refused.store(true, Ordering::SeqCst);
    let Err(refused) = read_namespace(&state, &caller, SPACE).await else {
        anyhow::bail!("expected namespace policy refusal");
    };
    assert_eq!(refused.code(), "test.namespace_refused");
    Ok(())
}

#[tokio::test]
async fn archive_space_ends_work_and_restores() {
    with_postgres(async |fixture| archive_lifecycle(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archive_lifecycle(fixture).await.unwrap()).await;
}

async fn archive_lifecycle(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{TaskState, archive_space, get_space_join_prompt, read_space};

    fixture.space().await;
    let owner = &fixture.person;
    let working = fixture.task("Work to end").await;
    let planned = agent_controls::returned_assignment(fixture).await?;
    let requests = archive_requests(fixture).await?;
    let state = &requests.state;
    let goal = seed_archive_goal(state, owner).await?;
    let original = get_space_join_prompt(state, owner, SPACE).await?;
    let error = archive_space(
        state,
        owner,
        SPACE,
        lorebay_core::RemovalConfirmation::Preview,
    )
    .await
    .err()
    .context("expected refusal")?;
    let SpaceError::ArchiveConfirm(preview) = error else {
        anyhow::bail!("expected an archive preview, got {error}");
    };
    assert_archive_preview(fixture, &preview, &goal)?;
    assert_eq!(
        requests.host_effects(),
        0,
        "preview must leave the held choice unapplied"
    );
    assert_eq!(fixture.read(&working).await.task.state, TaskState::Working);
    let fresh = confirm_archive_after_growth(fixture, state, owner, preview).await?;
    let archived = archive_space(
        state,
        owner,
        SPACE,
        lorebay_core::RemovalConfirmation::Confirmed(fresh.confirmation),
    )
    .await?;
    assert_eq!(archived.state, "archived");
    assert_eq!(archived.counts.agents, 0);
    assert_eq!(
        archived.archived_by.as_deref(),
        Some(archived.caller_person.as_str())
    );
    assert!(archived.archived_at.is_some());
    let read = read_space(state, owner, SPACE).await?;
    assert_eq!(read.archived_at, archived.archived_at);
    assert_eq!(fixture.read(&working).await.task.state, TaskState::Canceled);
    assert_eq!(fixture.read(&planned).await.task.state, TaskState::Planned);
    requests.check(fixture).await?;
    let events =
        wait_for_events(&fixture.database, 1, |event| event.kind == "space.archived").await?;
    assert_archive_moments(fixture, &requests.withdrawn, &events)?;
    check_archived_listing(fixture).await?;
    check_archive_codes(fixture, &original.join_code).await?;
    assert_restore_after_archive(fixture, &requests, &original.join_code).await
}

async fn assert_restore_after_archive(
    fixture: &Fixture,
    requests: &super::person_requests::ArchiveRequests,
    original_join_code: &str,
) -> anyhow::Result<()> {
    use lorebay_core::{get_space_join_prompt, read_space, restore_space};
    let (state, owner) = (&requests.state, &fixture.person);
    let restored = restore_space(state, owner, SPACE).await?;
    assert_eq!(restored.state, "active");
    assert!(restored.archived_by.is_none() && restored.archived_at.is_none());
    assert_eq!(restored.counts.agents, 0);
    requests.check(fixture).await?;
    let fresh = get_space_join_prompt(state, owner, SPACE).await?;
    assert_ne!(fresh.join_code, original_join_code);
    fixture.join_agent(&fixture.agent, SPACE).await;
    assert_eq!(read_space(state, owner, SPACE).await?.counts.agents, 1);
    Ok(())
}

async fn confirm_archive_after_growth(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    owner: &Caller,
    preview: lorebay_core::ArchivePreview,
) -> anyhow::Result<lorebay_core::ArchivePreview> {
    use lorebay_core::{RemovalConfirmation, TaskState, archive_space, read_space};
    let extra = fixture.task("Work started after preview").await;
    let changed = archive_space(
        state,
        owner,
        SPACE,
        RemovalConfirmation::Confirmed(preview.confirmation),
    )
    .await
    .err()
    .context("expected preview_changed refusal")?;
    let SpaceError::PreviewChanged(fresh) = changed else {
        anyhow::bail!("expected preview_changed refusal, got {changed}");
    };
    assert_eq!(fresh.tasks_canceled, preview.tasks_canceled + 1);
    assert_eq!(read_space(state, owner, SPACE).await?.state, "active");
    assert_eq!(fixture.read(&extra).await.task.state, TaskState::Working);
    Ok(*fresh)
}

async fn seed_archive_goal(
    state: &LibraryState,
    owner: &Caller,
) -> anyhow::Result<lorebay_core::Goal> {
    Ok(state
        .run_write(async |write| {
            lorebay_core::set_goal(write, owner, SPACE, super::goals::input()).await
        })
        .await?)
}

fn assert_archive_preview(
    fixture: &Fixture,
    preview: &lorebay_core::ArchivePreview,
    goal: &lorebay_core::Goal,
) -> anyhow::Result<()> {
    let agent = fixture.agent.agent.as_ref().context("fixture agent")?;
    assert_eq!(preview.agents_disconnected, 1);
    assert_eq!(preview.planned_tasks_returned, 1);
    assert_eq!(preview.requests_withdrawn, 2);
    assert_eq!(preview.goals_frozen, 1);
    assert!(preview.tasks_canceled >= 1);
    assert_eq!(
        preview.agents,
        vec![lorebay_core::ArchivedAgent {
            id: agent.id.clone(),
            name: agent.name.clone(),
        }]
    );
    assert_eq!(
        preview.goals,
        vec![lorebay_core::FrozenGoal {
            goal_id: goal.id.to_string(),
            key: goal.key.clone(),
            title: goal.title.clone(),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn archive_preview_counts_frozen_goal_when_goal_read_refused() {
    with_postgres(async |fixture| assert_hidden_archive_goal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_hidden_archive_goal(fixture).await.unwrap()).await;
}

async fn assert_hidden_archive_goal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    seed_archive_goal(&fixture.state, &fixture.person).await?;
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_goal",
            space_id: None,
        })),
        ..Gates::default()
    });
    let error = archive_space(
        &denied,
        &fixture.person,
        SPACE,
        RemovalConfirmation::Preview,
    )
    .await
    .err()
    .context("expected archive preview")?;
    let SpaceError::ArchiveConfirm(preview) = error else {
        anyhow::bail!("expected an archive preview, got {error}");
    };
    assert_eq!(preview.goals_frozen, 1);
    assert!(preview.goals.is_empty());
    assert_eq!(preview.agents.len(), 1);
    Ok(())
}

fn assert_archive_moments(
    fixture: &Fixture,
    withdrawn: &[String; 2],
    events: &[lorebay_core::Event],
) -> anyhow::Result<()> {
    let owner = Uuid::parse_str(fixture.person.person_id())?;
    let moment = events
        .iter()
        .find(|event| event.kind == "space.archived")
        .context("archive moment")?;
    assert!(moment.recipients.contains(&owner));
    let exits: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "agent.removed_from_space")
        .collect();
    let [exit] = exits.as_slice() else {
        anyhow::bail!("one active agent left the archived space");
    };
    assert_eq!(exit.refs.space_id, moment.refs.space_id);
    assert_eq!(
        exit.refs.record.as_ref().context("agent exit subject")?.id,
        Uuid::parse_str(fixture.agent.agent()?)?
    );
    assert_eq!(exit.metadata["before_state"], "active");
    assert!(exit.recipients.is_empty());
    for id in withdrawn {
        let id = Uuid::parse_str(id)?;
        let moment = events
            .iter()
            .find(|event| {
                event.kind == "request.withdrawn"
                    && event
                        .refs
                        .record
                        .as_ref()
                        .is_some_and(|record| record.id == id)
            })
            .context("withdrawal moment")?;
        assert!(moment.recipients.contains(&owner));
    }
    Ok(())
}

async fn check_archived_listing(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{SpaceView, list_spaces_in};
    let (state, caller) = (&fixture.state, &fixture.person);
    let second = create_space_as_owner(state, caller, NewSpace::new("Other".into(), None)?).await?;
    super::helpers::archive_space_confirmed(state, caller, &second.id).await?;
    let options = PageOptions::new(Some(1), None, PageSizes::default())?;
    assert!(
        list_spaces(state, caller, options.clone(), None)
            .await?
            .items
            .is_empty()
    );
    let first = list_spaces_in(state, caller, options, None, SpaceView::Archived).await?;
    let after = PageOptions::new(Some(1), first.next_cursor, PageSizes::default())?;
    let next = list_spaces_in(state, caller, after.clone(), None, SpaceView::Archived).await?;
    assert_eq!(next.items.len(), 1);
    let (lorebay_core::ListedSpace::Member(first), lorebay_core::ListedSpace::Member(next)) =
        (&first.items[0], &next.items[0])
    else {
        anyhow::bail!("expected two archived memberships");
    };
    assert_ne!(first.id, next.id);
    assert_eq!(
        list_spaces(state, caller, after, None)
            .await
            .err()
            .context("expected refusal")?
            .code(),
        "request.invalid_query"
    );
    Ok(())
}

async fn check_archive_codes(fixture: &Fixture, original: &str) -> anyhow::Result<()> {
    use lorebay_core::{
        AgentMembershipError, SpaceAccessError, check_join_target, get_space_join_prompt,
    };
    let (state, owner) = (&fixture.state, &fixture.person);
    assert!(matches!(
        get_space_join_prompt(state, owner, SPACE).await,
        Err(AgentMembershipError::Space(
            SpaceAccessError::Archived { .. }
        ))
    ));
    let tx = fixture.database.begin().await?;
    let id = resolve_space(&tx, owner, SPACE).await?.id;
    tx.commit().await?;
    let caller = &fixture.agent;
    let run = async |code: &str| {
        state
            .run_write(async |write| {
                write
                    .begin_agent_join(caller, &id, "Archive join", false)
                    .await?;
                check_join_target(write, caller, code, "Runner", Some(&id)).await
            })
            .await
    };
    assert!(matches!(
        run(original).await,
        Err(AgentMembershipError::Space(
            SpaceAccessError::Archived { .. }
        ))
    ));
    Ok(())
}

#[tokio::test]
async fn entitlements_refusal_of_a_private_space_leaves_it_as_it_is() {
    with_postgres(async |fixture| check_private_allowance(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_private_allowance(fixture).await.unwrap()).await;
}

async fn check_private_allowance(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let private =
        NewSpace::new("Private plans".into(), None)?.with_visibility(SpaceVisibility::Private);
    let used = create_space_as_owner(state, owner, private.clone()).await?;
    let custom = fixture.state_with(Gates {
        entitlements: Some(Arc::new(SpaceAllowance::Private {
            existing: used.id.clone(),
        })),
        personal_spaces: true,
        ..Gates::default()
    });
    let duplicate = access_change(Some(SpaceVisibility::Private), None, None)?;
    change_access(&custom, owner, &used.id, duplicate.clone()).await?;
    super::helpers::archive_space_confirmed(state, owner, &used.id).await?;
    change_access(
        &custom,
        owner,
        SPACE,
        access_change(None, Some(SpaceRole::Viewer), None)?,
    )
    .await?;
    create_space_as_owner(&custom, owner, NewSpace::new("Open plans".into(), None)?).await?;
    check_refused_private_writes(fixture, &custom, duplicate).await?;
    let personal = Caller {
        tenant_kind: TenantKind::Personal,
        org_role: None,
        ..owner.clone()
    };
    assert!(matches!(
        create_space_as_owner(&custom, &personal, private).await,
        Err(SpaceError::Input(SpaceInputError::PersonalVisibility))
    ));
    let adders = access_change(None, None, Some(SpaceAdders::Contributors))?;
    assert!(matches!(
        change_access(state, &personal, SPACE, adders).await,
        Err(SpaceError::Input(SpaceInputError::PersonalAdders))
    ));
    let events = persisted_event_count(&fixture.database).await?;
    let mine = NewSpace::new("Mine".into(), None)?;
    assert!(matches!(
        create_space_as_owner(state, &personal, mine).await,
        Err(SpaceError::FeatureUnsupported)
    ));
    assert_eq!(persisted_event_count(&fixture.database).await?, events);
    Ok(())
}

async fn check_refused_private_writes(
    fixture: &Fixture,
    custom: &LibraryState,
    duplicate: SpaceChanges,
) -> anyhow::Result<()> {
    let (state, owner) = (&fixture.state, &fixture.person);
    let tenant = Uuid::parse_str(&owner.tenant_id)?;
    let event_count = persisted_event_count(&fixture.database).await?;
    let before = read_space(state, owner, SPACE).await?;
    let private = NewSpace::new("Another private space".into(), None)?
        .with_visibility(SpaceVisibility::Private);
    let missing = Caller {
        tenant_id: FIRST_TENANT_ID.to_owned(),
        ..owner.clone()
    };
    assert!(matches!(
        create_space_as_owner(custom, &missing, private.clone()).await,
        Err(SpaceError::Tenant(TenantError::NotFound))
    ));
    for result in [
        create_space_as_owner(custom, owner, private).await,
        change_access(custom, owner, SPACE, duplicate).await,
    ] {
        let error = result.err().context("expected a refusal")?;
        assert_eq!(error.code(), "space.capacity");
        assert_eq!(
            error.to_string(),
            "There is no room for another Private space."
        );
    }
    assert_eq!(count_private_spaces(&fixture.database, tenant).await?, 1);
    let other_tenant = Uuid::parse_str(FIRST_TENANT_ID)?;
    assert_eq!(
        count_private_spaces(&fixture.database, other_tenant).await?,
        0
    );
    let after = read_space(state, owner, SPACE).await?;
    assert_eq!(after.visibility, before.visibility);
    assert_eq!(after.settings.joining_role, before.settings.joining_role);
    assert!(
        read_space(state, owner, "another-private-space")
            .await
            .is_err()
    );
    assert_eq!(persisted_event_count(&fixture.database).await?, event_count);
    Ok(())
}

async fn persisted_event_count(connection: &impl ConnectionTrait) -> anyhow::Result<i64> {
    let count = Query::select()
        .expr(Func::count(Expr::col(Alias::new("id"))))
        .from(Alias::new("event"))
        .to_owned();
    let row = connection.query_one(&count).await?;
    Ok(row.context("expected event count")?.try_get_by_index(0)?)
}

fn access_change(
    visibility: Option<SpaceVisibility>,
    joining_role: Option<SpaceRole>,
    adders: Option<SpaceAdders>,
) -> Result<SpaceChanges, SpaceInputError> {
    let access = (visibility, joining_role, adders);
    SpaceChanges::with_access(None, None, None, (None, None), access)
}

async fn change_access(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    change: SpaceChanges,
) -> Result<lorebay_core::Space, SpaceError> {
    state
        .run_write(async |write| change_space(write, caller, space, change).await)
        .await
}

pub(super) fn observe_space_deletion(
    spaces: &Arc<Mutex<Vec<String>>>,
    refuse: bool,
) -> Arc<dyn lorebay_core::Entitlements> {
    Arc::new(SpaceAllowance::Delete {
        spaces: spaces.clone(),
        refuse,
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "Test policies supply deliberately verbatim refusal text"
)]
async fn delete_allowance(
    tx: &DatabaseTransaction,
    ask: &WriteAsk<'_>,
    spaces: &Mutex<Vec<String>>,
    refuse: bool,
) -> anyhow::Result<Allowance> {
    let space = ask.space_id.context("canonical space ID")?;
    let caller = ask.caller.context("space deletion caller")?;
    lorebay_core::space_storage_in(tx, &caller.tenant_id, space).await?;
    spaces
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(space.to_owned());
    Ok(if refuse {
        Allowance::Refused(Refusal {
            kind: RefusalKind::Rule,
            code: "access.role_not_allowed",
            sentence: Message::verbatim("Space deletions are paused."),
            members: Default::default(),
        })
    } else {
        Allowance::Allowed
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "Test policies supply deliberately verbatim refusal text"
)]
async fn private_allowance(
    tx: &DatabaseTransaction,
    ask: &WriteAsk<'_>,
    existing: &str,
) -> anyhow::Result<Allowance> {
    let caller = ask.caller.context("space settings require a caller")?;
    match ask.operation {
        WriteOperation::ChangeSpace => assert!(ask.space_id.is_some()),
        WriteOperation::CreateSpace => {
            assert!(ask.space_id.is_none());
            active_space_count_in(tx, &caller.tenant_id).await?;
        }
        _ => anyhow::bail!("only space creation and settings ask this rule"),
    }
    if ask.subject != Some(WriteSubject::SpaceVisibility(SpaceVisibility::Private)) {
        let expected = (ask.operation == WriteOperation::CreateSpace)
            .then_some(WriteSubject::SpaceVisibility(SpaceVisibility::Open));
        assert_eq!(ask.subject, expected);
        return Ok(Allowance::Allowed);
    }
    if ask.space_id == Some(existing)
        || count_private_spaces(tx, Uuid::parse_str(&caller.tenant_id)?).await? == 0
    {
        return Ok(Allowance::Allowed);
    }
    Ok(Allowance::Refused(Refusal {
        kind: RefusalKind::Limit,
        code: "space.capacity",
        sentence: Message::verbatim("There is no room for another Private space."),
        members: Default::default(),
    }))
}

#[tokio::test]
async fn archive_space_cannot_switch_targets_or_restore_without_allowance() {
    with_postgres(async |fixture| check_archive_allowance(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_archive_allowance(fixture).await.unwrap()).await;
}

async fn check_archive_allowance(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let first = read_space(state, owner, SPACE).await?;
    let second = create_space_as_owner(state, owner, NewSpace::new("Other".into(), None)?).await?;
    state
        .run_write(async |write| {
            change_space(
                write,
                owner,
                SPACE,
                SpaceChanges::new(None, None, Some("renamed".into()), None, None)?,
            )
            .await
        })
        .await?;
    let custom = fixture.state_with(Gates {
        entitlements: Some(Arc::new(SpaceAllowance::Archive {
            original: Uuid::parse_str(&first.id)?,
            replacement: Uuid::parse_str(&second.id)?,
        })),
        ..Gates::default()
    });
    assert_eq!(
        super::helpers::archive_space_confirmed(&custom, owner, SPACE)
            .await
            .err()
            .context("expected refusal")?
            .code(),
        "server.timeout"
    );
    assert_eq!(read_space(state, owner, SPACE).await?.id, first.id);
    for id in [&first.id, &second.id] {
        assert_eq!(read_space(state, owner, id).await?.state, "active");
    }
    check_restore_allowance(fixture, &custom).await
}

async fn check_restore_allowance(fixture: &Fixture, custom: &LibraryState) -> anyhow::Result<()> {
    use lorebay_core::restore_space;
    let (state, owner) = (&fixture.state, &fixture.person);
    let admin = org_member(state, &Default::default(), owner, "operator", &[SPACE])
        .await
        .0;
    change_space_member_role(state, owner, SPACE, "operator", SpaceRole::Admin).await?;
    assert_eq!(
        super::helpers::archive_space_confirmed(state, &admin, SPACE)
            .await
            .err()
            .context("expected refusal")?
            .code(),
        "access.role_not_allowed"
    );
    super::helpers::archive_space_confirmed(state, owner, SPACE).await?;
    assert_eq!(
        restore_space(state, &admin, SPACE)
            .await
            .err()
            .context("expected refusal")?
            .code(),
        "access.role_not_allowed"
    );
    let refusal = restore_space(custom, owner, SPACE)
        .await
        .err()
        .context("expected refusal")?;
    assert_eq!(refusal.code(), "space.capacity");
    assert_eq!(read_space(state, owner, SPACE).await?.state, "archived");
    Ok(())
}

#[tokio::test]
async fn person_joins_an_open_space_at_its_joining_role() {
    with_postgres(async |fixture| check_person_join(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_person_join(fixture).await.unwrap()).await;
}

async fn check_person_join(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{SpaceRoleCapInput, change_space_role_cap};
    let (state, owner) = (&fixture.state, &fixture.person);
    let space =
        create_space_as_owner(state, owner, NewSpace::new("Joinable".into(), None)?).await?;
    let (person, id) = org_member(state, &Default::default(), owner, "joiner", &[]).await;
    change_access(
        state,
        owner,
        &space.id,
        access_change(None, Some(SpaceRole::Admin), None)?,
    )
    .await?;
    state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &person.tenant_id,
                TenantKind::Org,
                &id,
                None,
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Access policy")?,
                true,
            )
            .await
        })
        .await?;
    check_person_join_refusal(fixture, &person, &space.slug).await?;
    check_direct_join_policy(fixture, &person, &space.id).await?;
    let records = Records::default();
    let recording = fixture.recording_state(&records);
    let joined = person_join(&recording, &person, &space.slug).await?;
    assert_eq!(joined.role, SpaceRole::Admin);
    assert_eq!(
        joined.space_role_cap.as_ref().map(|cap| cap.role),
        Some(SpaceRole::Viewer)
    );
    assert!(!joined.through_reach);
    assert_eq!(
        read_space(state, &person, &space.id).await?.role,
        SpaceRole::Viewer
    );
    change_access(
        state,
        owner,
        &space.id,
        access_change(None, Some(SpaceRole::Viewer), None)?,
    )
    .await?;
    let repeated = person_join(&recording, &person, &space.id).await?;
    assert_eq!(repeated.role, joined.role);
    assert_eq!(repeated.space_role_cap, joined.space_role_cap);
    check_person_join_record(&records, &space.id, &person.person_id)?;
    check_person_join_state(fixture, &person, &space).await
}

async fn check_person_join_refusal(
    fixture: &Fixture,
    person: &Caller,
    space: &str,
) -> anyhow::Result<()> {
    let refused = fixture.state_with(Gates {
        entitlements: Some(Arc::new(SpaceAllowance::Join)),
        ..Gates::default()
    });
    let before = persisted_event_count(&fixture.database).await?;
    let error = person_join(&refused, person, space)
        .await
        .err()
        .context("expected the Host to refuse the join")?;
    assert!(
        matches!(error, lorebay_core::SpaceMemberError::Caller(ref error) if error.code() == "space.capacity")
    );
    assert_eq!(error.to_string(), "There is no room to join another space.");
    assert!(matches!(
        read_space(&fixture.state, person, space).await,
        Err(SpaceError::Access(lorebay_core::SpaceAccessError::NotFound))
    ));
    assert_eq!(persisted_event_count(&fixture.database).await?, before);
    Ok(())
}

async fn check_direct_join_policy(
    fixture: &Fixture,
    person: &Caller,
    open: &str,
) -> anyhow::Result<()> {
    let refused = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(PersonWritePolicy {
            armed: AtomicBool::new(true),
            ..Default::default()
        })),
        ..Gates::default()
    });
    for id in [Uuid::parse_str(open)?, Uuid::now_v7()] {
        let reference = id.to_string();
        let pinned = refused
            .run_write(async |write| {
                lorebay_core::join_space_at_in(write, person, &reference, id).await
            })
            .await;
        for result in [person_join(&refused, person, &reference).await, pinned] {
            let error = result
                .err()
                .context("expected the caller policy to refuse the join")?;
            assert_eq!(error.code(), "test.policy_refused");
            assert_eq!(error.to_string(), "Refused by test policy.");
        }
    }
    Ok(())
}

async fn person_join(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<lorebay_core::SpaceMember, lorebay_core::SpaceMemberError> {
    state
        .run_write(async |write| lorebay_core::join_space_in(write, caller, space).await)
        .await
}

fn check_person_join_record(records: &Records, space: &str, person: &str) -> anyhow::Result<()> {
    let committed = records.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
    let events: Vec<_> = committed.iter().flatten().collect();
    let [entry] = events.as_slice() else {
        anyhow::bail!("expected exactly one JoinSpace operation");
    };
    assert_eq!(entry.operation, WriteOperation::JoinSpace);
    assert_eq!(entry.event_kind, Some(lorebay_core::MEMBER_JOINED));
    assert_eq!(json!(entry.metadata), json!({"member_state": "active"}));
    let [reference] = entry.refs.as_slice() else {
        anyhow::bail!("expected one person reference");
    };
    assert_eq!(reference.space_id, Some(Uuid::parse_str(space)?));
    let object = reference
        .record
        .as_ref()
        .context("expected a person reference")?;
    assert_eq!(object.kind, "person");
    assert_eq!(object.id, Uuid::parse_str(person)?);
    Ok(())
}

async fn check_person_join_state(
    fixture: &Fixture,
    member: &Caller,
    space: &lorebay_core::Space,
) -> anyhow::Result<()> {
    let (state, owner) = (&fixture.state, &fixture.person);
    let (id, name) = (&space.id, "late-joiner");
    let (outsider, _) = org_member(state, &Default::default(), owner, name, &[]).await;
    for (scope, sentence) in [
        (
            SpaceHoldScope::Space(Uuid::parse_str(&space.id)?),
            "Space review in progress.",
        ),
        (SpaceHoldScope::Tenant, "Org review in progress."),
    ] {
        let hold = lorebay_core::SpaceHoldInput::builder()
            .reason("review_required")
            .sentence(message!(
                hold_messages,
                "review-required",
                sentence = MessageValue::Text(sentence.into())
            ))
            .build();
        change_space_hold(state, &owner.tenant_id, scope, Some(hold)).await?;
        for caller in [member, &outsider] {
            let error = person_join(state, caller, &space.slug)
                .await
                .err()
                .context("expected a state refusal")?;
            assert!(matches!(
                &error,
                SpaceMemberError::Access(SpaceAccessError::Held { .. })
            ));
            assert_eq!(error.to_string(), sentence);
        }
        change_space_hold(state, &owner.tenant_id, scope, None).await?;
    }
    add_space_member(state, owner, id, name, SpaceRole::Contributor).await?;
    super::helpers::leave_space_confirmed(
        state,
        &outsider,
        id,
        &lorebay_core::LeaveRecipients::default(),
    )
    .await?;
    super::helpers::archive_space_confirmed(state, owner, &space.id).await?;
    for (caller, name) in [(member, "Joinable"), (&outsider, "The space")] {
        let error = person_join(state, caller, &space.slug)
            .await
            .err()
            .context("expected an archive refusal")?;
        assert!(matches!(
            &error,
            SpaceMemberError::Access(SpaceAccessError::Archived { .. })
        ));
        assert_eq!(
            error.to_string(),
            format!("{name} is archived. Ask an Owner to restore it in the space's Settings.")
        );
    }
    Ok(())
}

#[tokio::test]
async fn active_space_count_drops_on_archive_and_rises_on_restore() {
    with_postgres(async |fixture| check_active_space_limit(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_active_space_limit(fixture).await.unwrap()).await;
}

async fn check_active_space_limit(fixture: &Fixture) -> anyhow::Result<()> {
    let owner = &fixture.person;
    let (state, db) = (&fixture.state, &fixture.database);
    create(fixture, SECOND_TENANT_ID, "Empty", "empty-org").await?;
    assert_eq!(active_space_count_in(db, SECOND_TENANT_ID).await?, 0);
    let missing = active_space_count_in(db, FIRST_TENANT_ID).await;
    assert!(matches!(missing, Err(SpaceAccessError::NotFound)));
    let primary =
        create_space_as_owner(state, owner, NewSpace::new("Primary".into(), None)?).await?;
    let private =
        NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
    let room = create_space_as_owner(state, owner, private).await?;
    let scope = SpaceHoldScope::Space(Uuid::parse_str(&room.id)?);
    hold_for_review(state, &owner.tenant_id, scope).await?;
    check_space_counts(fixture, 2).await?;
    change_space_hold(state, &owner.tenant_id, scope, None).await?;
    let archived =
        create_space_as_owner(state, owner, NewSpace::new("Saved room".into(), None)?).await?;
    for id in [&archived.id, &room.id] {
        super::helpers::archive_space_confirmed(state, owner, id).await?;
    }
    check_space_counts(fixture, 1).await?;
    seed_finite_space_limit(fixture, 2).await?;
    let bounded = fixture.state_with(Gates {
        entitlements: Some(default_entitlements(AuditLog::Off)),
        ..Gates::default()
    });
    restore_space(&bounded, owner, &room.id).await?;
    check_space_counts(fixture, 2).await?;
    let events = persisted_event_count(db).await?;
    restore_space(&bounded, owner, &room.id).await?;
    check_space_counts(fixture, 2).await?;
    let create =
        create_space_as_owner(&bounded, owner, NewSpace::new("At capacity".into(), None)?).await;
    let refusal = create.err().context("creation at limit")?;
    assert_eq!(refusal.code(), "space.limit_reached");
    assert_eq!(
        restore_space(&bounded, owner, &archived.id)
            .await
            .err()
            .context("restore at limit")?
            .code(),
        "space.limit_reached"
    );
    assert_eq!(
        read_space(state, owner, &archived.id).await?.state,
        "archived"
    );
    assert_eq!(persisted_event_count(db).await?, events);
    check_restore_previews(fixture, &primary.id, &archived.id).await
}

async fn check_space_counts(fixture: &Fixture, expected: u64) -> anyhow::Result<()> {
    let tenant = &fixture.person.tenant_id;
    let read = fixture.database.begin().await?;
    assert_eq!(active_space_count_in(&read, tenant).await?, expected);
    assert_eq!(
        count_private_spaces(&read, Uuid::parse_str(tenant)?).await?,
        1
    );
    read.commit().await?;
    Ok(())
}

async fn check_restore_previews(
    fixture: &Fixture,
    active: &str,
    archived: &str,
) -> anyhow::Result<()> {
    let state = fixture.state_with(Gates {
        entitlements: Some(Arc::new(SpaceAllowance::RestorePreview)),
        ..Gates::default()
    });
    let foreign = Caller {
        tenant_id: SECOND_TENANT_ID.to_owned(),
        person_id: Uuid::now_v7().to_string(),
        ..fixture.person.clone()
    };
    add_identity(
        &fixture.state,
        SECOND_TENANT_ID,
        TenantKind::Org,
        &foreign.person_id,
    )
    .await?;
    let foreign_space = create_space_as_owner(
        &fixture.state,
        &foreign,
        NewSpace::new("Other room".into(), None)?,
    )
    .await?;
    super::helpers::archive_space_confirmed(&fixture.state, &foreign, &foreign_space.id).await?;
    let owner = &fixture.person;
    let tx = fixture.database.begin().await?;
    let predicted = |space_id| WriteAsk {
        operation: WriteOperation::RestoreSpace,
        caller: Some(owner),
        space_id,
        subject: None,
    };
    let preview = async |space_id| state.preview_entitlements(&tx, &predicted(space_id)).await;
    for id in [
        None,
        Some("bad-id"),
        Some(FIRST_TENANT_ID),
        Some(active),
        Some(foreign_space.id.as_str()),
    ] {
        assert_eq!(preview(id).await?, Preview::default());
    }
    assert_eq!(
        preview(Some(archived))
            .await?
            .refusal
            .context("archive consumes a new active slot on restore")?
            .code,
        "space.limit_reached"
    );
    check_closed_restore_previews(fixture, &state, &tx, &predicted(Some(archived))).await?;
    tx.rollback().await?;
    Ok(())
}

async fn check_closed_restore_previews(
    fixture: &Fixture,
    state: &LibraryState,
    tx: &DatabaseTransaction,
    ask: &WriteAsk<'_>,
) -> anyhow::Result<()> {
    let tenant = &fixture.person.tenant_id;
    let tombstoned = tx.begin().await?;
    let id = Uuid::parse_str(ask.space_id.context("archived space ID")?)?;
    let scope = Scope {
        kind: ScopeKind::Space,
        id,
    };
    erase_storage_scope(&tombstoned, scope, tenant, ErasureCause::Deletion).await;
    assert_eq!(
        state.preview_entitlements(&tombstoned, ask).await?,
        Preview::default()
    );
    tombstoned.rollback().await?;
    fixture
        .state
        .run_write_in_transaction(tx, async |write| {
            delete_tenant(write, None, tenant, TenantKind::Org, &fixture.registry).await
        })
        .await?;
    assert_eq!(
        state.preview_entitlements(tx, ask).await?,
        Preview::default()
    );
    Ok(())
}

const UUID_USERNAME: &str = "019b0200-0000-7000-8000-000000000100";

#[tokio::test]
async fn add_member_names_subject_person_in_preview_and_write() {
    with_postgres(async |fixture| check_add_member_asks(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_add_member_asks(fixture).await.unwrap()).await;
}

async fn check_add_member_asks(fixture: &Fixture) -> anyhow::Result<()> {
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let state = &fixture.state;
    let space = create_space_as_owner(state, &owner, NewSpace::new("Roster".into(), None)?).await?;
    let (person, id) = org_member(state, &Default::default(), &owner, UUID_USERNAME, &[]).await;
    change_access(
        state,
        &owner,
        &space.id,
        access_change(None, Some(SpaceRole::Admin), None)?,
    )
    .await?;
    let cap = SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Access policy")?;
    let tenant = owner.tenant_id.as_str();
    state
        .run_write(async |write| {
            change_space_role_cap(write, tenant, TenantKind::Org, &id, None, cap, true).await
        })
        .await?;
    let recorder = Arc::new(MemberAsks {
        expected: (owner.clone(), space.id.clone(), id.clone()),
        previews: Mutex::default(),
        changed_role: AtomicBool::default(),
        refuse: AtomicBool::default(),
    });
    let policy = Arc::new(PersonWritePolicy::default());
    let state_with = |registered| {
        fixture.state_with(Gates {
            entitlements: Some(Arc::new(SpaceAllowance::Member {
                recorder: recorder.clone(),
                registered,
            })),
            caller_policy: Some(policy.clone()),
            caller: Some(recorder.clone()),
            ..Gates::default()
        })
    };
    let mut stale = owner.clone();
    stale.org_role = None;
    preview_add_member(&state_with(false), &stale, &space.slug, &id, None).await?;
    let custom = state_with(true);
    let before = persisted_event_count(&fixture.database).await?;
    let added = add_space_member(&custom, &owner, &space.slug, &id, None).await?;
    assert!(added.added, "a stale default role restarts the admission");
    assert_eq!(added.member.role, SpaceRole::Admin);
    assert_eq!(
        read_space(state, &person, &space.id).await?.role,
        SpaceRole::Viewer
    );
    assert_eq!(persisted_event_count(&fixture.database).await?, before + 1);
    assert_eq!(policy.asks.load(Ordering::SeqCst), 3);
    recorder.check(&[true, false, false]);
    check_member_reactivation(fixture, (&custom, &owner), (&space.id, &id), &recorder).await
}

async fn check_member_reactivation(
    fixture: &Fixture,
    (state, owner): (&LibraryState, &Caller),
    (space, person): (&str, &str),
    recorder: &MemberAsks,
) -> anyhow::Result<()> {
    let prior = persisted_event_count(&fixture.database).await?;
    let preview = preview_add_member(state, owner, space, person, None).await?;
    assert_eq!(preview, Preview::default());
    let repeat = add_space_member(state, owner, space, person, None).await?;
    assert!(!repeat.added);
    recorder.check(&[]);
    assert_eq!(persisted_event_count(&fixture.database).await?, prior);
    let base = &fixture.state;
    super::helpers::remove_space_member_confirmed(base, owner, space, person).await?;
    let prior = persisted_event_count(&fixture.database).await?;
    recorder.refuse.store(true, Ordering::SeqCst);
    let outcome = add_space_member(state, owner, space, person, SpaceRole::Viewer).await;
    assert!(matches!(
        outcome,
        Err(SpaceMemberError::Caller(CallerError::Refused(refusal)))
            if refusal.code == "space.capacity"
    ));
    assert_eq!(persisted_event_count(&fixture.database).await?, prior);
    let read = fixture.database.begin().await?;
    assert_eq!(read_role(&read, person, space).await?, None);
    read.commit().await?;
    recorder.refuse.store(false, Ordering::SeqCst);
    let restored = add_space_member(state, owner, space, person, SpaceRole::Viewer).await?;
    assert!(restored.added);
    assert_eq!(restored.member.role, SpaceRole::Viewer);
    recorder.check(&[false, false]);
    assert_eq!(persisted_event_count(&fixture.database).await?, prior + 1);
    Ok(())
}

struct MemberAsks {
    expected: (Caller, String, String),
    previews: Mutex<Vec<bool>>,
    changed_role: AtomicBool,
    refuse: AtomicBool,
}

impl MemberAsks {
    fn record(&self, ask: &WriteAsk<'_>, preview: bool) {
        let (caller, space, person) = &self.expected;
        assert_eq!(ask.operation, WriteOperation::AddMember);
        assert_eq!(ask.caller, Some(caller));
        assert_eq!(ask.space_id, Some(space.as_str()));
        assert_eq!(ask.subject, Some(WriteSubject::Person(person)));
        self.previews
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(preview);
    }

    fn check(&self, previews: &[bool]) {
        let mut recorded = self.previews.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(take(&mut *recorded), previews);
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    async fn allow(
        &self,
        tx: &DatabaseTransaction,
        ask: &WriteAsk<'_>,
    ) -> anyhow::Result<Allowance> {
        self.record(ask, false);
        if self.refuse.load(Ordering::SeqCst) {
            return Ok(Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Limit)
                    .code("space.capacity")
                    .sentence(Message::verbatim("There is no room for another member."))
                    .build(),
            ));
        }
        if !self.changed_role.swap(true, Ordering::SeqCst) {
            let id = Uuid::parse_str(ask.space_id.context("canonical space ID")?)?;
            tx.execute(
                &Query::update()
                    .table(Alias::new("space"))
                    .value(Alias::new("joining_role"), "viewer")
                    .and_where(Expr::col(Alias::new("id")).eq(id))
                    .to_owned(),
            )
            .await?;
        }
        Ok(Allowance::Allowed)
    }
}

impl CallerResolver for MemberAsks {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        ready(Ok(None)).boxed()
    }

    fn read_caller_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        ready(Ok(Some(Caller {
            org_role: self.expected.0.org_role,
            ..caller.clone()
        })))
        .boxed()
    }
}

async fn move_slug(tx: &DatabaseTransaction, space: Uuid) -> anyhow::Result<()> {
    tx.execute(
        &Query::update()
            .table(Alias::new("space_slug"))
            .value(Alias::new("space_id"), space)
            .and_where(Expr::col(Alias::new("slug")).eq(SPACE))
            .to_owned(),
    )
    .await?;
    Ok(())
}

enum SpaceAllowance {
    Archive {
        original: Uuid,
        replacement: Uuid,
    },
    Delete {
        spaces: Arc<Mutex<Vec<String>>>,
        refuse: bool,
    },
    Join,
    Member {
        recorder: Arc<MemberAsks>,
        registered: bool,
    },
    Private {
        existing: String,
    },
    RestorePreview,
}

impl lorebay_core::Entitlements for SpaceAllowance {
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        async move {
            let (original, replacement) = match self {
                Self::Archive {
                    original,
                    replacement,
                } => (original, replacement),
                Self::Delete { spaces, refuse } => {
                    return delete_allowance(tx, ask, spaces, *refuse).await;
                }
                Self::Join => {
                    assert_eq!(ask.space_id, None);
                    return Ok(Allowance::Refused(
                        Refusal::builder()
                            .kind(RefusalKind::Limit)
                            .code("space.capacity")
                            .sentence(Message::verbatim("There is no room to join another space."))
                            .build(),
                    ));
                }
                Self::Private { existing } => return private_allowance(tx, ask, existing).await,
                Self::Member { recorder, .. } => return recorder.allow(tx, ask).await,
                Self::RestorePreview => return Ok(Allowance::Allowed),
            };
            if ask.operation == WriteOperation::RestoreSpace {
                return Ok(Allowance::Refused(Refusal {
                    kind: RefusalKind::Limit,
                    code: "space.capacity",
                    sentence: Message::verbatim("There is no room to restore the space."),
                    members: Default::default(),
                }));
            }
            assert_eq!(ask.space_id, Some(original.to_string().as_str()));
            move_slug(tx, *replacement).await?;
            Ok(Allowance::Allowed)
        }
        .boxed()
    }

    fn capabilities(&self) -> lorebay_core::EntitlementsCapabilities {
        lorebay_core::EntitlementsCapabilities {
            operations: match self {
                Self::Archive { .. } => {
                    &[WriteOperation::ArchiveSpace, WriteOperation::RestoreSpace]
                }
                Self::Private { .. } => &[WriteOperation::ChangeSpace, WriteOperation::CreateSpace],
                Self::Delete { .. } => &[WriteOperation::DeleteSpace],
                Self::Join => &[WriteOperation::JoinSpace],
                Self::Member {
                    registered: true, ..
                } => &[WriteOperation::AddMember],
                Self::Member {
                    registered: false, ..
                }
                | Self::RestorePreview => &[],
            },
            ..lorebay_core::AllowAll.capabilities()
        }
    }

    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        lorebay_core::AllowAll.audit_enabled(db, tenant, at)
    }

    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: lorebay_core::LimitSubject<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Vec<lorebay_core::Limit>>> {
        lorebay_core::AllowAll.limits(db, subject)
    }

    fn preview<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<lorebay_core::Preview>> {
        if let Self::Member { recorder, .. } = self {
            recorder.record(ask, true);
        }
        if matches!(self, Self::RestorePreview) && ask.operation == WriteOperation::RestoreSpace {
            return ready(Ok(Preview {
                refusal: Some(
                    Refusal::builder()
                        .kind(RefusalKind::Limit)
                        .code("space.limit_reached")
                        .sentence(Message::default())
                        .build(),
                ),
                ..Preview::default()
            }))
            .boxed();
        }
        lorebay_core::AllowAll.preview(db, ask)
    }

    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a lorebay_core::StoreAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        lorebay_core::AllowAll.check_store(tx, ask)
    }

    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        lorebay_core::AllowAll.settle_store(tx, id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [lorebay_core::FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        lorebay_core::AllowAll.free_bytes(tx, freed, origin)
    }
}

#[tokio::test]
async fn list_people_finds_and_orders_names_by_folded_letters() {
    with_postgres(async |fixture| assert_folded_people(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_folded_people(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_space_members_finds_and_orders_names_by_folded_letters() {
    with_postgres(async |fixture| assert_folded_members(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_folded_members(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn list_spaces_finds_and_orders_names_by_folded_letters() {
    with_postgres(async |fixture| assert_folded_spaces(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_folded_spaces(fixture).await.unwrap()).await;
}

async fn add_named_person(fixture: &Fixture, username: &str, name: &str) -> anyhow::Result<Caller> {
    let id = Uuid::now_v7().to_string();
    let details = PersonDetails::new(username.to_owned(), name.to_owned())?;
    fixture
        .state
        .run_write(async |write| add_person(write, TENANT_ID, TenantKind::Org, &id, details).await)
        .await?;
    Ok(Caller {
        person_id: id,
        ..fixture.person.clone()
    })
}

async fn assert_folded_people(fixture: &Fixture) -> anyhow::Result<()> {
    for (username, name) in [
        ("zoe", "Zoe"),
        ("wang", "\u{738B}\u{5C0F}\u{660E}"),
        ("emile", "Émile"),
        ("lukasz", "Łukasz"),
        ("jose", "José"),
        ("bob", "bob"),
    ] {
        add_named_person(fixture, username, name).await?;
    }
    for sort in [PeopleSort::Name, PeopleSort::Role] {
        assert_eq!(
            people_found(fixture, sort, None).await?,
            [
                "alice",
                "bob",
                "Émile",
                "José",
                "Łukasz",
                "Zoe",
                "\u{738B}\u{5C0F}\u{660E}"
            ]
        );
    }
    for (find, name) in [
        ("jose", "José"),
        ("\u{738B}", "\u{738B}\u{5C0F}\u{660E}"),
        ("\u{5C0F}\u{660E}", "\u{738B}\u{5C0F}\u{660E}"),
    ] {
        assert_eq!(
            people_found(fixture, PeopleSort::Name, Some(find)).await?,
            [name],
            "{find}"
        );
    }
    let invisible = people_found(fixture, PeopleSort::Name, Some("\u{200B}")).await?;
    assert!(invisible.is_empty());
    Ok(())
}

async fn people_found(
    fixture: &Fixture,
    sort: PeopleSort,
    find: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    let mut names = Vec::new();
    let mut cursor = None;
    loop {
        let options = PeopleListOptions::builder()
            .sort(sort)
            .find(find.map(str::to_owned))
            .page(PageOptions::new(Some(2), cursor, PageSizes::default())?)
            .build();
        let listed = list_directory_people(&fixture.state, &fixture.person, options).await?;
        names.extend(listed.items.into_iter().map(|item| item.person.name));
        cursor = listed.next_cursor;
        if cursor.is_none() {
            return Ok(names);
        }
    }
}

async fn assert_folded_members(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    for (username, name) in [("zoe", "Zoe"), ("emile", "Émile")] {
        add_named_person(fixture, username, name).await?;
        let role = SpaceRole::Contributor;
        add_space_member(&fixture.state, &fixture.person, SPACE, username, role).await?;
    }
    for name in ["Zeta", "Émile bot"] {
        let agent = fixture.agent_named(&fixture.person, name).await;
        fixture.join_agent(&agent, SPACE).await;
    }
    for (q, expected) in [
        (
            None,
            &["alice", "Émile bot", "research", "Zeta", "Émile", "Zoe"][..],
        ),
        (Some("emile"), &["alice", "Émile bot", "Émile"]),
        (Some("bot emile"), &["alice", "Émile bot"]),
        (Some("\u{200B}"), &[]),
    ] {
        assert_eq!(members_found(fixture, q).await?, expected, "{q:?}");
    }
    Ok(())
}

/// Each person, then their agents, following pages of one person.
async fn members_found(fixture: &Fixture, q: Option<&str>) -> anyhow::Result<Vec<String>> {
    let filters = lorebay_core::SpaceMemberFilters {
        q: q.map(|q| q.to_owned().try_into()).transpose()?,
        ..Default::default()
    };
    let mut names = Vec::new();
    let mut cursor = None;
    loop {
        let options = PageOptions::new(Some(1), cursor, PageSizes::default())?;
        let listed = lorebay_core::list_space_members(
            &fixture.state,
            &fixture.person,
            SPACE,
            options,
            filters.clone(),
        )
        .await?;
        for group in listed.items {
            names.push(group.person.name);
            names.extend(group.agents.into_iter().map(|agent| agent.agent.name));
        }
        cursor = listed.next_cursor;
        if cursor.is_none() {
            return Ok(names);
        }
    }
}

async fn assert_folded_spaces(fixture: &Fixture) -> anyhow::Result<()> {
    let reader = add_named_person(fixture, "reader", "Reader").await?;
    // Folds to 120 letters, over the limit of a real name, and ends the first page.
    let long = "ß".repeat(60);
    let (state, owner) = (&fixture.state, &fixture.person);
    for (slug, name, joined) in [
        ("zoe", "Zoe", true),
        ("long", long.as_str(), true),
        ("bob", "bob", true),
        ("lukasz", "Łukasz", false),
        ("alpha", "alpha", false),
        ("emile", "Émile board", false),
    ] {
        let input = NewSpace::new(name.to_owned(), Some(slug.to_owned()))?
            .with_visibility(SpaceVisibility::Open);
        create_space_as_owner(state, owner, input).await?;
        if joined {
            add_space_member(state, owner, slug, "reader", SpaceRole::Viewer).await?;
        }
    }
    assert_eq!(
        spaces_found(fixture, &reader, None).await?,
        ["bob", &long, "Zoe", "alpha", "Émile board", "Łukasz"]
    );
    for (q, expected) in [
        ("board emile", vec!["Émile board"]),
        ("lukasz", vec!["Łukasz"]),
        ("zoë", vec!["Zoe"]),
        ("\u{200B}", vec![]),
    ] {
        assert_eq!(
            spaces_found(fixture, &reader, Some(q)).await?,
            expected,
            "{q}"
        );
    }
    Ok(())
}

async fn spaces_found(
    fixture: &Fixture,
    caller: &Caller,
    q: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    let q = q.map(|q| q.to_owned().try_into()).transpose()?;
    let mut names = Vec::new();
    let mut cursor = None;
    loop {
        let options = PageOptions::new(Some(2), cursor, PageSizes::default())?;
        let listed = list_spaces(&fixture.state, caller, options, q.as_ref()).await?;
        names.extend(listed.items.into_iter().map(|item| match item {
            lorebay_core::ListedSpace::Found(space) => space.name,
            lorebay_core::ListedSpace::Member(space) => space.name,
            lorebay_core::ListedSpace::Open(space) => space.identity.name,
        }));
        cursor = listed.next_cursor;
        if cursor.is_none() {
            return Ok(names);
        }
    }
}

#[tokio::test]
async fn join_prompt_ignores_older_tool_when_latest_code_is_unsupported() {
    with_sqlite(async |fixture, _| unsupported_latest_tool(fixture).await.unwrap()).await;
}

async fn insert_connect_tool(
    fixture: &Fixture,
    owner: &Caller,
    account: Uuid,
    tool: &str,
    at: DateTime<FixedOffset>,
) -> anyhow::Result<()> {
    let insert = Query::insert()
        .into_table(Alias::new("space_connect_tool"))
        .columns([
            Alias::new("id"),
            Alias::new("tenant_id"),
            Alias::new("person_id"),
            Alias::new("account_id"),
            Alias::new("tool"),
            Alias::new("created_at"),
            Alias::new("updated_at"),
        ])
        .values_panic([
            Uuid::now_v7().into(),
            Uuid::parse_str(&owner.tenant_id)?.into(),
            Uuid::parse_str(owner.person_id())?.into(),
            account.into(),
            tool.into(),
            at.into(),
            at.into(),
        ])
        .to_owned();
    fixture.database.execute(&insert).await?;
    Ok(())
}

async fn read_unnamed_join_prompt(
    fixture: &Fixture,
    owner: &Caller,
) -> Result<SpaceJoinPrompt, AgentMembershipError> {
    get_space_join_prompt_for_tool(
        &fixture.state,
        owner,
        SPACE,
        JoinPromptRequest::builder()
            .tool(None)
            .connect_step(ConnectStep::UnlessLive)
            .naming(ToolNaming::Look)
            .build(),
        &[],
    )
    .await
}

async fn unsupported_latest_tool(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let owner = &fixture.person;
    let account = Uuid::now_v7();
    let older = Utc::now().fixed_offset();
    let newer = (Utc::now() + TimeDelta::seconds(60)).fixed_offset();
    insert_connect_tool(fixture, owner, account, "codex", older).await?;
    let read_codex = read_unnamed_join_prompt(fixture, owner).await?;
    assert_eq!(read_codex.last_named_tool.as_deref(), Some("codex"));
    insert_connect_tool(fixture, owner, account, "future-tool", newer).await?;
    let read = read_unnamed_join_prompt(fixture, owner).await;
    assert!(
        matches!(read, Err(AgentMembershipError::InvalidTool)),
        "{read:?}"
    );
    Ok(())
}

#[tokio::test]
async fn list_spaces_reports_last_change_at_and_readable_goal_health_for_members() {
    with_postgres(async |fixture| check_space_list_facts(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| check_space_list_facts(fixture).await.unwrap()).await;
}

async fn check_space_list_facts(fixture: &Fixture) -> anyhow::Result<()> {
    use super::declined_duplicates::RefuseReadTarget;

    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let (bob, _) = org_member(&fixture.state, &resolver, &fixture.person, "bob", &[]).await;
    let open = NewSpace::new("Open board".into(), Some("open-only".into()))?
        .with_visibility(SpaceVisibility::Open);
    create_space_as_owner(&fixture.state, &bob, open).await?;

    let before = list_spaces(&fixture.state, &fixture.person, page(), None).await?;
    let ListedSpace::Member(member) = &before.items[0] else {
        anyhow::bail!("expected member space first");
    };
    assert_eq!(member.last_change_at, Some(None));
    assert_eq!(member.goal_health, Some(SpaceGoalHealth::default()));
    let ListedSpace::Open(open) = &before.items[1] else {
        anyhow::bail!("expected open space second");
    };
    let open_json = serde_json::to_value(open)?;
    assert!(open_json.get("last_change_at").is_none());
    assert!(open_json.get("goal_health").is_none());

    let hidden = seed_goal_health(fixture).await?;
    super::catch_up::index_goal_events(fixture, "finding.added", 2).await;

    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_goal",
            target: hidden,
            agent_only: false,
        })),
        ..Gates::default()
    });
    let after = list_spaces(&state, &fixture.person, page(), None).await?;
    let ListedSpace::Member(member) = &after.items[0] else {
        anyhow::bail!("expected member space");
    };
    assert!(matches!(member.last_change_at, Some(Some(_))));
    assert_eq!(
        member.goal_health,
        Some(
            SpaceGoalHealth::builder()
                .off_track(1_u64)
                .at_risk(1_u64)
                .build()
        )
    );
    Ok(())
}

async fn private_space(state: &LibraryState, owner: &Caller, name: &str) -> anyhow::Result<Uuid> {
    let input = NewSpace::new(name.into(), None)?.with_visibility(SpaceVisibility::Private);
    Ok(Uuid::parse_str(
        &create_space_as_owner(state, owner, input).await?.id,
    )?)
}

async fn add_member_caller(
    fixture: &Fixture,
    name: &str,
    org_role: OrgRole,
) -> anyhow::Result<Caller> {
    let id = Uuid::now_v7().to_string();
    let user = name.to_ascii_lowercase();
    let details = PersonDetails::new(user.clone(), name.to_owned())?;
    fixture
        .state
        .run_write(async |w| {
            add_person(w, &fixture.person.tenant_id, TenantKind::Org, &id, details).await
        })
        .await?;
    Ok(Caller {
        person_id: id,
        org_role: Some(org_role),
        ..fixture.person.clone()
    })
}

async fn depart_and_return(
    state: &LibraryState,
    tenant: &str,
    person: &Caller,
    name: &str,
    username: &str,
) -> anyhow::Result<()> {
    state
        .run_write(async |w| remove_person(w, tenant, person.person_id()).await)
        .await?;
    rejoin_with(state, tenant, person, name, username).await
}

async fn rejoin_with(
    state: &LibraryState,
    tenant: &str,
    person: &Caller,
    name: &str,
    username: &str,
) -> anyhow::Result<()> {
    let details = PersonDetails::new(username.to_owned(), name.to_owned())?;
    state
        .run_write(async |w| {
            add_person(w, tenant, TenantKind::Org, person.person_id(), details).await
        })
        .await?;
    Ok(())
}

async fn set_vis(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    vis: SpaceVisibility,
) -> anyhow::Result<()> {
    let change = access_change(Some(vis), None, None)?;
    change_access(state, caller, space, change).await?;
    Ok(())
}

async fn former_owner_events(
    fixture: &Fixture,
    returning_adds: usize,
) -> anyhow::Result<Vec<lorebay_core::Event>> {
    let all = wait_for_events(&fixture.database, returning_adds, |ev| {
        ev.kind == "person.added" && ev.metadata.get("returning") == Some(&json!(true))
    })
    .await?;
    Ok(all
        .into_iter()
        .filter(|ev| ev.kind == MEMBER_FORMER_OWNER_RETURNED.name)
        .collect())
}

async fn rejoin_fixture(f: &Fixture, name: &str) -> anyhow::Result<(Caller, Caller, Uuid)> {
    let dana = add_member_caller(f, "Dana", OrgRole::Member).await?;
    let ben = add_member_caller(f, "Ben", OrgRole::Member).await?;
    let space = private_space(&f.state, &dana, name).await?;
    add_space_member(&f.state, &dana, &space.to_string(), "ben", SpaceRole::Admin).await?;
    Ok((dana, ben, space))
}

#[tokio::test]
async fn rejoin_emits_former_owner_event_and_skips_non_owners() {
    with_postgres(async |f| rejoin_emits_check(f).await.expect("postgres")).await;
    with_sqlite(async |f, _| rejoin_emits_check(f).await.expect("sqlite")).await;
}

async fn rejoin_emits_check(f: &Fixture) -> anyhow::Result<()> {
    let (dana, ben, space) = rejoin_fixture(f, "Private plans").await?;
    let _org_admin = add_member_caller(f, "Cora", OrgRole::Admin).await?;
    depart_and_return(&f.state, &f.person.tenant_id, &dana, "Dana", "dana").await?;
    let events = former_owner_events(f, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].refs.space_id, Some(space));
    assert_eq!(
        events[0].recipients,
        vec![Uuid::parse_str(ben.person_id())?]
    );
    Ok(())
}

async fn seed_goal_health(fixture: &Fixture) -> anyhow::Result<String> {
    fn at(key: &str) -> PursuitTarget<'_> {
        PursuitTarget {
            path_space: Some(SPACE),
            goal_id: key,
        }
    }
    for _ in 0..3 {
        let goal = fixture
            .state
            .run_write(async |w| set_goal(w, &fixture.person, SPACE, super::goals::input()).await)
            .await?;
        fixture
            .state
            .run_write(async |w| pursue_goal(w, &fixture.agent, at(&goal.key)).await)
            .await?;
    }
    let fail = NewFinding {
        verdict: Some(GoalVerdict::Fail),
        wording_version: Some(1),
        evidence: Some("https://ci.example.com/run/1".into()),
        ..Default::default()
    };
    for key in ["G-1", "G-3"] {
        fixture
            .state
            .run_write(async |w| add_finding(w, &fixture.agent, at(key), "C-1", fail.clone()).await)
            .await?;
    }
    let update = NewGoalUpdate {
        headline: Some("Slow review".into()),
        health: Some(GoalHealthValue::AtRisk),
        ..Default::default()
    };
    fixture
        .state
        .run_write(async |w| add_goal_update(w, &fixture.agent, at("G-2"), update).await)
        .await?;
    Ok(
        lorebay_core::get_goal(&fixture.state, &fixture.person, SPACE, "G-3", None)
            .await?
            .goal
            .id
            .to_string(),
    )
}

#[tokio::test]
async fn rejoin_setup_link_skips_offered_private_space_and_keeps_other() {
    with_postgres(async |f| rejoin_setup_link_check(f).await.expect("postgres")).await;
    with_sqlite(async |f, _| rejoin_setup_link_check(f).await.expect("sqlite")).await;
}

async fn rejoin_setup_link_check(f: &Fixture) -> anyhow::Result<()> {
    let (dana, ben, offered) = rejoin_fixture(f, "Offered").await?;
    let other = private_space(&f.state, &dana, "Other").await?;
    add_space_member(&f.state, &dana, &other.to_string(), "ben", SpaceRole::Admin).await?;
    f.state
        .run_write(async |w| remove_person(w, &f.person.tenant_id, dana.person_id()).await)
        .await?;
    let via = PersonAddVia::SetupLink {
        id: Uuid::now_v7(),
        revision: 1,
    };
    let offer = PersonAddOffer::builder()
        .account(Uuid::now_v7())
        .role(OrgRole::Member)
        .via(via)
        .build();
    let space_offer = SetupLinkSpaceOffer::builder()
        .space_id(offered)
        .role(SpaceRole::Owner)
        .given_by(Some(Uuid::parse_str(ben.person_id())?))
        .given_at(Some(Utc::now()))
        .build();
    let details = PersonDetails::new("dana".into(), "Dana".into())?;
    let state = f.state_with(Gates {
        caller_policy: Some(Arc::new(PersonWritePolicy::default())),
        ..Gates::default()
    });
    state
        .run_write(async |w| {
            w.ask_person_add_policy(&dana, via).await??;
            add_person_from_setup_link(w, &dana, details, offer).await?;
            assert_eq!(
                add_setup_link_spaces_in(w, &[space_offer]).await?,
                [offered]
            );
            anyhow::Ok(())
        })
        .await?;
    let events = former_owner_events(f, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].refs.space_id, Some(other));
    Ok(())
}

#[tokio::test]
async fn rejoin_skips_open_archived_co_owner_and_fresh_signup() {
    with_postgres(async |f| rejoin_skips_check(f).await.expect("postgres")).await;
    with_sqlite(async |f, _| rejoin_skips_check(f).await.expect("sqlite")).await;
}

async fn rejoin_skips_check(f: &Fixture) -> anyhow::Result<()> {
    let dana = add_member_caller(f, "Dana", OrgRole::Member).await?;
    let ben = add_member_caller(f, "Ben", OrgRole::Member).await?;
    let open_then_priv =
        create_space_as_owner(&f.state, &dana, NewSpace::new("Was Open".into(), None)?)
            .await?
            .id;
    let priv_then_open = private_space(&f.state, &dana, "Was Private").await?;
    let arch = private_space(&f.state, &dana, "Archived").await?;
    let co = private_space(&f.state, &dana, "Co-owned").await?;
    for (space, role) in [
        (open_then_priv.clone(), SpaceRole::Admin),
        (priv_then_open.to_string(), SpaceRole::Admin),
        (arch.to_string(), SpaceRole::Admin),
        (co.to_string(), SpaceRole::Owner),
    ] {
        add_space_member(&f.state, &dana, &space, "ben", role).await?;
    }
    f.state
        .run_write(async |w| remove_person(w, &f.person.tenant_id, dana.person_id()).await)
        .await?;
    set_vis(&f.state, &ben, &open_then_priv, SpaceVisibility::Private).await?;
    set_vis(
        &f.state,
        &ben,
        &priv_then_open.to_string(),
        SpaceVisibility::Open,
    )
    .await?;
    super::helpers::archive_space_confirmed(&f.state, &ben, &arch.to_string()).await?;
    rejoin_with(&f.state, &f.person.tenant_id, &dana, "Dana", "dana").await?;
    let _fresh = add_member_caller(f, "Dana New", OrgRole::Member).await?;
    assert!(former_owner_events(f, 1).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn rejoin_routes_to_latest_owner_notifies_once_and_guards_reads() {
    with_postgres(async |f| rejoin_routes_check(f).await.expect("postgres")).await;
    with_sqlite(async |f, _| rejoin_routes_check(f).await.expect("sqlite")).await;
}

async fn rejoin_routes_check(f: &Fixture) -> anyhow::Result<()> {
    let (dana, ben, space) = rejoin_fixture(f, "Plans").await?;
    let cora = add_member_caller(f, "Cora", OrgRole::Member).await?;
    let sid = space.to_string();
    f.state
        .run_write(async |w| remove_person(w, &f.person.tenant_id, dana.person_id()).await)
        .await?;
    add_space_member(&f.state, &ben, &sid, "cora", SpaceRole::Owner).await?;
    super::helpers::remove_space_member_confirmed(&f.state, &ben, &sid, ben.person_id()).await?;
    let rename = SpaceChanges::new(None, None, Some("renamed".into()), None, None)?;
    change_access(&f.state, &cora, &sid, rename).await?;
    rejoin_with(&f.state, &f.person.tenant_id, &dana, "Dana", "dana-v2").await?;
    let events = former_owner_events(f, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].recipients,
        vec![Uuid::parse_str(cora.person_id())?]
    );
    depart_and_return(&f.state, &f.person.tenant_id, &dana, "Dana", "dana-v2").await?;
    assert_eq!(former_owner_events(f, 2).await?.len(), 1);
    assert_former_owner_read_guards(f, (&cora, &ben), (&dana, space), events[0].id).await
}

async fn assert_former_owner_read_guards(
    f: &Fixture,
    (cora, ben): (&Caller, &Caller),
    (dana, space): (&Caller, Uuid),
    event_id: Uuid,
) -> anyhow::Result<()> {
    let tid = Uuid::parse_str(&f.person.tenant_id)?;
    let cora_id = Uuid::parse_str(cora.person_id())?;
    let dana_id = Uuid::parse_str(dana.person_id())?;
    let sid = space.to_string();
    let cand = NotificationReadCandidate::builder()
        .id(Uuid::now_v7())
        .agent_id(None)
        .event_id(Some(event_id))
        .kind(NotificationObjectKind::Notice)
        .refs(vec![("person".into(), dana_id), ("space".into(), space)])
        .space_id(Some(space))
        .type_key("spaces.former_owner_returned")
        .build();
    let check = |tenant, person| {
        let c = cand.clone();
        async move {
            read_notifications_in(&f.database, Some(tenant), Some(person), from_ref(&c))
                .await?
                .remove(&c.id)
                .context("missing decision")
        }
    };
    assert!(matches!(
        check(tid, cora_id).await?,
        NotificationReadDecision::Ready { .. }
    ));
    assert_eq!(
        check(Uuid::parse_str(OTHER_TENANT_ID)?, cora_id).await?,
        NotificationReadDecision::Denied
    );
    set_vis(&f.state, cora, &sid, SpaceVisibility::Open).await?;
    assert_eq!(check(tid, cora_id).await?, NotificationReadDecision::Denied);
    set_vis(&f.state, cora, &sid, SpaceVisibility::Private).await?;
    add_space_member(&f.state, cora, &sid, "ben", SpaceRole::Owner).await?;
    change_space_member_role(&f.state, ben, &sid, "cora", SpaceRole::Admin).await?;
    assert_eq!(check(tid, cora_id).await?, NotificationReadDecision::Denied);
    Ok(())
}

struct StepClock(AtomicI64);

impl Clock for StepClock {
    fn now(&self) -> SystemTime {
        let millis = self.0.load(Ordering::Relaxed);
        UNIX_EPOCH + Duration::from_millis(u64::try_from(millis).unwrap_or(0))
    }
}

#[tokio::test]
async fn first_connect_tool_named_at_keeps_first_time_and_isolates_tenant() {
    with_postgres(async |f| check_first_connect_tool_named_at(f).await.unwrap()).await;
    with_sqlite(async |f, _| check_first_connect_tool_named_at(f).await.unwrap()).await;
}

async fn check_first_connect_tool_named_at(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let t1 = DateTime::from_timestamp(1_700_000_000, 0).context("t1")?;
    let t2 = t1 + TimeDelta::seconds(60);
    let t3 = t2 + TimeDelta::seconds(60);
    let clock = Arc::new(StepClock(AtomicI64::new(t1.timestamp_millis())));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let owner = Caller {
        account_id: Some(Uuid::now_v7().to_string()),
        ..fixture.person.clone()
    };
    let name = |tool| {
        let state = &state;
        let owner = &owner;
        async move {
            get_space_join_prompt_for_tool(
                state,
                owner,
                SPACE,
                JoinPromptRequest::builder()
                    .tool(Some(tool))
                    .connect_step(ConnectStep::UnlessLive)
                    .naming(ToolNaming::Keep)
                    .build(),
                &[],
            )
            .await
        }
    };
    name("codex").await?;
    clock.0.store(t2.timestamp_millis(), Ordering::Relaxed);
    name("claude-app").await?;
    clock.0.store(t3.timestamp_millis(), Ordering::Relaxed);
    name("codex").await?;
    let tid = Uuid::parse_str(&owner.tenant_id)?;
    let pid = Uuid::parse_str(owner.person_id())?;
    let rows = first_connect_tool_named_at(&fixture.database, tid, pid).await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.get("codex"), Some(&t1));
    assert_eq!(rows.get("claude-app"), Some(&t2));
    assert!(
        first_connect_tool_named_at(&fixture.database, tid, Uuid::now_v7())
            .await?
            .is_empty()
    );
    assert!(
        first_connect_tool_named_at(&fixture.database, Uuid::parse_str(OTHER_TENANT_ID)?, pid)
            .await?
            .is_empty()
    );
    Ok(())
}
