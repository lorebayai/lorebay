use axum::http::{Method, StatusCode};
use lorebay_core::{
    Caller, CallerError, OrgRole, PersonAddOffer, PersonAddVia, PersonError, Tenant, TenantError,
    TenantKind, TenantSlug, Write, WriteAsk, WriteOperation, WriteSubject, person_by_id,
    person_name_search_key, resolve_tenant, tenant_slug_availability, tenants_by_slug,
};
use lorebay_database::begin_read;
use lorebay_http::{
    FreshRun, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, find_outcome,
};
use lorebay_types::{Reference, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, PersonCaller, active_linked_person, tenant_kind};
use super::account::{NewAccountRow, create_database_account};
use super::account_change::read_personal_slug;
use super::account_deletion::refuse_deleted_account;
use super::people_admin::{ClaimedWrite, PeopleError, begin_and_claim, rollback};
use super::primary_key;
use super::stored::{require_stored_id, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::entity::account;
use crate::hosted::{
    AuthorizedOrgAdd, OrgAddAuth, OrgAddAuthError, OrgTargetJoin, authorize_org_add,
    join_org_target,
};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::account_person::{AccountPersonRepository, PersonLookupRow};
use crate::{AddOrgPersonError, AuthState, PeopleSource, SetupLinkJoined, VerifiedCaller};

const PEOPLE_ROUTE: &str = "/v1/namespaces/{namespace}/people";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonAddInput {
    pub namespace: String,
    pub name: String,
    #[builder(default = None)]
    pub id: Option<String>,
    #[builder(default = None)]
    pub username: Option<TenantSlug>,
    #[builder(default = None)]
    pub key: Option<IdempotencyKey>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonAddResult {
    pub joined: SetupLinkJoined,
    pub org: String,
    pub role: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AmbiguousPersonChoice {
    pub id: String,
    pub name: String,
    pub username: String,
}

#[derive(Debug, Error)]
pub(crate) enum PersonAddError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("Several people are named {name}, so add one with --id.")]
    AmbiguousName {
        name: String,
        choices: Vec<AmbiguousPersonChoice>,
    },
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{name}'s org is only for {name}, so no one else can join it.")]
    PersonalNamespace { name: String },
    #[error("Only a Server admin can add people to {tenant_name}.")]
    RoleNotAllowed { tenant_name: String },
    #[error("Only a setup link adds a person here.")]
    SetupLinksOnly,
    #[error("The username {username} is taken on this server.")]
    SlugTaken {
        username: String,
        suggestion: Option<String>,
    },
    #[error("{name} is new to {org}, so add them with --username.")]
    UsernameRequired { name: String, org: String },
    #[error("{org}'s people come from its Users file, so add them there.")]
    UsersFile { org: String },
}

impl From<AccessError> for PersonAddError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Tenant(error) => error.into(),
            AccessError::Unauthorized => Self::NotFound,
            AccessError::AgentEnded { .. }
            | AccessError::AgentSponsorDeparted(_)
            | AccessError::Internal(_) => Self::Internal(error.into()),
        }
    }
}

impl From<AddOrgPersonError> for PersonAddError {
    fn from(error: AddOrgPersonError) -> Self {
        match error {
            AddOrgPersonError::AccountDeleted => Self::AccountDeleted,
            AddOrgPersonError::AlreadyMember => {
                Self::Internal(anyhow::anyhow!("direct add must not reject active members"))
            }
            AddOrgPersonError::Caller(error) => Self::Caller(error),
            AddOrgPersonError::Internal(error) => Self::Internal(error),
            AddOrgPersonError::NotFound => Self::NotFound,
            AddOrgPersonError::Person(error) => Self::Person(error),
            AddOrgPersonError::PersonalNamespace { name } => Self::PersonalNamespace { name },
            AddOrgPersonError::RoleNotAllowed { tenant_name } => {
                Self::RoleNotAllowed { tenant_name }
            }
            AddOrgPersonError::Tenant(error) => error.into(),
        }
    }
}

impl From<TenantError> for PersonAddError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => Self::Caller(error),
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::NotFound,
            other => Self::Internal(other.into()),
        }
    }
}

pub(crate) async fn add_person_direct(
    state: &AuthState,
    caller: &PersonCaller,
    input: PersonAddInput,
) -> Result<PersonAddResult, PersonAddError> {
    let context = AddContext::new(caller)?;
    let keyed = input
        .key
        .map(|key| build_keyed_add(state, &context, &input, key))
        .transpose()?;
    let plan = match read_add_plan(state, &context, &input, keyed.as_ref()).await? {
        ReadOutcome::Replay(result) => return Ok(result),
        ReadOutcome::Proceed(plan) => plan,
    };
    let step4 = match plan {
        AddPlan::New { username, name } => {
            create_unfinished_account(state, &context, username, name).await?
        }
        AddPlan::Existing(account_id) => Step4Target::Account(account_id),
        AddPlan::UnfinishedUsername(username) => Step4Target::Username(username),
    };
    run_org_add(state, &context, keyed.as_ref(), step4).await
}

struct AddContext {
    library_caller: Caller,
    actor_account_id: Uuid,
    tenant_uuid: Uuid,
}

impl AddContext {
    fn new(caller: &PersonCaller) -> Result<Self, PersonAddError> {
        Ok(Self {
            library_caller: VerifiedCaller::Person(caller.clone()).library_caller(),
            actor_account_id: require_stored_id(&caller.account_id)?,
            tenant_uuid: require_stored_id(&caller.tenant_id)?,
        })
    }
}

enum ReadOutcome {
    Proceed(AddPlan),
    Replay(PersonAddResult),
}

enum AddPlan {
    Existing(Uuid),
    New { username: TenantSlug, name: String },
    UnfinishedUsername(TenantSlug),
}

enum Step4Target {
    Account(Uuid),
    Username(TenantSlug),
}

enum ResolvedTarget {
    Existing { account_id: Uuid, already_in: bool },
    New { username: TenantSlug, name: String },
    UnfinishedUsername { username: TenantSlug },
}

impl ResolvedTarget {
    const fn already_in(&self) -> bool {
        matches!(
            self,
            Self::Existing {
                already_in: true,
                ..
            }
        )
    }
}

#[derive(Serialize)]
struct PersonAddDigest<'a> {
    name: &'a str,
    id: Option<&'a str>,
    username: Option<&'a str>,
}

fn build_keyed_add(
    state: &AuthState,
    context: &AddContext,
    input: &PersonAddInput,
    key: IdempotencyKey,
) -> Result<KeyedWrite, PersonAddError> {
    let call = RouteCall::builder()
        .method(Method::POST.as_str())
        .route(PEOPLE_ROUTE)
        .tenant_id(Some(context.tenant_uuid))
        .object_ids(vec![context.tenant_uuid])
        .build();
    let payload = PersonAddDigest {
        name: &input.name,
        id: input.id.as_deref(),
        username: input.username.as_ref().map(TenantSlug::as_str),
    };
    let digest = RequestDigest::of(&call, &payload).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(context.actor_account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

async fn read_add_plan(
    state: &AuthState,
    context: &AddContext,
    input: &PersonAddInput,
    keyed: Option<&KeyedWrite>,
) -> Result<ReadOutcome, PersonAddError> {
    let tx = begin_read(state.database.connection()).await?;
    let tenant = resolve_tenant(&tx, &input.namespace).await?;
    if tenant.id != context.library_caller.tenant_id {
        return Err(PersonAddError::NotFound);
    }
    state
        .library
        .check_person_add_policy(&tx, &context.library_caller, PersonAddVia::Caller)
        .await??;
    check_actor_and_server(state, &tx, context, &tenant).await?;
    if let Some(keyed) = keyed
        && let Some(outcome) = find_outcome(&tx, keyed).await?
    {
        let replayed = rebuild_replay(&tx, &tenant.id, tenant.name, outcome).await?;
        tx.commit().await?;
        return Ok(ReadOutcome::Replay(replayed));
    }
    let resolved = resolve_target(&tx, context.tenant_uuid, &tenant, input).await?;
    if !resolved.already_in() {
        preview_add_entitlements(state, &tx, context, &resolved).await?;
    }
    tx.commit().await?;
    let plan = match resolved {
        ResolvedTarget::New { username, name } => AddPlan::New { username, name },
        ResolvedTarget::Existing { account_id, .. } => AddPlan::Existing(account_id),
        ResolvedTarget::UnfinishedUsername { username } => AddPlan::UnfinishedUsername(username),
    };
    Ok(ReadOutcome::Proceed(plan))
}

async fn check_actor_and_server(
    state: &AuthState,
    tx: &DatabaseTransaction,
    context: &AddContext,
    tenant: &Tenant,
) -> Result<(), PersonAddError> {
    refuse_deleted_account(tx, context.actor_account_id).await?;
    let actor_link = AccountPersonRepository { connection: tx }
        .by_account_and_tenant(context.actor_account_id, context.tenant_uuid)
        .await?;
    let actor = active_linked_person(tx, &tenant.id, actor_link.clone())
        .await?
        .filter(|person| person.id == context.library_caller.person_id);
    if actor.is_none() {
        return Err(PersonAddError::NotFound);
    }
    if tenant_kind(tx, &tenant.id).await? == TenantKind::Personal {
        return Err(PersonAddError::PersonalNamespace {
            name: tenant.name.clone(),
        });
    }
    if context.library_caller.tenant_kind != TenantKind::Org {
        return Err(PersonAddError::NotFound);
    }
    if actor_link.and_then(|link| link.role).as_deref() != Some(OrgRole::Admin.as_str()) {
        return Err(PersonAddError::RoleNotAllowed {
            tenant_name: tenant.name.clone(),
        });
    }
    if state.people_source == PeopleSource::UsersFile {
        return Err(PersonAddError::UsersFile {
            org: tenant.name.clone(),
        });
    }
    if state
        .identity
        .account_store
        .clone()
        .database_accounts()
        .is_none()
    {
        return Err(PersonAddError::SetupLinksOnly);
    }
    Ok(())
}

async fn preview_add_entitlements(
    state: &AuthState,
    tx: &DatabaseTransaction,
    context: &AddContext,
    resolved: &ResolvedTarget,
) -> Result<(), PersonAddError> {
    let offer_account = match resolved {
        ResolvedTarget::New { .. } | ResolvedTarget::UnfinishedUsername { .. } => primary_key(),
        ResolvedTarget::Existing { account_id, .. } => *account_id,
    };
    let offer = PersonAddOffer::builder()
        .account(offer_account)
        .role(OrgRole::Member)
        .via(PersonAddVia::Caller)
        .build();
    let ask = WriteAsk {
        operation: WriteOperation::AddPerson,
        caller: Some(&context.library_caller),
        space_id: None,
        subject: Some(WriteSubject::AddPerson(offer)),
    };
    if let Some(refusal) = state.library.preview_entitlements(tx, &ask).await?.refusal {
        return Err(CallerError::Refused(refusal).into());
    }
    Ok(())
}

async fn resolve_target(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    tenant: &Tenant,
    input: &PersonAddInput,
) -> Result<ResolvedTarget, PersonAddError> {
    if let Some(username) = &input.username {
        return resolve_by_username(tx, org_uuid, username, &input.name).await;
    }
    if let Some(id) = &input.id {
        return resolve_by_id(tx, org_uuid, tenant, id, &input.name).await;
    }
    resolve_by_name(tx, org_uuid, tenant, &input.name).await
}

async fn resolve_by_username(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    username: &TenantSlug,
    name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    let availability = tenant_slug_availability(tx, username, TenantKind::Personal).await?;
    if availability.available {
        return Ok(ResolvedTarget::New {
            username: username.clone(),
            name: name.to_owned(),
        });
    }
    if let Some(account) = current_slug_account(tx, username.as_str()).await?
        && is_unfinished_account(tx, &account, UnfinishedScope::Org(org_uuid)).await?
    {
        return Ok(ResolvedTarget::UnfinishedUsername {
            username: username.clone(),
        });
    }
    Err(PersonAddError::SlugTaken {
        username: username.as_str().to_owned(),
        suggestion: availability.suggestion,
    })
}

async fn resolve_by_id(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    tenant: &Tenant,
    raw_id: &str,
    name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    if raw_id.contains('\0') {
        return Err(PersonAddError::NotFound);
    }
    let folded_name = person_name_search_key(name);
    match Reference::parse(raw_id) {
        Reference::Id(person_uuid) => {
            let link = AccountPersonRepository { connection: tx }
                .by_person(org_uuid, person_uuid)
                .await?
                .ok_or(PersonAddError::NotFound)?;
            if AccountChangeRepository::builder()
                .connection(tx)
                .build()
                .deletion_by_account(link.account_id)
                .await?
                .is_some()
            {
                return Err(PersonAddError::NotFound);
            }
            let person = person_by_id(tx, &tenant.id, &person_uuid.to_string())
                .await?
                .ok_or(PersonAddError::NotFound)?;
            if person_name_search_key(&person.name) != folded_name {
                return Err(PersonAddError::NotFound);
            }
            Ok(ResolvedTarget::Existing {
                account_id: link.account_id,
                already_in: person.removed_at.is_none(),
            })
        }
        Reference::Name(username) => {
            let account = current_slug_account(tx, username)
                .await?
                .ok_or(PersonAddError::NotFound)?;
            resolve_outside_account_by_id(tx, org_uuid, account, &folded_name).await
        }
    }
}

async fn resolve_outside_account_by_id(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    account: account::Model,
    folded_name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    if AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .deletion_by_account(account.id)
        .await?
        .is_some()
        || is_unfinished_account(tx, &account, UnfinishedScope::AnyOrg).await?
    {
        return Err(PersonAddError::NotFound);
    }
    let links = AccountPersonRepository { connection: tx };
    if links
        .by_account_and_tenant(account.id, org_uuid)
        .await?
        .is_some()
    {
        return Err(PersonAddError::NotFound);
    }
    let personal_link = links
        .by_account_and_tenant(account.id, account.namespace_tenant_id)
        .await?
        .ok_or(PersonAddError::NotFound)?;
    let personal = person_by_id(
        tx,
        &account.namespace_tenant_id.to_string(),
        &personal_link.person_id.to_string(),
    )
    .await?
    .ok_or(PersonAddError::NotFound)?;
    if person_name_search_key(&personal.name) != folded_name {
        return Err(PersonAddError::NotFound);
    }
    Ok(ResolvedTarget::Existing {
        account_id: account.id,
        already_in: false,
    })
}

async fn resolve_by_name(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    tenant: &Tenant,
    name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    let folded_name = person_name_search_key(name);
    let rows = AccountPersonRepository { connection: tx }
        .lookup_by_folded_name(org_uuid, &folded_name)
        .await?;
    let mut matches = Vec::new();
    for row in rows {
        if row.adding_tenant_id.is_some()
            && let Some(account) = AccountRepository::builder()
                .connection(tx)
                .build()
                .by_id(row.account_id)
                .await?
            && is_unfinished_account(tx, &account, UnfinishedScope::AnyOrg).await?
        {
            continue;
        }
        matches.push(row);
    }
    match matches.as_slice() {
        [] => Err(PersonAddError::UsernameRequired {
            name: name.to_owned(),
            org: tenant.name.clone(),
        }),
        [only] => resolve_single_name_match(tx, &tenant.id, only).await,
        several => Err(ambiguous_name_error(name, several)),
    }
}

async fn resolve_single_name_match(
    tx: &DatabaseTransaction,
    org_id: &str,
    row: &PersonLookupRow,
) -> Result<ResolvedTarget, PersonAddError> {
    let already_in = if let Some(person_id) = row.org_person_id {
        person_by_id(tx, org_id, &person_id.to_string())
            .await?
            .is_some_and(|person| person.removed_at.is_none())
    } else {
        false
    };
    Ok(ResolvedTarget::Existing {
        account_id: row.account_id,
        already_in,
    })
}

fn ambiguous_name_error(name: &str, rows: &[PersonLookupRow]) -> PersonAddError {
    let mut choices: Vec<_> = rows
        .iter()
        .map(|row| AmbiguousPersonChoice {
            id: row
                .org_person_id
                .map_or_else(|| row.username.clone(), |id| id.to_string()),
            name: row.name.clone(),
            username: row.username.clone(),
        })
        .collect();
    choices.sort_by(|left, right| (&left.id, &left.username).cmp(&(&right.id, &right.username)));
    PersonAddError::AmbiguousName {
        name: name.to_owned(),
        choices,
    }
}

async fn current_slug_account(
    tx: &DatabaseTransaction,
    username: &str,
) -> Result<Option<account::Model>, PersonAddError> {
    let mut tenants = tenants_by_slug(tx, &[username.to_owned()]).await?;
    let Some(personal) = tenants.remove(username).filter(|t| t.slug == username) else {
        return Ok(None);
    };
    let personal_uuid = require_stored_id(&personal.id)?;
    Ok(AccountRepository::builder()
        .connection(tx)
        .build()
        .by_namespace(personal_uuid)
        .await?)
}

#[derive(Clone, Copy)]
enum UnfinishedScope {
    AnyOrg,
    Org(Uuid),
}

async fn is_unfinished_account(
    tx: &DatabaseTransaction,
    account: &account::Model,
    scope: UnfinishedScope,
) -> Result<bool, DbErr> {
    let org_matches = match scope {
        UnfinishedScope::AnyOrg => account.adding_tenant_id.is_some(),
        UnfinishedScope::Org(org_id) => account.adding_tenant_id == Some(org_id),
    };
    if !org_matches || account.signed_in_before {
        return Ok(false);
    }
    if AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .deletion_by_account(account.id)
        .await?
        .is_some()
        || AccountPasswordRepository::builder()
            .connection(tx)
            .build()
            .set_at(account.id)
            .await?
            .is_some()
        || !AccountIdentityRepository::builder()
            .connection(tx)
            .build()
            .by_account(account.id)
            .await?
            .is_empty()
    {
        return Ok(false);
    }
    let links = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .by_account(account.id)
        .await?;
    Ok(links
        .into_iter()
        .all(|link| link.tenant_id == account.namespace_tenant_id))
}

async fn create_unfinished_account(
    state: &AuthState,
    context: &AddContext,
    username: TenantSlug,
    name: String,
) -> Result<Step4Target, PersonAddError> {
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    let row = NewAccountRow::builder()
        .name(name)
        .time_zone("UTC")
        .username_confirmed(true)
        .adding_tenant_id(Some(context.tenant_uuid))
        .created_at(now)
        .build();
    let tx = state.database.begin_write().await?;
    let result = create_database_account(&state.library, &tx, &username, row, None).await;
    match finish_write(&state.library, tx, result, "direct person add account").await {
        Ok(_) => Ok(Step4Target::Username(username)),
        Err(error)
            if matches!(
                error.downcast_ref::<TenantError>(),
                Some(TenantError::SlugTaken { .. })
            ) =>
        {
            Ok(Step4Target::Username(username))
        }
        Err(error) => Err(PersonAddError::Internal(error)),
    }
}

async fn run_org_add(
    state: &AuthState,
    context: &AddContext,
    keyed: Option<&KeyedWrite>,
    target: Step4Target,
) -> Result<PersonAddResult, PersonAddError> {
    let (tx, claimed) = begin_and_claim(state, keyed)
        .await
        .map_err(|error| match error {
            PeopleError::Database(error) => PersonAddError::Database(error),
            PeopleError::Idempotency(error) => PersonAddError::Idempotency(error),
            other => PersonAddError::Internal(other.into()),
        })?;
    match claimed {
        ClaimedWrite::Recorded(outcome) => replay_direct_add(state, tx, context, outcome).await,
        ClaimedWrite::Fresh(run) => apply_org_add(state, tx, context, target, run).await,
    }
}

async fn apply_org_add(
    state: &AuthState,
    tx: DatabaseTransaction,
    context: &AddContext,
    target: Step4Target,
    fresh: Option<FreshRun>,
) -> Result<PersonAddResult, PersonAddError> {
    let result = async {
        let outcome = state
            .library
            .run_write_in_transaction(&tx, async |write| add_in_org(write, context, &target).await)
            .await?;
        let prepared = PreparedWrite::from(outcome);
        if let Some(run) = fresh {
            let joined = &prepared.value.joined;
            let person_id = match joined {
                SetupLinkJoined::Added(person) | SetupLinkJoined::AlreadyIn(person) => &person.id,
            };
            let recorded = RecordedOutcome::builder()
                .status(joined.status().as_u16())
                .result_ids(vec![require_stored_id(person_id)?])
                .build();
            run.record(&tx, &recorded).await?;
        }
        Ok::<_, PersonAddError>(prepared)
    }
    .await;
    finish_write(&state.library, tx, result, "direct person add").await
}

async fn add_in_org(
    write: &mut Write<'_>,
    context: &AddContext,
    target: &Step4Target,
) -> Result<PersonAddResult, PersonAddError> {
    write
        .ask_caller_policy(&context.library_caller, WriteOperation::AddPerson)
        .await??;
    let (target_account_id, username_slug) =
        resolve_step4_target(write.transaction(), target).await?;
    let auth = OrgAddAuth::builder()
        .tenant_id(context.tenant_uuid)
        .actor_account_id(context.actor_account_id)
        .target_account_id(Some(target_account_id))
        .caller(&context.library_caller)
        .build();
    let authorized = authorize_step4_target(write.transaction(), &auth, username_slug).await?;
    let target_account = authorized.target_account.ok_or(PersonAddError::NotFound)?;
    let current_username =
        read_personal_slug(write.transaction(), target_account.namespace_tenant_id).await?;
    if let Some(slug) = username_slug {
        ensure_unfinished_username(
            write.transaction(),
            context.tenant_uuid,
            &target_account,
            slug,
            &current_username,
        )
        .await?;
    }
    let join = OrgTargetJoin::builder()
        .tenant_id(context.tenant_uuid)
        .actor_account_id(context.actor_account_id)
        .target_account_id(target_account.id)
        .username(current_username)
        .name(target_account.name)
        .role(OrgRole::Member)
        .caller(&context.library_caller)
        .build();
    let (joined, role) = join_org_target(write, &join).await?;
    Ok(PersonAddResult::builder()
        .joined(joined)
        .org(authorized.tenant.name)
        .role(role)
        .build())
}

async fn resolve_step4_target<'a>(
    tx: &DatabaseTransaction,
    target: &'a Step4Target,
) -> Result<(Uuid, Option<&'a TenantSlug>), PersonAddError> {
    match target {
        Step4Target::Account(account_id) => Ok((*account_id, None)),
        Step4Target::Username(slug) => {
            let Some(account) = current_slug_account(tx, slug.as_str()).await? else {
                return Err(slug_taken_error(tx, slug).await?);
            };
            Ok((account.id, Some(slug)))
        }
    }
}

async fn authorize_step4_target(
    tx: &DatabaseTransaction,
    auth: &OrgAddAuth<'_>,
    username_slug: Option<&TenantSlug>,
) -> Result<AuthorizedOrgAdd, PersonAddError> {
    match authorize_org_add(tx, auth).await {
        Ok(authorized) => Ok(authorized),
        Err(OrgAddAuthError::TargetDeleted | OrgAddAuthError::TargetMissing) => {
            Err(match username_slug {
                Some(slug) => slug_taken_error(tx, slug).await?,
                None => PersonAddError::NotFound,
            })
        }
        Err(OrgAddAuthError::Add(error)) => Err(error.into()),
    }
}

async fn ensure_unfinished_username(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    account: &account::Model,
    slug: &TenantSlug,
    current_username: &str,
) -> Result<(), PersonAddError> {
    if !is_unfinished_account(tx, account, UnfinishedScope::Org(org_uuid)).await?
        || current_username != slug.as_str()
    {
        return Err(slug_taken_error(tx, slug).await?);
    }
    Ok(())
}

async fn slug_taken_error(
    tx: &DatabaseTransaction,
    slug: &TenantSlug,
) -> Result<PersonAddError, PersonAddError> {
    let availability = tenant_slug_availability(tx, slug, TenantKind::Personal).await?;
    Ok(PersonAddError::SlugTaken {
        username: slug.as_str().to_owned(),
        suggestion: availability.suggestion,
    })
}

enum ReplayExit {
    Done(Box<PersonAddResult>),
    Error(PersonAddError),
}

impl From<anyhow::Error> for ReplayExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Error(PersonAddError::Internal(error))
    }
}

async fn replay_direct_add(
    state: &AuthState,
    tx: DatabaseTransaction,
    context: &AddContext,
    outcome: RecordedOutcome,
) -> Result<PersonAddResult, PersonAddError> {
    let result = state
        .library
        .run_write_in_transaction(&tx, async |write| {
            let replayed = authorize_replay_add(write, context, outcome)
                .await
                .map_err(ReplayExit::Error)?;
            Err::<(), ReplayExit>(ReplayExit::Done(Box::new(replayed)))
        })
        .await;
    rollback(tx, "direct person add replay").await;
    match result {
        Err(ReplayExit::Done(result)) => Ok(*result),
        Err(ReplayExit::Error(error)) => Err(error),
        Ok(_) => Err(PersonAddError::Internal(anyhow::anyhow!(
            "replay must exit without committing"
        ))),
    }
}

async fn authorize_replay_add(
    write: &mut Write<'_>,
    context: &AddContext,
    outcome: RecordedOutcome,
) -> Result<PersonAddResult, PersonAddError> {
    write
        .ask_caller_policy(&context.library_caller, WriteOperation::AddPerson)
        .await??;
    let auth = OrgAddAuth::builder()
        .tenant_id(context.tenant_uuid)
        .actor_account_id(context.actor_account_id)
        .caller(&context.library_caller)
        .build();
    let authorized = match authorize_org_add(write.transaction(), &auth).await {
        Ok(authorized) => authorized,
        Err(OrgAddAuthError::Add(error)) => return Err(error.into()),
        Err(OrgAddAuthError::TargetDeleted | OrgAddAuthError::TargetMissing) => {
            return Err(PersonAddError::NotFound);
        }
    };
    rebuild_replay(
        write.transaction(),
        &context.library_caller.tenant_id,
        authorized.tenant.name,
        outcome,
    )
    .await
}

async fn rebuild_replay(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    tenant_name: String,
    outcome: RecordedOutcome,
) -> Result<PersonAddResult, PersonAddError> {
    let [person_id] = outcome.result_ids.as_slice() else {
        return Err(PersonAddError::Internal(anyhow::anyhow!(
            "invalid direct person add replay result IDs"
        )));
    };
    let tenant_uuid = require_stored_id(tenant_id)?;
    let link = AccountPersonRepository { connection: tx }
        .by_person(tenant_uuid, *person_id)
        .await?
        .ok_or(PersonAddError::NotFound)?;
    let person = person_by_id(tx, tenant_id, &person_id.to_string())
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(PersonAddError::NotFound)?;
    let joined = match StatusCode::from_u16(outcome.status) {
        Ok(StatusCode::CREATED) => SetupLinkJoined::Added(person),
        Ok(StatusCode::OK) => SetupLinkJoined::AlreadyIn(person),
        _ => {
            return Err(PersonAddError::Internal(anyhow::anyhow!(
                "invalid direct person add replay status"
            )));
        }
    };
    Ok(PersonAddResult::builder()
        .joined(joined)
        .org(tenant_name)
        .role(link.role)
        .build())
}
