use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_core::{
    Caller, CallerError, LibraryState, OrgRole, PersonAddOffer, PersonAddVia, PersonError,
    RecordRef, Refs, Tenant, TenantError, TenantKind, TenantSlug, Write, WriteAsk, WriteOperation,
    WriteSubject, fold_letters, person_by_id, resolve_tenant, same_person_name,
    tenant_slug_availability, tenants_by_slug,
};
use lorebay_database::begin_read;
use lorebay_http::{
    FreshRun, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, find_outcome, validation_failed,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{ErrorCode, InvalidField, Problem};
use lorebay_types::{Clock, Reference, Secret, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::access::{PersonCaller, PersonSignIn};
use super::account::{NewAccountRow, create_database_account};
use super::account_change::read_personal_slug;
use super::account_deletion::refuse_inactive_account;
use super::people_admin::{ClaimedWrite, PeopleError, begin_and_claim, rollback};
use super::primary_key;
use super::profile::{validate_name, validate_name_form};
use super::stored::{require_stored_id, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::entity::account;
use crate::hosted::{
    AuthorizedOrgAdd, OrgAddAuth, OrgAddAuthError, OrgTargetJoin, authorize_org_add,
    join_org_target, verify_org_admin_actor,
};
use crate::me::profile::username_input_problem;
use crate::problem::{
    ACCESS_ROLE_NOT_ALLOWED, AuthProblem, PERSON_USERNAME_REQUIRED, PERSON_USERS_FILE,
    TENANT_PERSONAL_NAMESPACE, TENANT_SLUG_TAKEN, ambiguous_name_message, field_problem,
    invalid_field, not_found_problem, person_name_message, person_problem,
    setup_links_only_message,
};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::account_person::{AccountPersonRepository, PersonLookupRow};
use crate::setup_links::{give_account_link, setup_link_address};
use crate::{
    AccountStore, AddOrgPersonError, AuthState, NewSetupLink, PeopleSource, SetupLinkJoined,
    VerifiedCaller, messages,
};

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
    #[builder(default = None)]
    pub setup_link: Option<PersonSetupLink>,
}

/// The setup link an add made for the person's account.
#[derive(Clone, Debug)]
pub(crate) enum PersonSetupLink {
    Given {
        id: Uuid,
        username: String,
        address: Secret<String>,
        expires_at: DateTime<Utc>,
    },
    /// A repeat of the add: the code was shown once and is not kept.
    GivenBefore { username: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AmbiguousPersonChoice {
    pub id: String,
    pub name: String,
    pub username: String,
}

#[derive(Debug, Error)]
pub(crate) enum PersonAddError {
    #[error("{}", self.message().english())]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error("{}", self.message().english())]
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
    #[error("{}", self.message().english())]
    PersonalNamespace { name: String },
    #[error("{}", self.message().english())]
    RoleNotAllowed { tenant_name: String },
    #[error("{}", self.message().english())]
    SetupLinksOnly,
    #[error("{}", self.message().english())]
    SlugTaken {
        username: String,
        suggestion: Option<String>,
    },
    #[error("{}", self.message().english())]
    UsernameRequired { name: String, org: String },
    #[error("{}", self.message().english())]
    UsersFile { org: String },
}

impl PersonAddError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => CallerError::AccountDeleted.message(),
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::AmbiguousName { name, .. } => ambiguous_name_message(name),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) | Self::NotFound => Message::default(),
            Self::Idempotency(error) => error.message(),
            Self::Person(error) => error.message(),
            Self::PersonalNamespace { name } => {
                TenantError::PersonalNamespace { name: name.clone() }.message()
            }
            Self::RoleNotAllowed { tenant_name } => message!(
                messages,
                "auth-access-role-not-allowed-server-add",
                tenant_name = MessageValue::Text(tenant_name.clone())
            ),
            Self::SetupLinksOnly => setup_links_only_message(),
            Self::SlugTaken { username, .. } => message!(
                messages,
                "auth-tenant-slug-taken-server",
                username = MessageValue::Text(username.clone())
            ),
            Self::UsernameRequired { name, org } => message!(
                messages,
                "person-username-required",
                name = MessageValue::Text(name.clone()),
                org = MessageValue::Text(org.clone())
            ),
            Self::UsersFile { org } => message!(
                messages,
                "person-users-file-add",
                org = MessageValue::Text(org.clone())
            ),
        }
    }

    /// A refusal the add words itself, as every channel answers it; any other error comes back.
    pub(crate) fn into_problem(self) -> Result<Problem, Self> {
        let detail = self.message();
        Ok(match self {
            Self::AmbiguousName { name, choices } => ambiguous_name_problem(&name, choices),
            Self::PersonalNamespace { .. } => code_problem(TENANT_PERSONAL_NAMESPACE, detail),
            Self::RoleNotAllowed { .. } => code_problem(ACCESS_ROLE_NOT_ALLOWED, detail),
            Self::SetupLinksOnly => field_problem("setup_link", "required", detail),
            Self::SlugTaken {
                suggestion: Some(suggestion),
                ..
            } => AuthProblem::slug_taken(detail, suggestion).into_problem(),
            Self::SlugTaken { .. } => code_problem(TENANT_SLUG_TAKEN, detail),
            Self::UsernameRequired { .. } => code_problem(PERSON_USERNAME_REQUIRED, detail),
            Self::UsersFile { .. } => code_problem(PERSON_USERS_FILE, detail),
            Self::NotFound => not_found_problem(),
            Self::Person(error) => person_problem(error).into_problem(),
            other => return Err(other),
        })
    }
}

pub(crate) fn code_problem(code: ErrorCode, detail: Message) -> Problem {
    Problem::builder().code(code).detail(detail).build()
}

fn ambiguous_name_problem(name: &str, choices: Vec<AmbiguousPersonChoice>) -> Problem {
    let errors = choices
        .into_iter()
        .map(|choice| {
            #[expect(
                clippy::disallowed_methods,
                reason = "each choice is a name and identifier, not a sentence"
            )]
            let detail = Message::verbatim(format!(
                "{} · {} · @{}",
                choice.name, choice.id, choice.username
            ));
            invalid_field("id", "ambiguous", detail)
        })
        .collect();
    let mut problem = validation_failed(errors);
    problem.detail = ambiguous_name_message(name);
    problem
}

impl From<AccessError> for PersonAddError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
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
            AddOrgPersonError::AccountStopped => Self::AccountStopped,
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
    let resolved = match read_add_plan(state, &context, &input, keyed.as_ref()).await? {
        ReadOutcome::Replay(result) => return Ok(*result),
        ReadOutcome::Proceed(resolved) => resolved,
    };
    let step4 = match resolved {
        ResolvedTarget::New { username, name } => {
            validate_name(&name, state.library.settings().core.texts.name)?;
            create_unfinished_account(state, &context, username, name).await?
        }
        ResolvedTarget::Existing { account_id, .. } => Step4Target::Account(account_id),
        ResolvedTarget::UnfinishedUsername { username, .. } => Step4Target::Username(username),
    };
    run_org_add(state, &context, keyed.as_ref(), step4).await
}

struct AddContext {
    library_caller: Caller,
    actor_account_id: Uuid,
    tenant_uuid: Uuid,
    /// A setup link is answered only to a CLI sign-in.
    cli_sign_in: bool,
}

impl AddContext {
    fn new(caller: &PersonCaller) -> Result<Self, PersonAddError> {
        Ok(Self {
            library_caller: VerifiedCaller::Person(caller.clone()).library_caller(),
            actor_account_id: require_stored_id(&caller.account_id)?,
            tenant_uuid: require_stored_id(&caller.tenant_id)?,
            cli_sign_in: matches!(caller.sign_in, PersonSignIn::Cli(_)),
        })
    }
}

enum ReadOutcome {
    Proceed(ResolvedTarget),
    Replay(Box<PersonAddResult>),
}

enum Step4Target {
    Account(Uuid),
    Username(TenantSlug),
}

pub(super) enum ResolvedTarget {
    Existing {
        account_id: Uuid,
        already_in: bool,
    },
    New {
        username: TenantSlug,
        name: String,
    },
    UnfinishedUsername {
        username: TenantSlug,
        account_id: Uuid,
    },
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
        return Ok(ReadOutcome::Replay(Box::new(replayed)));
    }
    let asked = (
        input.name.as_str(),
        input.id.as_deref(),
        input.username.as_ref(),
    );
    let resolved = resolve_target(
        (&tx, state.library.settings().core.new_name_tries),
        context.tenant_uuid,
        &tenant,
        asked,
    )
    .await?;
    if !resolved.already_in() {
        preview_add_entitlements(state, &tx, context, &resolved).await?;
    }
    tx.commit().await?;
    Ok(ReadOutcome::Proceed(resolved))
}

async fn check_actor_and_server(
    state: &AuthState,
    tx: &DatabaseTransaction,
    context: &AddContext,
    tenant: &Tenant,
) -> Result<(), PersonAddError> {
    refuse_inactive_account(tx, context.actor_account_id).await?;
    let actor_link = AccountPersonRepository { connection: tx }
        .by_account_and_tenant(context.actor_account_id, context.tenant_uuid)
        .await?;
    verify_org_admin_actor(
        tx,
        &context.library_caller,
        &tenant.id,
        &tenant.name,
        actor_link,
    )
    .await?;
    check_add_server(
        state.people_source,
        &state.identity.account_store,
        &tenant.name,
    )
}

/// Only a server that keeps its own people and accounts adds a person this way.
pub(super) fn check_add_server(
    people_source: PeopleSource,
    account_store: &Arc<dyn AccountStore>,
    org: &str,
) -> Result<(), PersonAddError> {
    if people_source == PeopleSource::UsersFile {
        return Err(PersonAddError::UsersFile {
            org: org.to_owned(),
        });
    }
    if account_store.clone().database_accounts().is_none() {
        return Err(PersonAddError::SetupLinksOnly);
    }
    Ok(())
}

/// The add's `name`, trimmed, and its new `username`, judged as every way of adding judges them.
pub(crate) fn check_add_fields(
    name: &str,
    id: Option<&str>,
    username: Option<String>,
) -> Result<(String, Option<TenantSlug>), Vec<InvalidField>> {
    let mut errors = Vec::new();
    let name = name.trim();
    if validate_name_form(name).is_err() {
        errors.push(invalid_field("name", "invalid", person_name_message()));
    }
    if id.is_some() && username.is_some() {
        errors.push(invalid_field(
            "id",
            "invalid",
            message!(messages, "auth-validation-failed-id-or-username"),
        ));
    }
    let username = username
        .map(|raw| {
            TenantSlug::try_from(raw)
                .map_err(|error| errors.extend(username_input_problem(error).into_problem().errors))
        })
        .transpose()
        .ok()
        .flatten();
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok((name.to_owned(), username))
}

async fn preview_add_entitlements(
    state: &AuthState,
    tx: &DatabaseTransaction,
    context: &AddContext,
    resolved: &ResolvedTarget,
) -> Result<(), PersonAddError> {
    let offer_account = match resolved {
        ResolvedTarget::New { .. } => primary_key(),
        ResolvedTarget::Existing { account_id, .. }
        | ResolvedTarget::UnfinishedUsername { account_id, .. } => *account_id,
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

pub(super) async fn resolve_target(
    (tx, batch): (&DatabaseTransaction, u64),
    org_uuid: Uuid,
    tenant: &Tenant,
    (name, id, username): (&str, Option<&str>, Option<&TenantSlug>),
) -> Result<ResolvedTarget, PersonAddError> {
    if let Some(username) = username {
        return resolve_by_username((tx, batch), org_uuid, username, name).await;
    }
    if let Some(id) = id {
        return resolve_by_id(tx, org_uuid, tenant, id, name).await;
    }
    resolve_by_name(tx, org_uuid, tenant, name).await
}

pub(super) async fn resolve_by_username(
    (tx, batch): (&DatabaseTransaction, u64),
    org_uuid: Uuid,
    username: &TenantSlug,
    name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    let availability = tenant_slug_availability(tx, username, TenantKind::Personal, batch).await?;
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
            account_id: account.id,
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
    match Reference::parse(raw_id) {
        Reference::Id(person_uuid) => {
            let link = AccountPersonRepository { connection: tx }
                .by_person(org_uuid, person_uuid)
                .await?
                .ok_or(PersonAddError::NotFound)?;
            if is_deleting(tx, link.account_id).await? {
                return Err(PersonAddError::NotFound);
            }
            let person = person_by_id(tx, &tenant.id, &person_uuid.to_string())
                .await?
                .ok_or(PersonAddError::NotFound)?;
            if !same_person_name(&person.name, name) {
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
            resolve_outside_account_by_id(tx, org_uuid, account, name).await
        }
    }
}

async fn resolve_outside_account_by_id(
    tx: &DatabaseTransaction,
    org_uuid: Uuid,
    account: account::Model,
    name: &str,
) -> Result<ResolvedTarget, PersonAddError> {
    if super::sign_up::unconfirmed(&account)
        || is_deleting(tx, account.id).await?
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
    if !same_person_name(&personal.name, name) {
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
    let mut matches = AccountPersonRepository { connection: tx }
        .lookup_by_folded_name(org_uuid, &fold_letters(name))
        .await?;
    matches.retain(|row| same_person_name(&row.name, name));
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

pub(super) async fn current_slug_account(
    tx: &DatabaseTransaction,
    username: &str,
) -> Result<Option<account::Model>, PersonAddError> {
    let mut tenants = tenants_by_slug(tx, &[username.to_owned()]).await?;
    let Some(personal) = tenants.remove(username).filter(|t| t.slug == username) else {
        return Ok(None);
    };
    let personal_uuid = require_stored_id(&personal.id)?;
    Ok(AccountRepository { connection: tx }
        .by_namespace(personal_uuid)
        .await?)
}

#[derive(Clone, Copy)]
pub(super) enum UnfinishedScope {
    AnyOrg,
    Org(Uuid),
}

pub(super) async fn is_deleting(tx: &DatabaseTransaction, account_id: Uuid) -> Result<bool, DbErr> {
    Ok(AccountChangeRepository { connection: tx }
        .deletion_by_account(account_id)
        .await?
        .is_some())
}

pub(super) async fn is_unfinished_account(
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
    if is_deleting(tx, account.id).await? || has_password_or_identity(tx, account.id).await? {
        return Ok(false);
    }
    let links = AccountPersonRepository { connection: tx }
        .by_account(account.id)
        .await?;
    Ok(links
        .into_iter()
        .all(|link| link.tenant_id == account.namespace_tenant_id))
}

async fn has_password_or_identity(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<bool, DbErr> {
    Ok((AccountPasswordRepository { connection: tx })
        .set_at(account_id)
        .await?
        .is_some()
        || !(AccountIdentityRepository { connection: tx })
            .by_account(account_id)
            .await?
            .is_empty())
}

async fn create_unfinished_account(
    state: &AuthState,
    context: &AddContext,
    username: TenantSlug,
    name: String,
) -> Result<Step4Target, PersonAddError> {
    let tx = state.database.begin_write().await?;
    commit_unfinished_account(
        (&state.library, state.clock.as_ref()),
        tx,
        (context.tenant_uuid, &username, name),
    )
    .await?;
    Ok(Step4Target::Username(username))
}

/// Commits the account a new person's add makes first, noting the org that is adding them.
/// A username taken meanwhile passes: the add's own write judges its holder.
pub(super) async fn commit_unfinished_account(
    (library, clock): (&LibraryState, &dyn Clock),
    tx: DatabaseTransaction,
    (tenant_id, username, name): (Uuid, &TenantSlug, String),
) -> anyhow::Result<()> {
    let row = NewAccountRow::builder()
        .name(name)
        .time_zone("UTC")
        .username_confirmed(true)
        .adding_tenant_id(Some(tenant_id))
        .created_at(stored_time(unix_millis(clock.now())?)?)
        .build();
    let result = create_database_account(library, &tx, username, row, None).await;
    match finish_write(library, tx, result, "person add account").await {
        Err(error)
            if !matches!(
                error.downcast_ref::<TenantError>(),
                Some(TenantError::SlugTaken { .. })
            ) =>
        {
            Err(error)
        }
        _ => Ok(()),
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
            .run_write_in_transaction(&tx, async |write| {
                add_in_org(write, state, context, &target).await
            })
            .await?;
        let prepared = PreparedWrite::from(outcome);
        if let Some(run) = fresh {
            let joined = &prepared.value.joined;
            let person_id = match joined {
                SetupLinkJoined::Added(person) | SetupLinkJoined::AlreadyIn(person) => &person.id,
            };
            let mut result_ids = vec![require_stored_id(person_id)?];
            if let Some(PersonSetupLink::Given { id, .. }) = &prepared.value.setup_link {
                result_ids.push(*id);
            }
            let recorded = RecordedOutcome::builder()
                .status(joined.status().as_u16())
                .result_ids(result_ids)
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
    state: &AuthState,
    context: &AddContext,
    target: &Step4Target,
) -> Result<PersonAddResult, PersonAddError> {
    write
        .ask_caller_policy(&context.library_caller, WriteOperation::AddPerson)
        .await??;
    let batch = state.library.settings().core.new_name_tries;
    let (target_account_id, username_slug) =
        resolve_step4_target((write.transaction(), batch), target).await?;
    let auth = OrgAddAuth::builder()
        .tenant_id(context.tenant_uuid)
        .actor_account_id(context.actor_account_id)
        .target_account_id(Some(target_account_id))
        .caller(&context.library_caller)
        .build();
    let authorized =
        authorize_step4_target((write.transaction(), batch), &auth, username_slug).await?;
    let target_account = authorized.target_account.ok_or(PersonAddError::NotFound)?;
    let current_username =
        read_personal_slug(write.transaction(), target_account.namespace_tenant_id).await?;
    if let Some(slug) = username_slug {
        ensure_unfinished_username(
            (write.transaction(), batch),
            context.tenant_uuid,
            &target_account,
            slug,
            &current_username,
        )
        .await?;
    }
    let link_due = context.cli_sign_in
        && (username_slug.is_some()
            || is_former_member_due_link(write.transaction(), context, &target_account).await?);
    let join = OrgTargetJoin::builder()
        .tenant_id(context.tenant_uuid)
        .actor_account_id(context.actor_account_id)
        .target_account_id(target_account.id)
        .username(current_username.clone())
        .name(target_account.name)
        .role(OrgRole::Member)
        .caller(&context.library_caller)
        .build();
    let (joined, role) = join_org_target(write, &join).await?;
    let setup_link = if link_due && matches!(joined, SetupLinkJoined::Added(_)) {
        let account = (target_account.id, current_username);
        Some(give_person_link(write, state, context, account).await?)
    } else {
        None
    };
    Ok(PersonAddResult::builder()
        .joined(joined)
        .org(authorized.tenant.name)
        .role(role)
        .setup_link(setup_link)
        .build())
}

/// A link sets the password: an account with one, a linked sign-in or a past sign-in gets none.
/// `stopped_at` clears as this write commits, and a Host may set it on an account never in the org.
async fn is_former_member_due_link(
    tx: &DatabaseTransaction,
    context: &AddContext,
    account: &account::Model,
) -> Result<bool, DbErr> {
    if account.stopped_at.is_none()
        || account.signed_in_before
        || has_password_or_identity(tx, account.id).await?
    {
        return Ok(false);
    }
    Ok(AccountPersonRepository { connection: tx }
        .by_account_and_tenant(account.id, context.tenant_uuid)
        .await?
        .is_some())
}

/// Gives a link that sets the account's password, in the write that adds its person.
async fn give_person_link(
    write: &mut Write<'_>,
    state: &AuthState,
    context: &AddContext,
    (account_id, username): (Uuid, String),
) -> Result<PersonSetupLink, PersonAddError> {
    let link = NewSetupLink::builder()
        .tenant_id(context.tenant_uuid)
        .role(OrgRole::Member)
        .issued_by(Some(require_stored_id(context.library_caller.person_id())?))
        .build();
    let given = give_account_link(state, write.transaction(), link, account_id)
        .await
        .map_err(anyhow::Error::from)?;
    let record = RecordRef::builder().kind("setup_link").id(given.id).build();
    write.record(
        WriteOperation::CreateSetupLink,
        &context.library_caller.tenant_id,
        vec![Refs::builder().record(Some(record)).build()],
    );
    Ok(PersonSetupLink::Given {
        id: given.id,
        username,
        address: setup_link_address(&state.bases, &given.code).into(),
        expires_at: given.expires_at,
    })
}

async fn resolve_step4_target<'a>(
    (tx, batch): (&DatabaseTransaction, u64),
    target: &'a Step4Target,
) -> Result<(Uuid, Option<&'a TenantSlug>), PersonAddError> {
    match target {
        Step4Target::Account(account_id) => Ok((*account_id, None)),
        Step4Target::Username(slug) => {
            let Some(account) = current_slug_account(tx, slug.as_str()).await? else {
                return Err(slug_taken_error((tx, batch), slug).await?);
            };
            Ok((account.id, Some(slug)))
        }
    }
}

async fn authorize_step4_target(
    (tx, batch): (&DatabaseTransaction, u64),
    auth: &OrgAddAuth<'_>,
    username_slug: Option<&TenantSlug>,
) -> Result<AuthorizedOrgAdd, PersonAddError> {
    match authorize_org_add(tx, auth).await {
        Ok(authorized) => Ok(authorized),
        Err(OrgAddAuthError::TargetDeleted | OrgAddAuthError::TargetMissing) => {
            Err(match username_slug {
                Some(slug) => slug_taken_error((tx, batch), slug).await?,
                None => PersonAddError::NotFound,
            })
        }
        Err(OrgAddAuthError::Add(error)) => Err(error.into()),
    }
}

pub(super) async fn ensure_unfinished_username(
    (tx, batch): (&DatabaseTransaction, u64),
    org_uuid: Uuid,
    account: &account::Model,
    slug: &TenantSlug,
    current_username: &str,
) -> Result<(), PersonAddError> {
    if !is_unfinished_account(tx, account, UnfinishedScope::Org(org_uuid)).await?
        || current_username != slug.as_str()
    {
        return Err(slug_taken_error((tx, batch), slug).await?);
    }
    Ok(())
}

pub(super) async fn slug_taken_error(
    (tx, batch): (&DatabaseTransaction, u64),
    slug: &TenantSlug,
) -> Result<PersonAddError, PersonAddError> {
    let availability = tenant_slug_availability(tx, slug, TenantKind::Personal, batch).await?;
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
    // A second ID is the setup link the first answer gave.
    let (person_id, gave_link) = match outcome.result_ids.as_slice() {
        [person_id] => (person_id, false),
        [person_id, _] => (person_id, true),
        _ => {
            return Err(PersonAddError::Internal(anyhow::anyhow!(
                "invalid direct person add replay result IDs"
            )));
        }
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
    let setup_link = gave_link.then(|| PersonSetupLink::GivenBefore {
        username: person.username.clone(),
    });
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
        .setup_link(setup_link)
        .build())
}
