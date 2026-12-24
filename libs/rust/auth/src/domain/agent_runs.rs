use std::sync::Arc;

use lorebay_core::{
    AgentWriteReservation, CallTarget, Caller, CallerError, FreshAction, FreshAsk, FreshNeed,
    SpaceAccessError, TenantError, VENDORS, VendorSpec, Write, WriteOperation, agent_active_spaces,
    and_list, resolve_space,
};
use lorebay_database::Database;
use lorebay_http::{
    ApiTime, Claim, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RouteCall,
    claim_write,
};
use lorebay_types::{Secret, sha256_hex, unix_millis};
use sea_orm::sea_query::LockType;
use sea_orm::{ActiveEnum, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{
    AccessError, AgentTenantLock, PersonCaller, active_linked_person, lock_agent_graph,
};
use super::agents::{
    AgentError, coding_tool, is_live_connection, resolve_agent_target, tool_vendor,
};
use super::authorization::{AuthorizationError, charge_sign_in_start, check_sign_in_cap};
use super::caller::VerifiedCaller;
use super::client_document::require_current_document;
use super::named_agents::{NamedAgentError, build_keyed_write};
use super::oauth_client::RegisteredClientMetadata;
use super::oauth_token::{RunCodeExchange, TokenError, check_target_tenant, set_client};
use super::person_sign_in::{Tokens, issue_tokens, new_refresh_token, token_audiences};
use super::primary_key;
use super::stored::{DAY_MILLIS, require_stored_id, stored_time, wire_time};
use super::token::{TokenKind, TokenSubject};
use crate::AuthState;
use crate::entity::{agent, agent_sign_in, agent_sign_in_agent, oauth_client};
use crate::repository::OAuthClientRepository;
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, SignInKind};
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

#[derive(Debug, Error)]
pub(crate) enum AddRunError {
    #[error(transparent)]
    Agent(#[from] NamedAgentError),
    #[error(transparent)]
    Limit(#[from] AuthorizationError),
}

#[derive(Clone, Copy, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewRun<'a> {
    pub agent: &'a str,
    pub space: Option<&'a str>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AddedRun {
    pub sign_in: Uuid,
    /// Present only in the answer that made the run.
    pub code: Option<Secret<String>>,
    pub expires_at: Option<ApiTime>,
}

impl From<anyhow::Error> for AddRunError {
    fn from(error: anyhow::Error) -> Self {
        Self::Agent(error.into())
    }
}

/// The retry key of one `add_run` call.
pub(crate) fn add_run_key(
    state: &AuthState,
    caller: &VerifiedCaller,
    (tenant_id, run): (&str, NewRun<'_>),
    key: IdempotencyKey,
) -> Result<KeyedWrite, NamedAgentError> {
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/agents/{agent}/runs")
        .tenant_id(Some(require_stored_id(tenant_id)?))
        .build();
    build_keyed_write(
        IdempotencyCaller::Account(require_stored_id(&person.account_id)?),
        &run,
        key,
        call,
        state.clock.now(),
    )
    .map_err(Into::into)
}

/// Adds a waiting sign-in to the caller's own agent, for a run with no browser.
pub(crate) async fn add_run(
    state: &AuthState,
    caller: &VerifiedCaller,
    run: NewRun<'_>,
    keyed: &KeyedWrite,
) -> Result<AddedRun, AddRunError> {
    let person = caller
        .person()
        .map_err(|_| NamedAgentError::SponsorRequired)?;
    let library_caller = caller.library_caller();
    let transaction = state
        .database
        .begin_write()
        .await
        .map_err(NamedAgentError::from)?;
    let attempt = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            let caller = (&library_caller, person);
            write_run(state, write, caller, (run, keyed)).await
        })
        .await;
    let outcome = match attempt {
        Ok(outcome) => outcome,
        Err(error) => {
            transaction
                .rollback()
                .await
                .map_err(NamedAgentError::from)?;
            return Err(error);
        }
    };
    let (added, reservation) = outcome.value;
    state
        .library
        .finish_write(transaction, &outcome.records, reservation)
        .await?;
    Ok(added)
}

/// The agent and the sign-in whose tool the run copies.
struct RunSource {
    agent: agent::Model,
    sign_in: agent_sign_in::Model,
}

async fn write_run(
    state: &AuthState,
    write: &mut Write<'_>,
    (caller, person): (&Caller, &PersonCaller),
    (run, keyed): (NewRun<'_>, &KeyedWrite),
) -> Result<(AddedRun, Option<AgentWriteReservation>), AddRunError> {
    let claim = claim_write(write.transaction(), keyed)
        .await
        .map_err(NamedAgentError::from)?;
    write
        .begin_operation(caller, WriteOperation::AddRun, CallTarget::None)
        .await?
        .map_err(NamedAgentError::from)?;
    let claimed = match claim {
        Claim::Recorded(outcome) => {
            write.finish_without_record();
            return Ok((replayed_run(write.transaction(), &outcome).await?, None));
        }
        Claim::Fresh(claimed) => claimed,
    };
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let source = run_source(write.transaction(), person, (run.agent, now)).await?;
    let space = run_space(write.transaction(), caller, &source.agent, run.space).await?;
    let account = require_stored_id(&person.account_id).map_err(NamedAgentError::from)?;
    check_sign_in_cap(state, write.transaction(), (account, &person.tenant_id)).await?;
    require_fresh(state, write.transaction(), (caller, keyed), &source.agent).await?;
    let reservation = charge_sign_in_start(state, write.transaction(), &person.account_id)
        .await?
        .map(|held| AgentWriteReservation::new(Arc::clone(&state.identity.rate_limits), held));
    let added = insert_run(state, write.transaction(), &source, space).await?;
    let recorded = RecordedOutcome {
        status: 201,
        result_ids: vec![added.sign_in],
        erasure_entry_id: None,
    };
    claimed
        .record(write.transaction(), &recorded)
        .await
        .map_err(NamedAgentError::from)?;
    write.record(WriteOperation::AddRun, &person.tenant_id, Vec::new());
    Ok((added, reservation))
}

async fn replayed_run(
    transaction: &DatabaseTransaction,
    outcome: &RecordedOutcome,
) -> Result<AddedRun, NamedAgentError> {
    let sign_in = *outcome
        .result_ids
        .first()
        .ok_or(NamedAgentError::NotFound)?;
    let row = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(sign_in)
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    Ok(AddedRun {
        sign_in,
        code: None,
        expires_at: row
            .run_code_expires_at
            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
    })
}

async fn run_source(
    transaction: &DatabaseTransaction,
    person: &PersonCaller,
    (agent, now): (&str, i64),
) -> Result<RunSource, NamedAgentError> {
    let account = require_stored_id(&person.account_id)?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let sponsor = require_stored_id(&person.person_id)?;
    let write = AgentTenantLock::Write;
    let link = lock_agent_graph(transaction, account, &person.tenant_id, write).await?;
    active_linked_person(transaction, &person.tenant_id, link)
        .await
        .map_err(anyhow::Error::from)?
        .filter(|found| found.id == person.person_id)
        .ok_or(NamedAgentError::SponsorRequired)?;
    let agent = resolve_agent_target(transaction, (tenant, sponsor), (agent, None), false)
        .await
        .map_err(|error| match error {
            AgentError::NotFound => NamedAgentError::NotFound,
            error => NamedAgentError::Internal(error.into()),
        })?;
    if agent.disconnected_at.is_some() {
        return Err(NamedAgentError::NotFound);
    }
    let sign_in = newest_run_tool(transaction, (tenant, agent.id), now)
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    Ok(RunSource { agent, sign_in })
}

/// The agent's newest usable sign-in from a tool that runs unattended.
async fn newest_run_tool(
    transaction: &DatabaseTransaction,
    (tenant, agent): (Uuid, Uuid),
    now: i64,
) -> Result<Option<agent_sign_in::Model>, DbErr> {
    let ids = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant, &[agent])
        .await?
        .into_iter()
        .filter(|link| link.ended_at.is_none())
        .map(|link| link.agent_sign_in_id)
        .collect::<Vec<_>>();
    let rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant, &ids)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(row, _)| row)
        .filter(|row| {
            let tool = coding_tool(row.tool_code.as_deref(), &row.tool_name);
            is_live_connection(row, now) && RUN_TOOLS.contains(&tool)
        })
        .max_by_key(|row| (row.created_at, row.id)))
}

/// The named space, or else the agent's only one.
async fn run_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: &agent::Model,
    named: Option<&str>,
) -> Result<Uuid, NamedAgentError> {
    let owner = (agent.tenant_id, agent.sponsor_person_id);
    let spaces = agent_active_spaces(transaction, owner, agent.id).await?;
    let chosen = match named {
        Some(reference) => match resolve_space(transaction, caller, reference).await {
            Ok(space) => Some(require_stored_id(&space.id)?),
            Err(SpaceAccessError::NotFound) => None,
            Err(error) => return Err(error.into()),
        },
        None => match spaces.as_slice() {
            [(only, _)] => Some(*only),
            _ => None,
        },
    };
    chosen
        .filter(|chosen| spaces.iter().any(|(space, _)| space == chosen))
        .ok_or_else(|| space_needed(&agent.name, spaces))
}

fn space_needed(agent: &str, spaces: Vec<(Uuid, String)>) -> NamedAgentError {
    let mut names = spaces.into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    names.sort_unstable();
    let detail = if names.is_empty() {
        format!("{agent} isn't in a space yet.")
    } else {
        let names = and_list(&names);
        format!("{agent} works in {names}; name the space the run's sessions start in.")
    };
    NamedAgentError::Validation {
        field: "space",
        detail,
    }
}

async fn require_fresh(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (caller, keyed): (&Caller, &KeyedWrite),
    agent: &agent::Model,
) -> Result<(), NamedAgentError> {
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "add_run",
            label: "adding an unattended run to {target}",
            target: &agent.name,
        },
    };
    state
        .library
        .require_fresh_sign_in(transaction, caller, ask)
        .await
        .map_err(|error| match error.downcast::<CallerError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        })
}

async fn insert_run(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    source: &RunSource,
    space: Uuid,
) -> Result<AddedRun, NamedAgentError> {
    let code = new_refresh_token()?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let expires = stored_time(now + RUN_CODE_LIFETIME_MILLIS)?;
    let id = primary_key();
    let mut model = waiting_run(&source.sign_in, (id, space), now)?;
    model.run_code_hash = Set(Some(run_code_hash(state, &code)));
    model.run_code_expires_at = Set(Some(expires));
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .insert(agent_sign_in_agent::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(source.agent.tenant_id),
            agent_sign_in_id: Set(id),
            agent_id: Set(source.agent.id),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
            confirmed_at: Set(stored_time(now)?),
            ended_at: Set(None),
            ended_by: Set(None),
        })
        .await?;
    Ok(AddedRun {
        sign_in: id,
        code: Some(code),
        expires_at: Some(ApiTime(expires.with_timezone(&chrono::Utc))),
    })
}

/// A row with the source's client, tool and vendor, and no credential of either kind yet.
fn waiting_run(
    source: &agent_sign_in::Model,
    (id, space): (Uuid, Uuid),
    now: i64,
) -> Result<agent_sign_in::ActiveModel, DbErr> {
    Ok(agent_sign_in::ActiveModel {
        id: Set(id),
        account_id: Set(source.account_id),
        tenant_id: Set(source.tenant_id),
        oauth_client_id: Set(source.oauth_client_id),
        sponsor_person_id: Set(source.sponsor_person_id),
        kind: Set(SignInKind::UnattendedRun.to_value()),
        space_id: Set(Some(space)),
        last_refused_name: Set(None),
        first_used_at: Set(None),
        last_used_at: Set(None),
        unused_notified_at: Set(None),
        ended_at: Set(None),
        end_reason: Set(None),
        end_actor_id: Set(None),
        tool_name: Set(source.tool_name.clone()),
        tool_code: Set(source.tool_code.clone()),
        software_version: Set(source.software_version.clone()),
        vendor_code: Set(source.vendor_code.clone()),
        vendor_name: Set(source.vendor_name.clone()),
        vendor_strength: Set(source.vendor_strength.clone()),
        posts: Set(false),
        posts_source: Set(None),
        refresh_token_hash: Set(None),
        refresh_expires_at: Set(None),
        run_code_hash: Set(None),
        run_code_expires_at: Set(None),
        renewal_token_hash: Set(None),
        renewal_token_generation: Set(0),
        created_at: Set(stored_time(now)?),
    })
}

fn run_code_hash(state: &AuthState, code: &Secret<String>) -> String {
    state
        .identity
        .hash_key
        .keyed_hash("agent_run_code", code.expose())
}

/// Turns a waiting run's one-time code into its credential. A refusal spends nothing.
pub(super) async fn exchange_run_code(
    state: &AuthState,
    database: &Database,
    input: RunCodeExchange,
) -> Result<Tokens, TokenError> {
    let transaction = database.begin_write().await?;
    let seen = OAuthClientRepository::new(&transaction)
        .by_client_id(&input.client_id)
        .await?
        .filter(|client| require_current_document(state, client).is_ok())
        .ok_or(TokenError::InvalidGrant)?;
    let hash = run_code_hash(state, &input.code);
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let repository = AgentSignInRepository::builder()
        .connection(&transaction)
        .build();
    let found = repository
        .read_waiting_by_code_hash(&hash, now)
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    check_target_tenant(found.tenant_id, input.target_tenant.as_deref())?;
    lock_run_owner(&transaction, &found).await?;
    let client = lock_run_client(state, &transaction, &seen).await?;
    let (run, agent) = lock_waiting_run(&transaction, found.id, (&hash, now)).await?;
    check_run_vendor(&run, &agent, &client)?;
    let credential = new_refresh_token()?;
    let subject = TokenSubject::builder()
        .account(run.account_id)
        .sign_in(run.id)
        .kind(TokenKind::AgentSignIn)
        .tenant(Some(run.tenant_id))
        .audiences(token_audiences(state, TokenKind::AgentSignIn))
        .build();
    let tokens = issue_tokens(state, subject, credential.clone(), now)?;
    let mut model = run.into_active_model();
    set_client(&mut model, &client)?;
    model.refresh_token_hash = Set(Some(sha256_hex(credential.expose())));
    model.refresh_expires_at = Set(Some(stored_time(state.agent_timers.deadline(now)?)?));
    model.run_code_hash = Set(None);
    model.run_code_expires_at = Set(None);
    let run = repository.update(model).await?;
    if client.first_authorized_at.is_none() {
        OAuthClientRepository::new(&transaction)
            .mark_authorized(client.id, now)
            .await?;
    }
    super::agent_notices::append_run_notice(&state.library, &transaction, (&run, &agent), now)
        .await
        .map_err(anyhow::Error::from)?;
    database.commit_write(transaction).await?;
    Ok(tokens)
}

async fn lock_run_owner(
    transaction: &DatabaseTransaction,
    run: &agent_sign_in::Model,
) -> Result<(), TokenError> {
    let tenant = run.tenant_id.to_string();
    let write = AgentTenantLock::Write;
    let link = match lock_agent_graph(transaction, run.account_id, &tenant, write).await {
        Err(AccessError::Tenant(TenantError::NotFound)) => return Err(TokenError::InvalidGrant),
        link => link?,
    };
    active_linked_person(transaction, &tenant, link)
        .await?
        .filter(|person| person.id == run.sponsor_person_id.to_string())
        .ok_or(TokenError::InvalidGrant)?;
    Ok(())
}

/// Locks the client as strongly as marking it authorized will need, and reads it again.
async fn lock_run_client(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    seen: &oauth_client::Model,
) -> Result<oauth_client::Model, TokenError> {
    // All who connect a document app share its row, and nothing clears its first authorization.
    let lock = match (&seen.metadata_url, seen.first_authorized_at) {
        (None, _) => LockType::Update,
        (Some(_), Some(_)) => LockType::KeyShare,
        (Some(_), None) => LockType::NoKeyUpdate,
    };
    OAuthClientRepository::new(transaction)
        .lock_by_id(seen.id, lock)
        .await?
        .filter(|client| require_current_document(state, client).is_ok())
        .ok_or(TokenError::InvalidGrant)
}

/// Locks the run and checks it still waits for this code, on a live agent.
async fn lock_waiting_run(
    transaction: &DatabaseTransaction,
    id: Uuid,
    (hash, now): (&str, i64),
) -> Result<(agent_sign_in::Model, agent::Model), TokenError> {
    let run = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(id)
        .await?
        .filter(|run| {
            run.ended_at.is_none()
                && run.run_code_hash.as_deref() == Some(hash)
                && run
                    .run_code_expires_at
                    .is_some_and(|at| wire_time(at) > now)
        })
        .ok_or(TokenError::InvalidGrant)?;
    let agents = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_connections(run.tenant_id, &[run.id])
        .await?
        .into_iter()
        .filter(|link| link.ended_at.is_none())
        .map(|link| link.agent_id)
        .collect::<Vec<_>>();
    let agent = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(run.tenant_id, &agents)
        .await?
        .into_iter()
        .find(|agent| agent.disconnected_at.is_none())
        .ok_or(TokenError::InvalidGrant)?;
    Ok((run, agent))
}

fn check_run_vendor(
    run: &agent_sign_in::Model,
    agent: &agent::Model,
    client: &oauth_client::Model,
) -> Result<(), TokenError> {
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    let mark = metadata.vendor_mark(client);
    let needed = vendor_behind(
        run.vendor_code.as_deref(),
        (run.tool_code.as_deref(), &run.tool_name),
    );
    let offered = vendor_behind(
        mark.code,
        (metadata.software_id.as_deref(), &client.client_name),
    );
    if let Some(needed) = needed
        && offered == Some(needed)
    {
        return Ok(());
    }
    Err(TokenError::WrongVendor(format!(
        "This code connects a {} run to {}; it can't be used from {}.",
        needed.map_or(run.vendor_name.as_str(), |vendor| vendor.name),
        agent.name,
        offered.map_or(mark.name.as_str(), |vendor| vendor.name),
    )))
}

/// A tool's vendor: its mark's, or the one its name gives away where the mark names none.
fn vendor_behind(
    marked: Option<&str>,
    (code, name): (Option<&str>, &str),
) -> Option<&'static VendorSpec> {
    match marked {
        Some(marked) => VENDORS.iter().find(|vendor| vendor.code == marked),
        None => tool_vendor(code, name),
    }
}

const RUN_TOOLS: [&str; 2] = ["claude-code", "codex"];

// The `add_run` contract: a code lapses 24 hours after it is given.
const RUN_CODE_LIFETIME_MILLIS: i64 = DAY_MILLIS;
