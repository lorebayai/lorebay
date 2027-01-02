use lorebay_core::{
    Caller, CallerError, SpaceAccessError, TaskAccessError, TaskClaim, TaskError, TaskTarget,
    TenantError, decode_task_id, record_agent_call, renew_task_claim, validate_agent_session_key,
};
use lorebay_messages::Message;
use lorebay_types::{Secret, sha256_hex, unix_millis};
use sea_orm::DbErr;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{
    AccessError, AgentCaller, AgentVerifyContext, account_has_active_person, departed_sponsor,
    ended_sign_in_error, lock_account_link, verify_renewal_token,
};
use super::agents::holds_current_refresh;
use super::named_agents::NamedAgentError;
use super::person_sign_in::new_refresh_token;
use super::stored::stored_id;
use crate::AuthState;
use crate::problem::agent_only;
use crate::repository::agent_sign_in::AgentSignInRepository;

pub(crate) const RENEWAL_TOKEN_PREFIX: &str = "lbr_";

#[derive(Debug, Error)]
pub(crate) enum RenewalError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    NamedAgent(#[from] NamedAgentError),
    #[error(transparent)]
    SpaceAccess(#[from] SpaceAccessError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    TaskAccess(#[from] TaskAccessError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", .detail.english())]
    Validation {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MintedRenewalToken {
    pub renewal_token: Secret<String>,
    pub sign_in_id: String,
    pub generation: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ClaimRenewalInput {
    pub task_id: String,
    pub session_id: String,
    #[builder(default = None)]
    pub agent_id: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ClaimRenewalOutcome {
    pub task_id: String,
    pub state: String,
    pub claim: Option<TaskClaim>,
    pub renewed: bool,
}

pub(crate) async fn mint_renewal_token(
    state: &AuthState,
    caller: &Caller,
) -> Result<MintedRenewalToken, RenewalError> {
    let raw_sign_in = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(CallerError::AgentRequired)?;
    let sign_in_id = stored_id(raw_sign_in).ok_or(AccessError::Unauthorized)?;
    let account_id = caller
        .account_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(AccessError::Unauthorized)?;
    let tenant_id = stored_id(&caller.tenant_id).ok_or(AccessError::Unauthorized)?;
    let transaction = state.database.begin_write().await?;
    lock_account_link(&transaction, account_id, &caller.tenant_id).await?;
    let repo = AgentSignInRepository::builder()
        .connection(&transaction)
        .build();
    let sign_in = repo
        .lock_for_update(sign_in_id)
        .await?
        .filter(|row| row.account_id == account_id && row.tenant_id == tenant_id)
        .ok_or(AccessError::Unauthorized)?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let words = &state.library.settings().server_words;
    if sign_in.ended_at.is_some() || sign_in.end_reason.is_some() {
        return Err(ended_sign_in_error(
            &transaction,
            &sign_in,
            &state.agent_timers,
            words,
            state.clock.as_ref(),
        )
        .await?
        .into());
    }
    if !holds_current_refresh(&sign_in, now) {
        return Err(AccessError::Unauthorized.into());
    }
    if !account_has_active_person(&transaction, sign_in.account_id, sign_in.tenant_id).await? {
        return Err(departed_sponsor(&transaction, &sign_in, "removed", words)
            .await?
            .into());
    }
    let raw = new_refresh_token()?;
    let renewal_token = Secret::from(format!("{RENEWAL_TOKEN_PREFIX}{}", raw.expose()));
    let generation = repo
        .set_renewal_token(&sign_in, sha256_hex(renewal_token.expose()))
        .await?;
    state.database.commit_write(transaction).await?;
    Ok(MintedRenewalToken::builder()
        .renewal_token(renewal_token)
        .sign_in_id(sign_in.id.to_string())
        .generation(generation)
        .build())
}

pub(crate) async fn verify_renewal_bearer(
    state: &AuthState,
    bearer: Option<Secret<String>>,
) -> Result<AgentCaller, RenewalError> {
    let token = bearer.ok_or(AccessError::Unauthorized)?;
    if token
        .expose()
        .strip_prefix(RENEWAL_TOKEN_PREFIX)
        .is_none_or(str::is_empty)
    {
        return Err(AccessError::Unauthorized.into());
    }
    let hash = sha256_hex(token.expose());
    let ctx = AgentVerifyContext::builder()
        .clock(state.clock.as_ref())
        .timers(&state.agent_timers)
        .words(&state.library.settings().server_words)
        .identity(state.identity.as_ref())
        .build();
    Ok(verify_renewal_token(&state.database, &hash, &ctx).await?)
}

pub(crate) async fn renew_claim_with_renewal_token(
    state: &AuthState,
    library_caller: &Caller,
    input: ClaimRenewalInput,
) -> Result<ClaimRenewalOutcome, RenewalError> {
    let session_id = input.session_id.trim();
    if session_id.is_empty() {
        return Err(RenewalError::Validation {
            field: "session_id",
            code: "required",
            detail: agent_only("Must not be empty."),
        });
    }
    validate_agent_session_key(Some(session_id))?;
    let Some(task_uuid) = decode_task_id(&input.task_id) else {
        return Err(RenewalError::Validation {
            field: "task_id",
            code: "invalid",
            detail: agent_only("Send a task ID."),
        });
    };
    lorebay_http::record_write_target(Some(task_uuid));
    let selected = state
        .library
        .select_agent(library_caller, input.agent_id.as_deref(), Some(session_id))
        .await
        .map_err(map_library_error)?;
    lorebay_http::record_write_agent(
        selected
            .agent
            .as_ref()
            .and_then(|agent| Uuid::parse_str(&agent.id).ok()),
    );
    selected.agent()?;
    record_agent_call(&state.library, &selected)
        .await
        .map_err(map_library_error)?;
    let outcome = state
        .library
        .run_retrying_write(async |write| {
            renew_task_claim(
                write,
                &selected,
                TaskTarget {
                    path_space: None,
                    task_id: &input.task_id,
                },
            )
            .await
        })
        .await?;
    Ok(ClaimRenewalOutcome::builder()
        .task_id(outcome.task.task.task_id.expose().to_owned())
        .state(outcome.task.task.state.as_str().to_owned())
        .claim(outcome.task.task.claim)
        .renewed(outcome.renewed)
        .build())
}

fn map_library_error(error: anyhow::Error) -> RenewalError {
    match error.downcast::<CallerError>() {
        Ok(error) => RenewalError::Caller(error),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(error) => RenewalError::Tenant(error),
            Err(error) => match error.downcast::<NamedAgentError>() {
                Ok(error) => RenewalError::NamedAgent(error),
                Err(error) => RenewalError::Internal(error),
            },
        },
    }
}
