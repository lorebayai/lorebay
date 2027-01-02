use std::collections::BTreeMap;
use std::slice::from_ref;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_core::{
    AgentDepartureKey, AgentRemovalPreview, Caller, CallerError, CliSignInEndReason,
    DepartureRequestName, FreshAction, FreshAsk, FreshNeed, KnowledgeProposalVendor, LibraryState,
    Namespace, OrgRole, Person, PersonChange, PersonControlLock, PersonDeparturePreview,
    PersonDetails, PersonError, PersonRemovalConfirmation, Preview, RemovalConfirmation,
    RoleChange, Tenant, TenantError, TenantKind, Write, WriteAsk, WriteOperation, WriteSubject,
    change_person_approved, change_person_as, check_changed, lock_person_control_change,
    lock_tenant_for_person_change, lock_tenant_for_space_state, person_by_id,
    preview_person_departure, preview_person_departure_in, remove_person_approved,
    remove_person_as, resolve_tenant,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall, claim_write, find_outcome,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use serde_json::{Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{PersonCaller, active_linked_person, link_org_role, tenant_kind};
use super::account_deletion::refuse_inactive_account;
use super::agent_ending::AgentEnding;
use super::stored::require_stored_id;
use super::tenant_deletion::{
    AgentTenantEnding, CliTenantEnding, end_locked_tenant_credentials, end_tenant_credentials,
    lock_tenant_credentials,
};
use crate::caller_resolver::load_agent_vendor_marks;
use crate::entity::account_person;
use crate::problem::{confirm_removal_message, name_or_role_message, name_too_long_message};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::agent::AgentRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::{
    AuthState, ChangedOrgPerson, CheckedOrgPerson, HeldOrgPerson, OrgPersonCheck, OrgPersonError,
    OrgPersonTarget, PeopleSource, VerifiedCaller, messages,
};

pub(crate) fn named_agent_work(
    work: &[AgentDepartureKey],
    slugs: &BTreeMap<String, String>,
) -> Vec<Value> {
    work.iter()
        .map(|item| {
            json!({
                "id": item.id,
                "space_id": item.space_id,
                "space_slug": slugs.get(&item.space_id),
                "key": item.key,
                "title": item.title,
            })
        })
        .collect()
}

pub(crate) fn named_requests(
    requests: &[DepartureRequestName],
    slugs: &BTreeMap<String, String>,
) -> impl Iterator<Item = Value> {
    requests
        .iter()
        .filter(|item| !item.title.is_empty())
        .map(|item| {
            json!({
                "id": item.id,
                "space_id": item.space_id,
                "space_slug": item.space_id.as_ref().and_then(|id| slugs.get(id)),
                "key": item.key,
                "title": item.title,
            })
        })
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgPersonChange {
    pub name: Option<String>,
    pub role: Option<OrgRole>,
}

/// Changes a person in the host's write; errors require abandoning the transaction.
/// Call before later host locks, or take them in Entitlements after account/tenant/link locks.
/// Later work may write only held or new rows, or rows no Core writer locks; never acquire an earlier lock after Core's person lock.
pub async fn change_org_person_in(
    write: &mut Write<'_>,
    caller: &PersonCaller,
    namespace: &Namespace,
    person: Uuid,
    change: OrgPersonChange,
) -> Result<ChangedOrgPerson, OrgPersonError> {
    let target = OrgPersonTarget {
        namespace,
        person_id: person,
    };
    change_org_person_checked_in(write, caller, target, change, async |_, _| Ok(()))
        .await
        .map(|checked| checked.changed)
}

/// As `change_org_person_in`, and runs `check` once after this entry's own refusals, under its account, tenant and link locks, before Entitlements and any change.
/// Then write only held rows, or new rows that wait on no earlier lock, and this person's grants with `change_person_grants`; take no lock, a host's own included, that orders before Core's person lock.
pub async fn change_org_person_checked_in(
    write: &mut Write<'_>,
    caller: &PersonCaller,
    target: OrgPersonTarget<'_>,
    change: OrgPersonChange,
    check: impl AsyncFnOnce(&DatabaseTransaction, OrgPersonCheck<'_>) -> Result<(), OrgPersonError>,
) -> Result<CheckedOrgPerson, OrgPersonError> {
    let namespace = target.namespace;
    if namespace.id != caller.tenant_id || namespace.kind != caller.tenant_kind {
        return Err(OrgPersonError::NotFound);
    }
    if namespace.kind == TenantKind::Personal && change.role.is_some() {
        return Err(OrgPersonError::PersonalNamespaceRole);
    }
    if change.name.is_none() && change.role.is_none() {
        return Err(OrgPersonError::InvalidChange {
            field: "body",
            detail: name_or_role_message(),
        });
    }
    if let Some(name) = &change.name {
        validate_person_name(name)?;
    }
    let mut context = WriteContext::new(
        caller,
        PeopleTarget {
            namespace: namespace.clone(),
            person_id: target.person_id,
            key: None,
        },
    )?;
    context.requested_role = change.role;
    run_person_change(write, &context, change, check).await
}

pub(crate) fn validate_person_name(name: &str) -> Result<(), OrgPersonError> {
    if name.is_empty() || name.trim() != name || name.contains('\0') {
        return Err(OrgPersonError::InvalidChange {
            field: "name",
            detail: message!(messages, "auth-validation-failed-person-name"),
        });
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PeopleTarget {
    pub(crate) namespace: Namespace,
    pub(crate) person_id: Uuid,
    pub(crate) key: Option<IdempotencyKey>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangedPerson {
    pub(crate) status: StatusCode,
    pub(crate) person: Person,
    pub(crate) role: Option<String>,
}

#[derive(Debug, Error)]
pub(crate) enum PeopleError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Change(#[from] OrgPersonError),
    #[error("{}", self.message().english())]
    ConfirmPreview(Box<PersonRemovalPreview>),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    MembershipChanged,
    #[error("{}", self.message().english())]
    MissingKey,
    #[error("Person not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error("{}", self.message().english())]
    PersonalNamespace { name: String },
    #[error("{}", self.message().english())]
    PreviewChanged(Box<PersonRemovalPreview>),
    #[error("{}", self.message().english())]
    UsersFile { name: String },
}

impl PeopleError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::Caller(error) => error.message(),
            Self::Change(error) => error.message(),
            Self::ConfirmPreview(_) => confirm_removal_message(),
            Self::Database(_) | Self::Internal(_) | Self::NotFound => Message::default(),
            Self::Idempotency(error) => error.message(),
            Self::MembershipChanged => message!(messages, "person-membership-changed"),
            Self::MissingKey => message!(messages, "auth-validation-failed-idempotency-key"),
            Self::Person(error) => error.message(),
            Self::PersonalNamespace { name } => message!(
                messages,
                "auth-tenant-personal-namespace-remove",
                name = MessageValue::Text(name.clone())
            ),
            Self::PreviewChanged(_) => lorebay_core::preview_changed_message(),
            Self::UsersFile { name } => message!(
                messages,
                "person-users-file-remove",
                name = MessageValue::Text(name.clone())
            ),
        }
    }
}

impl From<TenantError> for PeopleError {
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

pub(crate) async fn change_person(
    state: &AuthState,
    caller: &PersonCaller,
    target: PeopleTarget,
    body: OrgPersonChange,
) -> Result<ChangedPerson, PeopleError> {
    let context = WriteContext::new(caller, target)?;
    let keyed = context
        .key
        .map(|key| build_keyed_write(state, &context, Method::PATCH, key, &body))
        .transpose()?;
    let (tx, claimed) = begin_and_claim(state, keyed.as_ref()).await?;
    let fresh = match claimed {
        ClaimedWrite::Fresh(run) => run,
        ClaimedWrite::Recorded(outcome) => {
            replay_authorized(state, tx, &context, WriteMode::Change).await?;
            let result_id = outcome.result_ids.first().copied().ok_or_else(|| {
                PeopleError::Internal(anyhow::anyhow!("missing replay result ID"))
            })?;
            return read_person_state(
                state,
                &caller.tenant_id,
                &context,
                result_id,
                outcome.status,
            )
            .await;
        }
    };
    let (person, role) = run_fresh_write(state, tx, fresh, context.target_id, async |write| {
        let changed =
            change_org_person_in(write, caller, &context.namespace, context.target_id, body)
                .await?;
        Ok((
            changed.person,
            changed.role.map(|role| role.as_str().to_owned()),
        ))
    })
    .await?;
    Ok(ChangedPerson::builder()
        .status(StatusCode::OK)
        .person(person)
        .role(role)
        .build())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemovePersonInput {
    pub(crate) confirm: RemovalConfirmation,
    pub(crate) wire_confirm: bool,
    #[builder(default = None)]
    pub(crate) wire_confirmation: Option<String>,
    #[builder(default = None)]
    pub(crate) added_at: Option<i64>,
}

pub(crate) async fn remove_person(
    state: &AuthState,
    caller: &PersonCaller,
    target: PeopleTarget,
    input: RemovePersonInput,
) -> Result<StatusCode, PeopleError> {
    let context = WriteContext::new(caller, target)?;
    let keyed = context
        .key
        .map(|key| {
            build_keyed_write(
                state,
                &context,
                Method::DELETE,
                key,
                &RemovePersonBody {
                    confirm: input.wire_confirm,
                    confirmation: input.wire_confirmation.clone(),
                    added_at: input.added_at,
                },
            )
        })
        .transpose()?;
    let RemovalConfirmation::Confirmed(token) = input.confirm else {
        let preview = preview_removal(state, &context, keyed.as_ref()).await?;
        return Err(PeopleError::ConfirmPreview(Box::new(preview)));
    };
    let (tx, claimed) = begin_and_claim(state, keyed.as_ref()).await?;
    let fresh = match claimed {
        ClaimedWrite::Fresh(run) => run,
        ClaimedWrite::Recorded(outcome) => {
            replay_authorized(state, tx, &context, WriteMode::Remove).await?;
            return status_from_u16(outcome.status);
        }
    };
    run_fresh_write(state, tx, fresh, context.target_id, async |write| {
        run_person_removal(
            write,
            state,
            &context,
            keyed.as_ref(),
            (&token, input.added_at),
        )
        .await
    })
    .await?;
    Ok(StatusCode::OK)
}

#[derive(Serialize)]
struct RemovePersonBody {
    confirm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirmation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RemovalChallengeBinding<'a> {
    request_digest: &'a [u8],
    member_added_at: i64,
}

#[derive(Debug)]
pub(crate) struct PersonRemovalPreview {
    pub(crate) person: Person,
    pub(crate) org: String,
    pub(crate) leaving: bool,
    pub(crate) departure: PersonDeparturePreview,
    pub(crate) vendors: BTreeMap<String, KnowledgeProposalVendor>,
    pub(crate) cli_sign_ins: u64,
    pub(crate) server: Preview,
    pub(crate) confirmation: String,
}

impl PersonRemovalPreview {
    pub(crate) fn access_line(&self) -> Message {
        let PersonRemovalPreview {
            person,
            org,
            leaving,
            ..
        } = self;
        let name = &person.name;
        let text = |value: &String| MessageValue::Text(value.clone());
        if person.removed_at.is_some() && person.left {
            message!(
                messages,
                "person-remove-preview-already-left",
                name = text(name),
                org = text(org)
            )
        } else if person.removed_at.is_some() {
            message!(
                messages,
                "person-remove-preview-already-removed",
                name = text(name),
                org = text(org)
            )
        } else if *leaving {
            message!(messages, "person-remove-preview-self", org = text(org))
        } else {
            message!(
                messages,
                "person-remove-preview-other",
                name = text(name),
                org = text(org)
            )
        }
    }
}

async fn preview_removal(
    state: &AuthState,
    context: &WriteContext,
    keyed: Option<&KeyedWrite>,
) -> Result<PersonRemovalPreview, PeopleError> {
    let tx = begin_read(state.database.connection()).await?;
    if let Some(keyed) = keyed {
        find_outcome(&tx, keyed).await?;
    }
    let caller = &context.library_caller;
    state
        .library
        .allow_write_caller_policy(&tx, caller, WriteOperation::RemovePerson)
        .await??;
    check_locked_state(&tx, context).await?;
    let namespace = resolve_tenant(&tx, &context.namespace.id).await?;
    if namespace.id != caller.tenant_id {
        return Err(PeopleError::NotFound);
    }
    let links = AccountPersonRepository { connection: &tx };
    let actor_link = links
        .by_account_and_tenant(context.actor_account_id, context.tenant_uuid)
        .await?;
    ensure_active_actor(&tx, &actor_link, context).await?;
    ensure_permission(WriteMode::Remove, &actor_link, context)?;
    let target_link = links
        .by_person(context.tenant_uuid, context.target_id)
        .await?
        .ok_or(PeopleError::NotFound)?;
    let person = person_by_id(&tx, &caller.tenant_id, &context.target_id_str)
        .await?
        .ok_or(PeopleError::NotFound)?;
    check_removal_source(
        state.people_source,
        &context.namespace.name,
        context.namespace.person_name.as_deref(),
    )?;
    let now = DateTime::<Utc>::from(state.clock.now());
    let departure =
        preview_person_departure(&state.library, &tx, &context.library_caller, &person.id);
    let (departure, vendors, cli_sign_ins) = removal_effects(
        &tx,
        context,
        (&person, target_link.account_id),
        now,
        departure,
    )
    .await?;
    let server = removal_server_preview(&state.library, &tx, caller, &person.id).await?;
    tx.commit().await?;
    let mut preview = PersonRemovalPreview {
        person,
        org: namespace.name,
        leaving: context.target_id == context.actor_person_id,
        departure,
        vendors,
        cli_sign_ins,
        server,
        confirmation: String::new(),
    };
    let _ = attach_removal_confirmation(&mut preview, context)?;
    Ok(preview)
}

fn attach_removal_confirmation(
    preview: &mut PersonRemovalPreview,
    context: &WriteContext,
) -> Result<PersonRemovalConfirmation, PeopleError> {
    let checker = PersonRemovalConfirmation::capture(
        (
            context.tenant_uuid,
            context.target_id,
            context.actor_person_id,
        ),
        &preview.departure,
        preview.cli_sign_ins,
        &preview.server.lines,
    )?;
    preview.confirmation = checker.encode()?;
    Ok(checker)
}

async fn removal_effects(
    tx: &DatabaseTransaction,
    context: &WriteContext,
    (person, account_id): (&Person, Uuid),
    now: DateTime<Utc>,
    departure: impl Future<Output = anyhow::Result<PersonDeparturePreview>>,
) -> Result<
    (
        PersonDeparturePreview,
        BTreeMap<String, KnowledgeProposalVendor>,
        u64,
    ),
    PeopleError,
> {
    if person.removed_at.is_some() {
        return Ok((PersonDeparturePreview::default(), BTreeMap::new(), 0));
    }
    let mut departure = departure.await?;
    let vendors = merge_sponsored_agents(
        tx,
        context.tenant_uuid,
        context.target_id,
        now,
        &mut departure.agents,
    )
    .await?;
    let cli_sign_ins = PersonSignInRepository::builder()
        .connection(tx)
        .build()
        .count_unended_in_tenant(context.tenant_uuid, account_id)
        .await?;
    Ok((departure, vendors, cli_sign_ins))
}

pub(crate) async fn merge_sponsored_agents(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    sponsor_id: Uuid,
    now: DateTime<Utc>,
    previews: &mut Vec<AgentRemovalPreview>,
) -> anyhow::Result<BTreeMap<String, KnowledgeProposalVendor>> {
    let mut agents: BTreeMap<_, _> = previews
        .drain(..)
        .map(|preview| (preview.agent_id.clone(), preview))
        .collect();
    for agent in (AgentRepository { connection: tx })
        .in_sponsor(tenant_id, sponsor_id)
        .await?
    {
        if agent.disconnected_at.is_some() {
            continue;
        }
        let id = agent.id.to_string();
        let entry = agents
            .entry(id.clone())
            .or_insert_with(|| AgentRemovalPreview {
                agent_id: id,
                agent_name: String::new(),
                tasks_canceled: 0,
                planned_tasks_returned: 0,
                requests_withdrawn: 0,
                goals_released: 0,
                canceled_tasks: Vec::new(),
                returned_tasks: Vec::new(),
                released_goals: Vec::new(),
                withdrawn_requests: Vec::new(),
                outside_withdrawn_requests: Vec::new(),
            });
        entry.agent_name = agent.name;
    }
    previews.extend(agents.into_values());
    previews.sort_by(|a, b| (&a.agent_name, &a.agent_id).cmp(&(&b.agent_name, &b.agent_id)));
    let agent_ids = previews
        .iter()
        .filter_map(|preview| Uuid::parse_str(&preview.agent_id).ok())
        .collect::<Vec<_>>();
    let marks = load_agent_vendor_marks(tx, tenant_id, &agent_ids, now).await?;
    Ok(marks
        .into_iter()
        .map(|(id, mark)| (id.to_string(), KnowledgeProposalVendor::from(&mark)))
        .collect())
}

const PEOPLE_ROUTE: &str = "/v1/namespaces/{namespace}/people/{person}";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WriteMode {
    Change,
    Remove,
}

impl WriteMode {
    pub(crate) const fn operation(self) -> WriteOperation {
        match self {
            Self::Change => WriteOperation::ChangePerson,
            Self::Remove => WriteOperation::RemovePerson,
        }
    }
}

pub(crate) enum ClaimedWrite {
    Fresh(Option<FreshRun>),
    Recorded(RecordedOutcome),
}

#[derive(Debug, Error)]
enum PeopleExit {
    #[error(transparent)]
    Admin(#[from] PeopleError),
    #[error("replayed")]
    Replay,
}

impl From<anyhow::Error> for PeopleExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Admin(PeopleError::Internal(error))
    }
}

impl From<CallerError> for PeopleExit {
    fn from(error: CallerError) -> Self {
        Self::Admin(PeopleError::Caller(error))
    }
}

impl From<DbErr> for PeopleExit {
    fn from(error: DbErr) -> Self {
        Self::Admin(PeopleError::Database(error))
    }
}

#[derive(Clone, Copy)]
enum PersonAuthority {
    Approved,
    Own,
}

struct WriteContext {
    authority: PersonAuthority,
    library_caller: Caller,
    actor_account_id: Uuid,
    actor_person_id: Uuid,
    tenant_uuid: Uuid,
    namespace: Namespace,
    target_id: Uuid,
    target_id_str: String,
    key: Option<IdempotencyKey>,
    requested_role: Option<OrgRole>,
}

impl WriteContext {
    fn new(caller: &PersonCaller, target: PeopleTarget) -> Result<Self, OrgPersonError> {
        Ok(Self {
            authority: PersonAuthority::Own,
            library_caller: VerifiedCaller::Person(caller.clone()).library_caller(),
            actor_account_id: require_stored_id(&caller.account_id)?,
            actor_person_id: require_stored_id(&caller.person_id)?,
            tenant_uuid: require_stored_id(&caller.tenant_id)?,
            namespace: target.namespace,
            target_id: target.person_id,
            target_id_str: target.person_id.to_string(),
            key: target.key,
            requested_role: None,
        })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LockedTarget {
    tenant: Tenant,
    actor_link: Option<account_person::Model>,
    target_link: Option<account_person::Model>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AuthorizedTarget {
    tenant: Tenant,
    actor_link: Option<account_person::Model>,
    target_link: account_person::Model,
    target_person: Person,
}

fn build_keyed_write(
    state: &AuthState,
    context: &WriteContext,
    method: Method,
    key: IdempotencyKey,
    body: &impl Serialize,
) -> Result<KeyedWrite, PeopleError> {
    let call = RouteCall::builder()
        .method(method.as_str())
        .route(PEOPLE_ROUTE)
        .tenant_id(Some(context.tenant_uuid))
        .object_ids(vec![context.target_id])
        .build();
    let digest =
        RequestDigest::of(&call, body).map_err(|error| PeopleError::Internal(error.into()))?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(context.actor_account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

pub(crate) async fn begin_and_claim(
    state: &AuthState,
    keyed: Option<&KeyedWrite>,
) -> Result<(DatabaseTransaction, ClaimedWrite), PeopleError> {
    let tx = state.database.begin_write().await?;
    let Some(keyed) = keyed else {
        return Ok((tx, ClaimedWrite::Fresh(None)));
    };
    match claim_write(&tx, keyed).await {
        Ok(Claim::Fresh(run)) => Ok((tx, ClaimedWrite::Fresh(Some(run)))),
        Ok(Claim::Recorded(outcome)) => Ok((tx, ClaimedWrite::Recorded(outcome))),
        Err(error) => {
            rollback(tx, "idempotency claim").await;
            Err(error.into())
        }
    }
}

async fn replay_authorized(
    state: &AuthState,
    tx: DatabaseTransaction,
    context: &WriteContext,
    mode: WriteMode,
) -> Result<(), PeopleError> {
    let result = state
        .library
        .run_write_in_transaction(&tx, async |write| {
            write
                .ask_caller_policy(&context.library_caller, mode.operation())
                .await??;
            let actor_link = AccountPersonRepository {
                connection: write.transaction(),
            }
            .by_account_and_tenant(context.actor_account_id, context.tenant_uuid)
            .await?;
            ensure_active_actor(write.transaction(), &actor_link, context)
                .await
                .map_err(PeopleError::from)?;
            ensure_permission(mode, &actor_link, context).map_err(PeopleError::from)?;
            Err::<(), PeopleExit>(PeopleExit::Replay)
        })
        .await;
    rollback(tx, "idempotent replay").await;
    match result {
        Err(PeopleExit::Replay) => Ok(()),
        Err(PeopleExit::Admin(error)) => Err(error),
        Ok(_) => Err(PeopleError::Internal(anyhow::anyhow!(
            "replay must exit without committing"
        ))),
    }
}

async fn run_fresh_write<T>(
    state: &AuthState,
    tx: DatabaseTransaction,
    fresh: Option<FreshRun>,
    person_id: Uuid,
    work: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, PeopleError>,
) -> Result<T, PeopleError> {
    let outcome = match state.library.run_write_in_transaction(&tx, work).await {
        Ok(outcome) => outcome,
        Err(error) => {
            rollback(tx, "people write").await;
            return Err(error);
        }
    };
    if let Some(run) = fresh
        && let Err(error) = record_done(run, &tx, person_id).await
    {
        rollback(tx, "idempotency record").await;
        return Err(error);
    }
    state
        .library
        .finish_write_with_erasures(
            tx,
            &outcome.records,
            &outcome.erasure_records,
            outcome.rate_limit_reservation,
        )
        .await?;
    Ok(outcome.value)
}

async fn run_person_change(
    write: &mut Write<'_>,
    context: &WriteContext,
    body: OrgPersonChange,
    check: impl AsyncFnOnce(&DatabaseTransaction, OrgPersonCheck<'_>) -> Result<(), OrgPersonError>,
) -> Result<CheckedOrgPerson, OrgPersonError> {
    let locked = lock_and_authorize(write, context, WriteMode::Change).await?;
    change_locked_person(
        write,
        context,
        (locked.target_link, locked.target_person),
        body,
        check,
    )
    .await
}

async fn change_locked_person(
    write: &mut Write<'_>,
    context: &WriteContext,
    (target_link, target_person): (account_person::Model, Person),
    body: OrgPersonChange,
    check: impl AsyncFnOnce(&DatabaseTransaction, OrgPersonCheck<'_>) -> Result<(), OrgPersonError>,
) -> Result<CheckedOrgPerson, OrgPersonError> {
    if target_person.removed_at.is_some() {
        return Err(OrgPersonError::NotFound);
    }
    let role = link_org_role(&target_link, context.namespace.kind)
        .map_err(anyhow::Error::from)?
        .ok_or(OrgPersonError::PersonalNamespaceRole)?;
    let role_change = RoleChange::between(role, body.role);
    let details = if matches!(context.authority, PersonAuthority::Approved) {
        PersonDetails::new(
            target_person.username.clone(),
            body.name.unwrap_or_else(|| target_person.name.clone()),
        )?
    } else {
        checked_person_details(write, &target_person, body.name)?
    };
    let before = HeldOrgPerson {
        person: target_person,
        role,
    };
    let proposed_role = body.role.unwrap_or(role);
    let asked = OrgPersonCheck {
        caller: &context.library_caller,
        namespace: &context.namespace,
        held: &before,
        proposed_role,
    };
    check(write.transaction(), asked).await?;
    let change = PersonChange::builder()
        .details(details)
        .role(role_change)
        .build();
    let person = apply_person_change(write, context, &target_link, change).await?;
    Ok(CheckedOrgPerson {
        changed: ChangedOrgPerson {
            person,
            role: Some(proposed_role),
        },
        before,
    })
}

pub(crate) fn checked_person_details(
    write: &Write<'_>,
    target_person: &Person,
    name: Option<String>,
) -> Result<PersonDetails, OrgPersonError> {
    if let Some(name) = name.as_deref() {
        check_changed(
            name,
            Some(&target_person.name),
            write.state().settings().core.texts.name,
        )
        .map_err(|over| OrgPersonError::InvalidChange {
            field: "name",
            detail: name_too_long_message(over),
        })?;
    }
    Ok(PersonDetails::new(
        target_person.username.clone(),
        name.unwrap_or_else(|| target_person.name.clone()),
    )?)
}

async fn apply_person_change(
    write: &mut Write<'_>,
    context: &WriteContext,
    target_link: &account_person::Model,
    change: PersonChange,
) -> Result<Person, OrgPersonError> {
    let role = change.role;
    let person = if matches!(context.authority, PersonAuthority::Approved) {
        change_person_approved(
            write,
            &context.library_caller,
            &context.target_id_str,
            change,
        )
        .await?
    } else {
        change_person_as(
            write,
            &context.library_caller,
            &context.target_id_str,
            change,
        )
        .await?
    };
    if let RoleChange::Changed { after, .. } = role {
        AccountPersonRepository {
            connection: write.transaction(),
        }
        .set_role(target_link.account_id, context.tenant_uuid, after.as_str())
        .await?;
    }
    Ok(person)
}

async fn run_person_removal(
    write: &mut Write<'_>,
    state: &AuthState,
    context: &WriteContext,
    keyed: Option<&KeyedWrite>,
    (token, added_at): (&str, Option<i64>),
) -> Result<(), PeopleError> {
    let locked = lock_and_authorize(write, context, WriteMode::Remove).await?;
    check_removal_source(
        state.people_source,
        &context.namespace.name,
        context.namespace.person_name.as_deref(),
    )?;
    write
        .allow_person_removal(&context.library_caller, &context.target_id_str)
        .await??;
    let server = removal_server_preview(
        &state.library,
        write.transaction(),
        &context.library_caller,
        &context.target_id_str,
    )
    .await?;
    if let Some(expected_added_at) = added_at
        && locked.target_person.created_at != expected_added_at
    {
        return Err(PeopleError::MembershipChanged);
    }
    if locked.target_person.removed_at.is_some() {
        return verify_and_remove_former(write, context, &locked.target_person, server, token)
            .await;
    }
    finish_active_removal(write, state, (context, &locked, keyed), (server, token)).await
}

async fn verify_and_remove_former(
    write: &mut Write<'_>,
    context: &WriteContext,
    person: &Person,
    server: Preview,
    token: &str,
) -> Result<(), PeopleError> {
    let mut preview = PersonRemovalPreview {
        person: person.clone(),
        org: context.namespace.name.clone(),
        leaving: context.target_id == context.actor_person_id,
        departure: PersonDeparturePreview::default(),
        vendors: BTreeMap::new(),
        cli_sign_ins: 0,
        server,
        confirmation: String::new(),
    };
    let checker = attach_removal_confirmation(&mut preview, context)?;
    if !checker.verify(token) {
        return Err(PeopleError::PreviewChanged(Box::new(preview)));
    }
    remove_person_as(write, &context.library_caller, &context.target_id_str).await?;
    Ok(())
}

async fn finish_active_removal(
    write: &mut Write<'_>,
    state: &AuthState,
    (context, locked, keyed): (&WriteContext, &AuthorizedTarget, Option<&KeyedWrite>),
    (server, token): (Preview, &str),
) -> Result<(), PeopleError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let locked_caller = locked_removal_caller(&locked.actor_link, context)?;
    let scope = (
        locked.target_link.tenant_id,
        Some(locked.target_link.account_id),
    );
    let cli_ending = CliTenantEnding::Retain {
        now,
        reason: CliSignInEndReason::Removed,
    };
    let needs_fresh = write
        .removal_needs_fresh_sign_in(&locked_caller, &context.target_id_str)
        .await?;
    let credentials = lock_tenant_credentials(write.transaction(), scope, cli_ending).await?;
    lock_person_control_change(
        write,
        &context.library_caller.tenant_id,
        context.target_id,
        PersonControlLock::DirectDeparture,
    )
    .await?;
    let mut preview = locked_removal_preview(write, state, context, locked, server).await?;
    let checker = attach_removal_confirmation(&mut preview, context)?;
    if !checker.verify(token) {
        return Err(PeopleError::PreviewChanged(Box::new(preview)));
    }
    let held_refusal = if needs_fresh {
        removal_fresh_ask(
            write,
            &locked_caller,
            &locked.target_person,
            &locked.tenant.name,
            keyed,
        )
        .await?
    } else {
        None
    };
    end_locked_tenant_credentials(
        &state.library,
        write.transaction(),
        scope,
        credentials,
        (
            cli_ending,
            removal_agent_ending(context, &locked_caller, now),
        ),
    )
    .await?;
    remove_person_as(write, &context.library_caller, &context.target_id_str).await?;
    if let Some(refusal) = held_refusal {
        return Err(refusal);
    }
    Ok(())
}

async fn locked_removal_preview(
    write: &Write<'_>,
    state: &AuthState,
    context: &WriteContext,
    locked: &AuthorizedTarget,
    server: Preview,
) -> Result<PersonRemovalPreview, PeopleError> {
    let departure =
        preview_person_departure_in(write, &context.library_caller, &context.target_id_str, None);
    let (departure, vendors, cli_sign_ins) = removal_effects(
        write.transaction(),
        context,
        (&locked.target_person, locked.target_link.account_id),
        DateTime::<Utc>::from(state.clock.now()),
        departure,
    )
    .await?;
    Ok(PersonRemovalPreview {
        person: locked.target_person.clone(),
        org: context.namespace.name.clone(),
        leaving: context.target_id == context.actor_person_id,
        departure,
        vendors,
        cli_sign_ins,
        server,
        confirmation: String::new(),
    })
}

fn locked_removal_caller(
    actor_link: &Option<account_person::Model>,
    context: &WriteContext,
) -> Result<Caller, PeopleError> {
    let link = actor_link.as_ref().ok_or(PeopleError::NotFound)?;
    let org_role = link_org_role(link, context.namespace.kind).map_err(anyhow::Error::from)?;
    Ok(Caller {
        org_role,
        ..context.library_caller.clone()
    })
}

fn removal_agent_ending(context: &WriteContext, caller: &Caller, now: i64) -> AgentTenantEnding {
    let reason = if context.target_id_str == caller.person_id() {
        "left"
    } else {
        "removed"
    };
    AgentTenantEnding::Retain(
        AgentEnding::new(now, reason, Some(context.actor_person_id)).with_channel(caller.channel),
    )
}

fn removal_fresh_action<'a>(
    caller: &Caller,
    person: &'a Person,
    tenant_name: &'a str,
) -> FreshAction<'a> {
    let (step, target) = if person.id == caller.person_id {
        ("step.leave_org", tenant_name)
    } else {
        ("step.remove_person", person.name.as_str())
    };
    FreshAction {
        operation: "remove_person",
        step,
        target,
    }
}

pub(super) async fn removal_fresh_ask(
    write: &Write<'_>,
    caller: &Caller,
    person: &Person,
    tenant_name: &str,
    keyed: Option<&KeyedWrite>,
) -> Result<Option<PeopleError>, PeopleError> {
    let Some(keyed) = keyed else {
        return Ok(Some(PeopleError::MissingKey));
    };
    let action = removal_fresh_action(caller, person, tenant_name);
    // Bind both the caller's request digest and this membership's start time without changing the receipt digest.
    let challenge_digest = RequestDigest::of(
        &keyed.call,
        &RemovalChallengeBinding {
            request_digest: keyed.digest.as_bytes(),
            member_added_at: person.created_at,
        },
    )
    .map_err(|error| PeopleError::Internal(error.into()))?;
    let challenge_keyed = KeyedWrite {
        digest: challenge_digest,
        ..keyed.clone()
    };
    let fresh_ask = FreshAsk {
        need: FreshNeed::Write(&challenge_keyed),
        action,
    };
    match write
        .state()
        .require_fresh_sign_in(write.transaction(), caller, fresh_ask)
        .await
    {
        Ok(()) => Ok(None),
        Err(error) => match error.downcast::<CallerError>() {
            Ok(caller_error) => Ok(Some(PeopleError::Caller(caller_error))),
            Err(other) => Err(PeopleError::Internal(other)),
        },
    }
}

pub(crate) fn check_removal_source(
    source: PeopleSource,
    tenant_name: &str,
    person_name: Option<&str>,
) -> Result<(), PeopleError> {
    if let Some(name) = person_name {
        return Err(PeopleError::PersonalNamespace {
            name: name.to_owned(),
        });
    }
    if source == PeopleSource::UsersFile {
        return Err(PeopleError::UsersFile {
            name: tenant_name.to_owned(),
        });
    }
    Ok(())
}

async fn lock_and_authorize(
    write: &mut Write<'_>,
    context: &WriteContext,
    mode: WriteMode,
) -> Result<AuthorizedTarget, OrgPersonError> {
    write
        .ask_caller_policy(&context.library_caller, mode.operation())
        .await??;
    let pre_link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, context.target_id)
    .await?;
    let target_account_id = pre_link.map(|link| link.account_id);
    let locked = acquire_locks(write.transaction(), context, target_account_id, mode).await?;
    ensure_active_actor(write.transaction(), &locked.actor_link, context).await?;
    ensure_permission(mode, &locked.actor_link, context)?;
    let Some(target_link) = locked
        .target_link
        .filter(|link| link.person_id == context.target_id)
    else {
        return Err(OrgPersonError::NotFound);
    };
    refuse_deleting_role_target(
        write.transaction(),
        context.actor_person_id,
        &target_link,
        context.requested_role,
    )
    .await?;
    let Some(target_person) = person_by_id(
        write.transaction(),
        &context.library_caller.tenant_id,
        &context.target_id_str,
    )
    .await?
    else {
        return Err(OrgPersonError::NotFound);
    };
    Ok(AuthorizedTarget {
        tenant: locked.tenant,
        actor_link: locked.actor_link,
        target_link,
        target_person,
    })
}

pub(crate) async fn refuse_deleting_role_target(
    tx: &DatabaseTransaction,
    actor: Uuid,
    target: &account_person::Model,
    role: Option<OrgRole>,
) -> Result<(), OrgPersonError> {
    if role.is_some()
        && target.person_id != actor
        && (AccountChangeRepository { connection: tx })
            .deletion_by_account(target.account_id)
            .await?
            .is_some()
    {
        return Err(OrgPersonError::NotFound);
    }
    Ok(())
}

async fn acquire_locks(
    tx: &DatabaseTransaction,
    context: &WriteContext,
    target_account_id: Option<Uuid>,
    mode: WriteMode,
) -> Result<LockedTarget, OrgPersonError> {
    lock_accounts(tx, context.actor_account_id, target_account_id, mode).await?;
    if matches!(context.authority, PersonAuthority::Approved) {
        lock_tenant_for_space_state(tx, &context.library_caller.tenant_id).await?;
    }
    let tenant = lock_tenant_for_person_change(tx, &context.library_caller.tenant_id).await?;
    check_locked_state(tx, context).await?;
    let links = AccountPersonRepository { connection: tx };
    let (actor_link, target_link) = match target_account_id {
        Some(target_acct) if target_acct == context.actor_account_id => {
            let row = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            (row.clone(), row)
        }
        Some(target_acct) if context.actor_person_id < context.target_id => {
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            let target = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            (actor, target)
        }
        Some(target_acct) => {
            let target = lock_target_link(&links, target_acct, context.tenant_uuid, mode).await?;
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            (actor, target)
        }
        None => {
            let actor = links
                .lock_share(context.actor_account_id, context.tenant_uuid)
                .await?;
            (actor, None)
        }
    };
    Ok(LockedTarget {
        tenant,
        actor_link,
        target_link,
    })
}

async fn check_locked_state(
    tx: &DatabaseTransaction,
    context: &WriteContext,
) -> Result<(), OrgPersonError> {
    let kind = tenant_kind(tx, &context.library_caller.tenant_id).await?;
    if kind == TenantKind::Personal && context.requested_role.is_some() {
        return Err(OrgPersonError::PersonalNamespaceRole);
    }
    if kind != context.namespace.kind {
        return Err(OrgPersonError::NotFound);
    }
    refuse_inactive_account(tx, context.actor_account_id).await?;
    Ok(())
}

async fn lock_accounts(
    tx: &DatabaseTransaction,
    actor_account_id: Uuid,
    target_account_id: Option<Uuid>,
    mode: WriteMode,
) -> Result<(), DbErr> {
    let accounts = AccountRepository { connection: tx };
    match target_account_id {
        Some(other) if other == actor_account_id && mode == WriteMode::Remove => {
            accounts.lock_for_no_key_update(other).await?;
        }
        Some(other) if other < actor_account_id => {
            lock_target_account(&accounts, other, mode).await?;
            accounts.lock_key_share(actor_account_id).await?;
        }
        Some(other) if other > actor_account_id => {
            accounts.lock_key_share(actor_account_id).await?;
            lock_target_account(&accounts, other, mode).await?;
        }
        _ => {
            accounts.lock_key_share(actor_account_id).await?;
        }
    }
    Ok(())
}

async fn lock_target_account(
    accounts: &AccountRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
    mode: WriteMode,
) -> Result<(), DbErr> {
    match mode {
        WriteMode::Change => accounts.lock_key_share(account_id).await?,
        WriteMode::Remove => accounts.lock_for_no_key_update(account_id).await?,
    };
    Ok(())
}

async fn lock_target_link(
    links: &AccountPersonRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
    tenant_id: Uuid,
    mode: WriteMode,
) -> Result<Option<account_person::Model>, DbErr> {
    match mode {
        WriteMode::Change => links.lock_no_key_update(account_id, tenant_id).await,
        WriteMode::Remove => links.lock_for_removal(account_id, tenant_id).await,
    }
}

async fn ensure_active_actor(
    tx: &DatabaseTransaction,
    actor_link: &Option<account_person::Model>,
    context: &WriteContext,
) -> Result<(), OrgPersonError> {
    let matching = actor_link
        .as_ref()
        .filter(|link| link.person_id == context.actor_person_id)
        .cloned();
    let active = active_linked_person(tx, &context.library_caller.tenant_id, matching).await?;
    if active.is_some_and(|person| person.id == context.library_caller.person_id) {
        Ok(())
    } else {
        Err(OrgPersonError::NotFound)
    }
}

fn ensure_permission(
    mode: WriteMode,
    actor_link: &Option<account_person::Model>,
    context: &WriteContext,
) -> Result<(), OrgPersonError> {
    let is_admin =
        actor_link.as_ref().and_then(|link| link.role.as_deref()) == Some(OrgRole::Admin.as_str());
    let allowed = match mode {
        WriteMode::Change => is_admin,
        WriteMode::Remove => is_admin || context.actor_person_id == context.target_id,
    };
    if allowed {
        Ok(())
    } else {
        Err(OrgPersonError::RoleNotAllowed {
            tenant_name: context.namespace.name.clone(),
        })
    }
}

async fn read_person_state(
    state: &AuthState,
    tenant_id: &str,
    context: &WriteContext,
    person_id: Uuid,
    status: u16,
) -> Result<ChangedPerson, PeopleError> {
    let status = status_from_u16(status)?;
    let read_tx = begin_read(state.database.connection()).await?;
    let person = person_by_id(&read_tx, tenant_id, &person_id.to_string()).await?;
    let link = AccountPersonRepository {
        connection: &read_tx,
    }
    .by_person(context.tenant_uuid, person_id)
    .await?;
    read_tx.commit().await?;
    let Some(person) = person else {
        return Err(PeopleError::NotFound);
    };
    Ok(ChangedPerson::builder()
        .status(status)
        .person(person)
        .role(link.and_then(|link| link.role))
        .build())
}

async fn record_done(
    run: FreshRun,
    tx: &DatabaseTransaction,
    person_id: Uuid,
) -> Result<(), PeopleError> {
    let outcome = RecordedOutcome::builder()
        .status(StatusCode::OK.as_u16())
        .result_ids(from_ref(&person_id).to_vec())
        .build();
    run.record(tx, &outcome).await?;
    Ok(())
}

fn status_from_u16(status: u16) -> Result<StatusCode, PeopleError> {
    StatusCode::from_u16(status)
        .map_err(|error| PeopleError::Internal(anyhow::anyhow!("invalid recorded status: {error}")))
}

pub(crate) async fn rollback(tx: DatabaseTransaction, action: &'static str) {
    if let Err(error) = tx.rollback().await {
        tracing::warn!(%error, action, "could not roll back transaction");
    }
}

async fn control_context(
    write: &Write<'_>,
    caller: &Caller,
    target: Uuid,
) -> Result<WriteContext, OrgPersonError> {
    let tenant = resolve_tenant(write.transaction(), &caller.tenant_id).await?;
    let named = lorebay_core::namespace_name(caller.tenant_kind, tenant.name);
    let namespace = Namespace::builder()
        .id(tenant.id)
        .slug(tenant.slug.clone())
        .name(named.name)
        .person_name(named.person_name)
        .kind(caller.tenant_kind)
        .address(format!(
            "{}/{}",
            write.state().settings().web_base.trim_end_matches('/'),
            tenant.slug
        ))
        .role(caller.org_role)
        .permissions(Vec::new())
        .build();
    Ok(WriteContext {
        authority: PersonAuthority::Approved,
        library_caller: caller.clone(),
        actor_account_id: require_stored_id(
            caller
                .account_id
                .as_deref()
                .ok_or(OrgPersonError::NotFound)?,
        )?,
        actor_person_id: require_stored_id(&caller.person_id)?,
        tenant_uuid: require_stored_id(&caller.tenant_id)?,
        namespace,
        target_id: target,
        target_id_str: target.to_string(),
        key: None,
        requested_role: None,
    })
}

pub(crate) async fn lock_person_control(
    write: &Write<'_>,
    caller: &Caller,
    person: Uuid,
    mode: WriteMode,
) -> Result<(), OrgPersonError> {
    let context = control_context(write, caller, person).await?;
    let link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, person)
    .await?;
    acquire_locks(
        write.transaction(),
        &context,
        link.as_ref().map(|row| row.account_id),
        mode,
    )
    .await?;
    if mode == WriteMode::Remove
        && let Some(link) = link
    {
        lock_tenant_credentials(
            write.transaction(),
            (context.tenant_uuid, Some(link.account_id)),
            CliTenantEnding::Retain {
                now: write.clock_time().timestamp_millis(),
                reason: CliSignInEndReason::Removed,
            },
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn approved_person_change(
    write: &mut Write<'_>,
    caller: &Caller,
    person: Uuid,
    body: OrgPersonChange,
) -> Result<(), OrgPersonError> {
    let context = control_context(write, caller, person).await?;
    let target_link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, person)
    .await?
    .ok_or(OrgPersonError::NotFound)?;
    let target_person = person_by_id(write.transaction(), &caller.tenant_id, &person.to_string())
        .await?
        .ok_or(OrgPersonError::NotFound)?;
    change_locked_person(
        write,
        &context,
        (target_link, target_person),
        body,
        async |_, _| Ok(()),
    )
    .await?;
    Ok(())
}

pub(crate) async fn approved_person_removal(
    write: &mut Write<'_>,
    clock: &dyn Clock,
    caller: &Caller,
    person: Uuid,
) -> Result<(), PeopleError> {
    let context = control_context(write, caller, person).await?;
    let link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, person)
    .await?;
    if let Some(link) = link {
        let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
        end_tenant_credentials(
            write.state(),
            write.transaction(),
            (context.tenant_uuid, Some(link.account_id)),
            CliTenantEnding::Retain {
                now,
                reason: CliSignInEndReason::Removed,
            },
            removal_agent_ending(&context, caller, now),
        )
        .await?;
    }
    remove_person_approved(write, caller, &person.to_string()).await?;
    Ok(())
}

pub(crate) async fn person_control_preview(
    write: &Write<'_>,
    caller: &Caller,
    person: &Person,
    approval: Uuid,
    now: DateTime<Utc>,
) -> Result<PersonRemovalPreview, PeopleError> {
    let context = control_context(write, caller, require_stored_id(&person.id)?).await?;
    let link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(context.tenant_uuid, context.target_id)
    .await?;
    let (departure, vendors, cli_sign_ins) = if let Some(link) = link {
        let caller = &context.library_caller;
        let departure = preview_person_departure_in(write, caller, &person.id, Some(approval));
        let tx = write.transaction();
        removal_effects(tx, &context, (person, link.account_id), now, departure).await?
    } else {
        (PersonDeparturePreview::default(), BTreeMap::new(), 0)
    };
    let server =
        removal_server_preview(write.state(), write.transaction(), caller, &person.id).await?;
    Ok(PersonRemovalPreview {
        person: person.clone(),
        org: context.namespace.name,
        leaving: caller.person_id == person.id,
        departure,
        vendors,
        cli_sign_ins,
        server,
        confirmation: String::new(),
    })
}

async fn removal_server_preview(
    library: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
) -> anyhow::Result<Preview> {
    library
        .preview_entitlements(
            tx,
            &WriteAsk {
                operation: WriteOperation::RemovePerson,
                caller: Some(caller),
                space_id: None,
                subject: Some(WriteSubject::Person(person)),
            },
        )
        .await
}
