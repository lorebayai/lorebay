use std::collections::{BTreeSet, HashMap};
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::result::Result as StdResult;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use axum::http::{Extensions, HeaderMap};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentAdmissionFacts, AgentIdentity, AgentVendorMark, Caller, CallerError,
    CallerPolicy, CallerResolver, DeliveryAgentCheck, FreshAsk, FreshNeed, PersonIdentities,
    PersonSignInLookup, PersonalContextAccess, PersonalContextAgentWriter, PersonalContextVendor,
    RequestAudience, ServerWords, SponsoredAgent, TaskPluginOfferHint, TenantError, VendorStrength,
    VerifiedDeliveryCaller, connect_tool_kind,
};
use lorebay_database::Database;
use lorebay_http::{ListenerKind, TargetNamespace};
use lorebay_messages::{AccountLanguage, Catalogs};
use lorebay_types::{Bases, Clock, HashKey, Parts, Released, Surface, unix_millis};
use sea_orm::sea_query::SelectStatement;
use sea_orm::{DatabaseConnection, DatabaseTransaction};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::caller::{agent_headers, bearer};
use crate::domain::access::{
    AccessError, PersonSignIn, lock_person_authority, lock_person_sign_in,
    read_caller_in_transaction, refresh_caller_in_transaction, request_audience_in_transaction,
    signed_in_agent, signed_in_person, verified_agent_sign_in,
};
use crate::domain::agents::{
    agent_has_live_sign_in, holds_current_refresh, is_live_connection, is_unattended_run,
    sign_in_tool,
};
use crate::domain::caller::load_verified_caller;
use crate::domain::named_agents;
use crate::domain::person_sign_in::LoginError;
use crate::domain::personal_context::personal_context_access_in_transaction;
use crate::domain::plugin_offer::take_codex_offer;
use crate::domain::stored::stored_id;
use crate::domain::{authorization_server_metadata, mcp_resource};
use crate::entity::{agent_sign_in_agent, session};
use crate::fresh_sign_in::{FreshCaller, FreshParts, FreshSignIn, Freshness, freshness};
use crate::notification_reads::{
    LiveAccountStatus, lock_notification_account_in, person_identities_in,
    raise_display_revision_in,
};
use crate::problem::agent_only;
use crate::repository::account_person::{AccountPersonRepository, tenant_roles_select};
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;
use crate::repository::session::SessionRepository;
use crate::telemetry::{AuthFlow, AuthOutcome, caller_error_outcome, record};
use crate::token_verifier::{
    AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD, PASSKEY_METHOD, PERSONAL_TOKEN_METHOD, TokenVerifier,
    Verified, is_own_passkey,
};
use crate::{
    AccountFeature, AccountStore, AgentSignInTimers, AuthState, Identity, OrgTenant, SecondStep,
    Settings, VerifiedCaller,
};

/// Agents' tokens whose audiences include the MCP base may call this surface.
pub const MCP_SURFACE: Surface = Surface("mcp");
/// Tokens whose audiences include the API base may call this surface; browser sessions require the Internal listener.
pub const WEB_API_SURFACE: Surface = Surface("web_api");

/// Marks, as a request extension, a route that a session held at the second step may reach.
#[derive(Clone, Copy, Debug)]
pub struct SecondStepRoute;

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifierParts {
    pub caller_policy: Arc<dyn CallerPolicy>,
    pub released: Released,
    pub org_objectors: Option<crate::OrgObjectorsHook>,
    pub connection: DatabaseConnection,
    pub database: Database,
    pub clock: Arc<dyn Clock>,
    pub identity: Arc<Identity>,
    pub agent_timers: crate::AgentSignInTimers,
    pub server_words: lorebay_core::ServerWords,
}

impl VerifierParts {
    pub(crate) fn from_parts(parts: &Parts) -> Result<Self> {
        Ok(Self::builder()
            .caller_policy(
                parts
                    .get::<Arc<dyn CallerPolicy>>()
                    .context("missing CallerPolicy")?,
            )
            .org_objectors(parts.get::<crate::OrgObjectorsHook>())
            .connection(
                parts
                    .get::<DatabaseConnection>()
                    .context("missing DatabaseConnection")?,
            )
            .database(parts.get::<Database>().context("missing Database")?)
            .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
            .identity(parts.get::<Arc<Identity>>().context("missing Identity")?)
            .agent_timers(
                parts
                    .get::<crate::AgentSignInTimers>()
                    .context("missing AgentSignInTimers")?,
            )
            .released(parts.get::<Released>().context("missing Released")?)
            .server_words(parts.get::<lorebay_core::ServerWords>().unwrap_or_default())
            .build())
    }
}

impl Debug for VerifierParts {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("VerifierParts")
            .field("connection", &self.connection)
            .field("database", &self.database)
            .field("clock", &"<Clock>")
            .field("identity", &self.identity)
            .finish()
    }
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CallerAccess<'a> {
    pub token_verifier: &'a dyn TokenVerifier,
    pub account_store: &'a dyn AccountStore,
    pub bases: &'a Bases,
    pub org_tenant: &'a OrgTenant,
    pub connection: &'a DatabaseConnection,
    pub clock: &'a dyn Clock,
    pub agent_timers: &'a AgentSignInTimers,
    pub server_words: &'a ServerWords,
}

impl Debug for CallerAccess<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("CallerAccess")
            .field("token_verifier", &"<TokenVerifier>")
            .field("bases", &self.bases)
            .field("org_tenant", &self.org_tenant)
            .field("connection", &self.connection)
            .finish()
    }
}

/// Accepts tokens whose audiences include the Web API or MCP base, with browser sessions on Internal and only agent sign-ins on MCP.
/// Requires `Arc<dyn TokenVerifier>`, `Bases`, `DatabaseConnection`, `Arc<dyn Clock>`, `AgentSignInTimers` and `Arc<Identity>` in `Parts`.
/// Fresh sign-in checks also use `Settings`, `Arc<Catalogs>` and the hash key from `Arc<Identity>`.
pub fn caller_resolver(parts: &Parts, surface: Surface) -> Result<Arc<dyn CallerResolver>> {
    ensure!(
        matches!(surface, MCP_SURFACE | WEB_API_SURFACE),
        "unsupported caller surface: {}",
        surface.0
    );
    let identity = parts.get::<Arc<Identity>>().context("missing Identity")?;
    let org_tenant = parts
        .get::<OrgTenant>()
        .unwrap_or_else(|| identity.org_tenant.clone());
    Ok(Arc::new(
        SignInResolver::builder()
            .token_verifier(
                parts
                    .get::<Arc<dyn TokenVerifier>>()
                    .context("missing TokenVerifier")?,
            )
            .account_store(identity.account_store.clone())
            .bases(parts.get::<Bases>().context("missing Bases")?)
            .org_tenant(org_tenant)
            .connection(
                parts
                    .get::<DatabaseConnection>()
                    .context("missing DatabaseConnection")?,
            )
            .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
            .agent_timers(
                parts
                    .get::<AgentSignInTimers>()
                    .context("missing AgentSignInTimers")?,
            )
            .server_words(parts.get::<ServerWords>().unwrap_or_default())
            .limits(identity.settings.clone())
            .cut_label(
                parts
                    .get::<lorebay_core::Settings>()
                    .unwrap_or_default()
                    .texts
                    .cut_label,
            )
            .fresh_settings(
                parts
                    .get::<Settings>()
                    .zip(parts.get::<Arc<Catalogs>>())
                    .map(|(settings, catalogs)| (settings, identity.hash_key(), catalogs)),
            )
            .surface(surface)
            .build(),
    ))
}

pub(crate) fn map_verification_refusal<T>(error: impl Into<LoginError>) -> Result<Option<T>> {
    match error.into() {
        LoginError::AgentSponsorDeparted(sentence) => {
            Err(CallerError::AgentSponsorDeparted(agent_only(sentence)).into())
        }
        LoginError::AgentSignInEnded { reason, sentence } => Err(CallerError::AgentSignInEnded {
            reason,
            sentence: agent_only(sentence),
        }
        .into()),
        LoginError::AccountDeleted => Err(CallerError::AccountDeleted.into()),
        LoginError::AccountStopped => Err(CallerError::AccountStopped.into()),
        LoginError::CliSignInEnded {
            device,
            reason,
            host,
            idle,
        } => Err(CallerError::CliSignInEnded {
            device,
            reason,
            host,
            idle,
        }
        .into()),
        LoginError::SessionEnded => Err(CallerError::SessionEnded.into()),
        LoginError::Tenant(error) => Err(error.into()),
        LoginError::Unauthorized => Ok(None),
        error => Err(error.into()),
    }
}

/// Verifies a Web API bearer token without resolving a tenant caller.
pub async fn verify_web_api_bearer(
    state: &AuthState,
    headers: &HeaderMap,
    extensions: &Extensions,
) -> Result<Option<Verified>> {
    verify_bearer(&web_api_access(state), headers, extensions, WEB_API_SURFACE).await
}

pub(crate) async fn verify_cli_step_bearer(
    state: &AuthState,
    headers: &HeaderMap,
    extensions: &Extensions,
) -> Result<Option<Verified>> {
    let verified =
        verify_for_audience(&web_api_access(state), headers, extensions, WEB_API_SURFACE).await?;
    if let Some(token) = verified.as_ref().and_then(|v| v.token.as_ref()) {
        return Err(CallerError::Refused(token.control()).into());
    }
    if verified
        .as_ref()
        .is_some_and(|token| token.method != CLI_SIGN_IN_METHOD)
    {
        return Err(CallerError::PersonRequired.into());
    }
    Ok(verified)
}

fn web_api_access(state: &AuthState) -> CallerAccess<'_> {
    CallerAccess::builder()
        .token_verifier(state.token_verifier.as_ref())
        .account_store(state.account_store())
        .bases(&state.bases)
        .org_tenant(&state.org_tenant)
        .connection(state.database.connection())
        .clock(state.clock.as_ref())
        .agent_timers(&state.agent_timers)
        .server_words(&state.library.settings().server_words)
        .build()
}

/// Verifies the bearer for the surface: its audiences, and for a browser session the Internal listener and the second step.
pub(crate) async fn verify_bearer(
    access: &CallerAccess<'_>,
    headers: &HeaderMap,
    extensions: &Extensions,
    surface: Surface,
) -> Result<Option<Verified>> {
    let verified = verify_for_audience(access, headers, extensions, surface).await?;
    if extensions.get::<ListenerKind>() == Some(&ListenerKind::Internal) {
        if let Some(token) = &verified
            && surface == WEB_API_SURFACE
            && extensions.get::<SecondStepRoute>().is_none()
        {
            require_second_step(access, headers, token).await?;
        }
        return Ok(verified);
    }
    Ok(verified.filter(is_cli_or_agent_sign_in))
}

// A Host's verifier may name any method, so a CLI or agent sign-in also names its tenant.
fn is_cli_or_agent_sign_in(token: &Verified) -> bool {
    token.tenant.is_some()
        && matches!(
            token.method.as_str(),
            AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD | PERSONAL_TOKEN_METHOD
        )
}

// Every answer but `off`, or `passed` with the pass recorded on the session, holds it.
async fn require_second_step(
    access: &CallerAccess<'_>,
    headers: &HeaderMap,
    token: &Verified,
) -> Result<()> {
    if is_cli_or_agent_sign_in(token)
        || !access
            .account_store
            .capabilities()
            .features
            .contains(&AccountFeature::SecondStep)
    {
        return Ok(());
    }
    // A hosted session always takes the second step, so only the session row can excuse a passkey.
    if token.method == PASSKEY_METHOD
        && recorded_session(access.connection, &token.session)
            .await?
            .is_some_and(|row| is_own_passkey(&row))
    {
        return Ok(());
    }
    let answer = access
        .account_store
        .second_step(bearer(headers).as_ref(), &token.account, &token.session)
        .await?;
    match answer {
        SecondStep::Off => Ok(()),
        SecondStep::Passed if pass_is_recorded(access.connection, &token.session).await? => Ok(()),
        SecondStep::Passed | SecondStep::Required => Err(CallerError::SecondStepRequired.into()),
    }
}

async fn pass_is_recorded(connection: &DatabaseConnection, session: &str) -> Result<bool> {
    let row = recorded_session(connection, session).await?;
    Ok(row.is_some_and(|row| row.second_step_passed_at.is_some()))
}

async fn recorded_session(
    connection: &DatabaseConnection,
    session: &str,
) -> Result<Option<session::Model>> {
    let Ok(id) = Uuid::parse_str(session) else {
        return Ok(None);
    };
    Ok(SessionRepository::builder()
        .connection(connection)
        .build()
        .by_id(id)
        .await?)
}

async fn verify_for_audience(
    access: &CallerAccess<'_>,
    headers: &HeaderMap,
    extensions: &Extensions,
    surface: Surface,
) -> Result<Option<Verified>> {
    let Some(token) = bearer(headers) else {
        return Ok(None);
    };
    let verified = match access.token_verifier.verify(&token).await {
        Ok(Some(verified)) => verified,
        Ok(None) => return Ok(None),
        Err(error) => {
            if let Some(caller_error) = error.downcast_ref::<CallerError>() {
                let hide_on_mcp = surface == MCP_SURFACE
                    && matches!(
                        caller_error,
                        CallerError::CliSignInEnded { .. }
                            | CallerError::SessionEnded
                            | CallerError::TokenExpired { .. }
                            | CallerError::TokenRevoked { .. }
                            | CallerError::TokenStopped { .. }
                            | CallerError::TokenWaiting { .. }
                            | CallerError::TokenHeld { .. }
                            | CallerError::TokensOff
                    );
                let hide_off_internal = matches!(caller_error, CallerError::SessionEnded)
                    && extensions.get::<ListenerKind>() != Some(&ListenerKind::Internal);
                if hide_on_mcp || hide_off_internal {
                    return Ok(None);
                }
            }
            return Err(error);
        }
    };
    let Some(expected_base) = surface_base(surface, access.bases) else {
        return Ok(None);
    };
    if !verified.audiences.iter().any(|aud| aud == &expected_base) {
        return Ok(None);
    }
    Ok(Some(verified))
}

pub(crate) async fn authenticate(
    access: &CallerAccess<'_>,
    headers: &HeaderMap,
    extensions: &Extensions,
    surface: Surface,
) -> Result<Option<VerifiedCaller>> {
    let Some(verified) = verify_bearer(access, headers, extensions, surface).await? else {
        return Ok(None);
    };
    if surface == MCP_SURFACE && verified.method != AGENT_SIGN_IN_METHOD {
        return Ok(None);
    }
    match load_verified_caller(
        access,
        extensions.get::<TargetNamespace>(),
        verified,
        extensions.get::<TaskPluginOfferHint>(),
    )
    .await
    {
        Ok(mut caller) => {
            match &mut caller {
                VerifiedCaller::Agent(agent) => {
                    agent.channel = Some(if surface == MCP_SURFACE {
                        ActorChannel::Mcp
                    } else {
                        ActorChannel::WebApi
                    });
                }
                VerifiedCaller::Person(person) => {
                    person.channel = Some(match person.sign_in {
                        PersonSignIn::Token(_) => ActorChannel::WebApi,
                        PersonSignIn::Cli(_) => ActorChannel::Cli,
                        PersonSignIn::Session(_) => ActorChannel::Web,
                    });
                }
            }
            Ok(Some(caller))
        }
        Err(error) => map_verification_refusal(error),
    }
}

fn surface_base(surface: Surface, bases: &Bases) -> Option<String> {
    if surface == WEB_API_SURFACE {
        Some(authorization_server_metadata(bases).issuer)
    } else if surface == MCP_SURFACE {
        Some(mcp_resource(bases))
    } else {
        None
    }
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInResolver {
    token_verifier: Arc<dyn TokenVerifier>,
    account_store: Arc<dyn AccountStore>,
    bases: Bases,
    org_tenant: OrgTenant,
    connection: DatabaseConnection,
    clock: Arc<dyn Clock>,
    agent_timers: AgentSignInTimers,
    server_words: ServerWords,
    cut_label: usize,
    fresh_settings: Option<(Settings, HashKey, Arc<Catalogs>)>,
    /// The idle limits, from `Identity`.
    limits: Arc<Settings>,
    surface: Surface,
}

impl SignInResolver {
    fn fresh_parts(&self) -> Option<FreshParts<'_>> {
        let (settings, hash_key, catalogs) = self.fresh_settings.as_ref()?;
        Some(FreshParts {
            hash_key,
            window: settings.fresh_sign_in_for,
            cli_code_window: settings.cli_code_sign_in_within,
            limits: &self.limits,
            clock: self.clock.as_ref(),
            catalogs,
            cut_label: self.cut_label,
        })
    }

    async fn resolve_caller(
        &self,
        headers: &HeaderMap,
        extensions: &Extensions,
    ) -> Result<Option<Caller>> {
        let access = CallerAccess::builder()
            .token_verifier(self.token_verifier.as_ref())
            .account_store(self.account_store.as_ref())
            .bases(&self.bases)
            .org_tenant(&self.org_tenant)
            .connection(&self.connection)
            .clock(self.clock.as_ref())
            .agent_timers(&self.agent_timers)
            .server_words(&self.server_words)
            .build();
        let Some(caller) = authenticate(&access, headers, extensions, self.surface).await? else {
            return Ok(None);
        };
        if let VerifiedCaller::Agent(agent) = &caller {
            if let (Ok(tenant_id), Ok(sign_in_id)) = (
                Uuid::parse_str(&agent.tenant_id),
                Uuid::parse_str(&agent.agent_sign_in_id),
            ) {
                lorebay_http::record_write_actor(
                    tenant_id,
                    sign_in_id,
                    None,
                    agent.vendor_code.clone(),
                );
            }
            tracing::debug!(
                account_id = %agent.account_id,
                agent_sign_in_id = %agent.agent_sign_in_id,
                "authenticated agent caller"
            );
        }
        let mut library_caller = caller.library_caller();
        if self.surface == WEB_API_SURFACE && library_caller.is_agent() {
            let (agent, session) = agent_headers(headers)?;
            library_caller = self.select_agent(&library_caller, agent, session).await?;
            lorebay_http::record_write_agent(
                library_caller
                    .agent
                    .as_ref()
                    .and_then(|agent| Uuid::parse_str(&agent.id).ok()),
            );
            library_caller.agent()?;
        }
        Ok(Some(library_caller))
    }
}

impl Debug for SignInResolver {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("SignInResolver")
            .field("token_verifier", &"<TokenVerifier>")
            .field("bases", &self.bases)
            .field("org_tenant", &self.org_tenant)
            .field("connection", &self.connection)
            .field("surface", &self.surface)
            .finish()
    }
}

impl CallerResolver for SignInResolver {
    fn take_task_plugin_offer<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let now = unix_millis(self.clock.now())?;
            Ok(take_codex_offer(transaction, caller, now).await?)
        })
    }

    fn account_language(&self, account: Uuid) -> BoxFuture<'_, Result<AccountLanguage>> {
        Box::pin(async move { Ok(crate::account_language_in(&self.connection, account).await?) })
    }

    fn pending_account_deletion_people_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Uuid>>> {
        Box::pin(async move {
            Ok(AccountPersonRepository {
                connection: transaction,
            }
            .active_members(tenant_id)
            .await?
            .into_iter()
            .filter(|person| person.deleting)
            .map(|person| person.person_id)
            .collect())
        })
    }

    fn lock_display_account_in_transaction<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        account: Uuid,
    ) -> BoxFuture<'a, Result<StdResult<(), CallerError>>> {
        Box::pin(async move {
            match lock_notification_account_in(tx, account).await? {
                LiveAccountStatus::Active { .. } => Ok(Ok(())),
                LiveAccountStatus::Stopped => Ok(Err(CallerError::AccountStopped)),
                LiveAccountStatus::Deleting | LiveAccountStatus::Gone => {
                    Ok(Err(CallerError::AccountDeleted))
                }
            }
        })
    }

    fn raise_display_revision_in_transaction<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        account: Uuid,
    ) -> BoxFuture<'a, Result<Option<i64>>> {
        Box::pin(async move { Ok(raise_display_revision_in(tx, account).await?) })
    }

    fn person_identities_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<PersonIdentities>> {
        Box::pin(async move { Ok(person_identities_in(transaction, tenant_id, ids).await?) })
    }

    fn require_fresh_sign_in_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
        ask: FreshAsk<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let refused = || CallerError::FreshSignInRequired { challenge: None };
            if caller.token.is_some() {
                return Err(refused().into());
            }
            let parts = self.fresh_parts().ok_or_else(refused)?;
            let account_id = caller
                .account_id
                .as_deref()
                .and_then(stored_id)
                .ok_or_else(refused)?;
            let sign_in = match (
                caller.is_agent(),
                caller.person_sign_in_id.as_deref().and_then(stored_id),
            ) {
                (true, _) | (_, None) => FreshSignIn::None,
                (false, Some(id)) if caller.channel == Some(ActorChannel::Cli) => {
                    FreshSignIn::Cli(id)
                }
                (false, Some(id)) if caller.channel.is_none() => {
                    let sessions = SessionRepository::builder().connection(transaction).build();
                    if sessions.by_id(id).await?.is_some() {
                        FreshSignIn::Browser(id)
                    } else {
                        FreshSignIn::Cli(id)
                    }
                }
                (false, Some(id)) => FreshSignIn::Browser(id),
            };
            let caller = FreshCaller {
                account_id,
                sign_in,
            };
            match freshness(
                parts,
                transaction,
                &caller,
                ask,
                matches!(ask.need, FreshNeed::Write(_)),
            )
            .await?
            {
                Freshness::Fresh => Ok(()),
                Freshness::Stale(error) => Err(error.into()),
            }
        })
    }

    fn session_is_fresh_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            if caller.is_agent()
                || caller.token.is_some()
                || caller.channel != Some(ActorChannel::Web)
            {
                return Ok(false);
            }
            let (Some(parts), Some(account_id), Some(session_id)) = (
                self.fresh_parts(),
                caller.account_id.as_deref().and_then(stored_id),
                caller.person_sign_in_id.as_deref().and_then(stored_id),
            ) else {
                return Ok(false);
            };
            FreshCaller {
                account_id,
                sign_in: FreshSignIn::Browser(session_id),
            }
            .browser_session_is_fresh(parts, transaction, false)
            .await
        })
    }

    fn tenant_roles_select(&self, tenant_id: Uuid) -> Option<SelectStatement> {
        Some(tenant_roles_select(tenant_id))
    }

    fn sponsored_agent_counts<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        sponsors: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, u64>>> {
        Box::pin(async move {
            Ok(crate::repository::agent::AgentRepository::builder()
                .connection(transaction)
                .build()
                .sponsored_counts(tenant_id, sponsors)
                .await?)
        })
    }

    fn connected_agent_in_space<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        tenant: &'a str,
        person: &'a str,
        space: &'a str,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let agents = crate::repository::agent::AgentRepository::builder()
                .connection(tx)
                .build()
                .connected_for(
                    tenant.parse()?,
                    person.parse()?,
                    unix_millis(self.clock.now())?,
                )
                .await?;
            // Core owns admission; its public transaction API reads one named agent at a time.
            for agent in agents {
                let agent = agent.id.to_string();
                match lorebay_core::read_agent_admission(tx, None, tenant, &agent, space).await {
                    Ok(admission) if admission.state == "active" => return Ok(true),
                    Ok(_) | Err(lorebay_core::AgentMembershipError::NotFound) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(false)
        })
    }

    fn connected_agents_for_sponsor<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        tenant_id: Uuid,
        sponsor_person_id: Uuid,
        now: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<Vec<(Uuid, String)>>> {
        Box::pin(async move {
            let agents = crate::repository::agent::AgentRepository::builder()
                .connection(tx)
                .build()
                .connected_tools_for(tenant_id, sponsor_person_id, now.timestamp_millis())
                .await?;
            Ok(agents
                .into_iter()
                .map(|agent| (agent.id, agent.name))
                .collect())
        })
    }

    fn agent_has_live_sign_in<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(agent_has_live_sign_in(
            transaction,
            tenant_id,
            agent_id,
            self.clock.now(),
        ))
    }

    fn sponsored_agents<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        tenant_id: Uuid,
        (account_id, sponsor_person_id): (Option<Uuid>, Uuid),
    ) -> BoxFuture<'a, Result<Vec<SponsoredAgent>>> {
        Box::pin(async move {
            let agents = AgentRepository::builder()
                .connection(tx)
                .build()
                .in_sponsor(tenant_id, sponsor_person_id)
                .await?;
            Ok(agents
                .into_iter()
                .filter(|agent| agent.disconnected_at.is_none())
                .filter(|agent| account_id.is_none_or(|id| agent.account_id == id))
                .map(|agent| {
                    SponsoredAgent::builder()
                        .id(agent.id)
                        .name(agent.name)
                        .created_at(agent.created_at.to_utc())
                        .build()
                })
                .collect())
        })
    }

    fn relay_sign_in_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Option<lorebay_core::RelaySignIn>>> {
        Box::pin(async move {
            match verified_agent_sign_in(
                transaction,
                caller,
                self.clock.as_ref(),
                &self.agent_timers,
                &self.server_words,
            )
            .await
            {
                Ok(row) => Ok(Some(lorebay_core::RelaySignIn {
                    posts: row.posts,
                    unattended: is_unattended_run(&row),
                    tool_name: row.tool_name,
                    tool_version: row.software_version,
                    vendor: lorebay_core::RelayVendor {
                        code: row.vendor_code,
                        name: row.vendor_name,
                        strength: row.vendor_strength,
                    },
                })),
                Err(error) => match error.downcast::<AccessError>() {
                    Ok(error) => map_verification_refusal(error),
                    Err(error) => Err(error),
                },
            }
        })
    }

    fn signed_in_agent_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        sign_in: Uuid,
        agent: Uuid,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            match signed_in_agent(
                transaction,
                (tenant_id, sign_in, agent),
                self.clock.as_ref(),
                &self.agent_timers,
                &self.server_words,
            )
            .await
            {
                Ok(caller) => Ok(Some(caller)),
                Err(error) => match error.downcast::<AccessError>() {
                    Ok(error) => map_verification_refusal(error),
                    Err(error) => Err(error),
                },
            }
        })
    }

    fn signed_in_person_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            match signed_in_person(transaction, lookup, self.clock.as_ref(), &self.limits).await {
                Ok(caller) => Ok(caller),
                Err(error) => map_verification_refusal(error),
            }
        })
    }

    fn lock_person_authority_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            match lock_person_authority(transaction, lookup).await {
                Ok(caller) => Ok(caller),
                Err(error) => map_verification_refusal(error),
            }
        })
    }

    fn lock_person_sign_in_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        account_id: Uuid,
        lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, Result<Option<Option<String>>>> {
        Box::pin(async move {
            match lock_person_sign_in(
                transaction,
                account_id,
                lookup,
                self.clock.as_ref(),
                &self.limits,
            )
            .await
            {
                Ok(device) => Ok(device),
                Err(error) => map_verification_refusal(error),
            }
        })
    }

    fn request_audience_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<RequestAudience>> {
        Box::pin(async move {
            match request_audience_in_transaction(
                transaction,
                caller,
                self.clock.as_ref(),
                &self.agent_timers,
                &self.server_words,
            )
            .await
            {
                Ok(audience) => Ok(audience),
                Err(error) => match error.downcast::<AccessError>() {
                    Ok(error) => map_verification_refusal::<RequestAudience>(error)?
                        .ok_or_else(|| CallerError::AgentNotFound.into()),
                    Err(error) => Err(error),
                },
            }
        })
    }
    fn personal_context_access_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<PersonalContextAccess>> {
        Box::pin(async move {
            Ok(personal_context_access_in_transaction(
                transaction,
                caller,
                &self.limits,
                self.clock.as_ref(),
            )
            .await?)
        })
    }
    fn agent_writer_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<PersonalContextAgentWriter>>> {
        Box::pin(async move {
            let agents = crate::repository::agent::AgentRepository::builder()
                .connection(transaction)
                .build()
                .by_ids(tenant_id, &[agent_id])
                .await?;
            Ok(agents.into_iter().next().map(|agent| {
                PersonalContextAgentWriter::builder()
                    .name(agent.name)
                    .sponsor_id(agent.sponsor_person_id.to_string())
                    .vendor(
                        PersonalContextVendor::builder()
                            .code(agent.vendor_code)
                            .name(agent.vendor_name)
                            .build(),
                    )
                    .build()
            }))
        })
    }
    fn agent_vendor_marks_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        agent_ids: &'a [Uuid],
        now: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AgentVendorMark>>> {
        Box::pin(
            async move { load_agent_vendor_marks(transaction, tenant_id, agent_ids, now).await },
        )
    }
    fn agent_admission_facts_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        tenant_id: Uuid,
        agent_ids: &'a [Uuid],
        sign_in_id: Option<Uuid>,
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AgentAdmissionFacts>>> {
        Box::pin(async move {
            let now_ms = unix_millis(self.clock.now())?;
            load_agent_admission_facts(transaction, tenant_id, agent_ids, sign_in_id, now_ms).await
        })
    }
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            let result = self.resolve_caller(headers, extensions).await;
            match &result {
                Ok(Some(_)) => record(AuthFlow::CallerAuth, AuthOutcome::Ok, None),
                Ok(None) if bearer(headers).is_some() => {
                    record(AuthFlow::CallerAuth, AuthOutcome::InvalidCredentials, None);
                }
                Ok(None) => {}
                Err(error) => {
                    let caller_error = error.downcast_ref::<CallerError>().or_else(|| {
                        error
                            .downcast_ref::<TenantError>()
                            .and_then(|tenant| match tenant {
                                TenantError::Caller(caller) => Some(caller),
                                _ => None,
                            })
                    });
                    if let Some(outcome) = caller_error.and_then(caller_error_outcome) {
                        record(AuthFlow::CallerAuth, outcome, None);
                    }
                }
            }
            result
        })
    }
    fn read_caller_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            map_transaction_caller(read_caller_in_transaction(transaction, caller).await)
        })
    }
    fn refresh_caller_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            let refreshed =
                map_transaction_caller(refresh_caller_in_transaction(transaction, caller).await)?;
            // A disconnect takes the sponsor's link, so one that committed first shows here.
            if refreshed.is_some() {
                named_agents::refuse_disconnected_agent(transaction, caller)
                    .await
                    .map_err(map_receipt_error)?;
            }
            Ok(refreshed)
        })
    }
    fn verify_delivery_caller_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
        session: Option<&'a str>,
        selection: DeliveryAgentCheck<'a>,
    ) -> BoxFuture<'a, Result<VerifiedDeliveryCaller>> {
        Box::pin(async move {
            let context = named_agents::SignInLockContext::builder()
                .agent_timers(&self.agent_timers)
                .server_words(&self.server_words)
                .clock(self.clock.as_ref())
                .build();
            named_agents::verify_delivery_caller_in_transaction(
                context,
                transaction,
                caller,
                session,
                selection,
            )
            .await
            .map_err(map_receipt_error)
        })
    }
    fn verify_delivery_agent_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
        session: Option<&'a str>,
        selection: DeliveryAgentCheck<'a>,
    ) -> BoxFuture<'a, Result<AgentIdentity>> {
        Box::pin(async move {
            named_agents::verify_delivery_agent(transaction, caller, session, selection)
                .await
                .map_err(map_receipt_error)
        })
    }
    fn select_agent<'a>(
        &'a self,
        caller: &'a Caller,
        agent: Option<&'a str>,
        session: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Caller>> {
        Box::pin(async move {
            let id = caller
                .agent_sign_in_id
                .as_deref()
                .ok_or(CallerError::AgentRequired)?;
            let mut selected = caller.clone();
            selected.agent = named_agents::selected_agent(
                &self.connection,
                &caller.tenant_id,
                id,
                agent,
                session,
            )
            .await
            .map_err(|error| match error {
                crate::NamedAgentError::NotFound => anyhow::Error::from(CallerError::AgentNotFound),
                crate::NamedAgentError::InvalidSession => CallerError::InvalidSession.into(),
                crate::NamedAgentError::Caller(error) => error.into(),
                error => error.into(),
            })?;
            selected.agent_session_key = session.map(str::to_owned);
            Ok(selected)
        })
    }
}

fn map_receipt_error(error: named_agents::NamedAgentError) -> anyhow::Error {
    match error {
        named_agents::NamedAgentError::NotFound => CallerError::AgentNotFound.into(),
        named_agents::NamedAgentError::InvalidSession => CallerError::InvalidSession.into(),
        named_agents::NamedAgentError::Caller(error) => error.into(),
        error => error.into(),
    }
}

fn map_transaction_caller(
    result: StdResult<Option<Caller>, AccessError>,
) -> Result<Option<Caller>> {
    match result {
        Ok(caller) => Ok(caller),
        Err(AccessError::AccountDeleted) => Err(CallerError::AccountDeleted.into()),
        Err(AccessError::AccountStopped) => Err(CallerError::AccountStopped.into()),
        Err(AccessError::Tenant(error)) => Err(error.into()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn load_agent_vendor_marks(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    agent_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, AgentVendorMark>> {
    use crate::repository::agent::AgentRepository;

    if agent_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let agents = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant_id, agent_ids)
        .await?;
    let strengths = weakest_live_strengths(transaction, tenant_id, agent_ids, now).await?;
    Ok(agents
        .into_iter()
        .map(|agent| {
            (
                agent.id,
                AgentVendorMark::builder()
                    .vendor_name(agent.vendor_name)
                    .vendor_code(agent.vendor_code)
                    .strength(strengths.get(&agent.id).copied())
                    .sponsor_id(agent.sponsor_person_id)
                    .build(),
            )
        })
        .collect())
}

async fn weakest_live_strengths(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    agent_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, VendorStrength>> {
    use crate::repository::{
        agent_sign_in::AgentSignInRepository, agent_sign_in_agent::AgentSignInAgentRepository,
    };

    let links: Vec<_> = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant_id, agent_ids)
        .await?
        .into_iter()
        .filter(|link| link.ended_at.is_none())
        .collect();
    let sign_in_ids: Vec<Uuid> = links.iter().map(|link| link.agent_sign_in_id).collect();
    let now_ms = now.timestamp_millis();
    let live_strengths: HashMap<Uuid, (u8, VendorStrength)> = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant_id, &sign_in_ids)
        .await?
        .into_iter()
        .filter(|(row, _)| row.ended_at.is_none() && holds_current_refresh(row, now_ms))
        .filter_map(|(row, _)| {
            parse_vendor_strength(&row.vendor_strength).map(|ranked| (row.id, ranked))
        })
        .collect();
    let mut weakest: HashMap<Uuid, (u8, VendorStrength)> = HashMap::new();
    for link in links {
        let Some(&(rank, strength)) = live_strengths.get(&link.agent_sign_in_id) else {
            continue;
        };
        weakest
            .entry(link.agent_id)
            .and_modify(|existing| {
                if rank < existing.0 {
                    *existing = (rank, strength);
                }
            })
            .or_insert((rank, strength));
    }
    Ok(weakest
        .into_iter()
        .map(|(agent_id, (_, strength))| (agent_id, strength))
        .collect())
}

async fn load_agent_admission_facts(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    agent_ids: &[Uuid],
    sign_in_id: Option<Uuid>,
    now_ms: i64,
) -> Result<HashMap<Uuid, AgentAdmissionFacts>> {
    if agent_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let unique_agents: Vec<Uuid> = agent_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let agents = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant_id, &unique_agents)
        .await?;
    let tools_by_agent = match sign_in_id {
        Some(sid) => {
            let tool = AgentSignInRepository::builder()
                .connection(transaction)
                .build()
                .by_ids_with_client(tenant_id, &[sid])
                .await?
                .into_iter()
                .next()
                .and_then(|(row, _)| sign_in_tool(&row));
            unique_agents
                .iter()
                .filter_map(|&id| tool.map(|name| (id, name)))
                .collect()
        }
        None => admission_tools_for_agents(transaction, tenant_id, &unique_agents, now_ms).await?,
    };
    Ok(agents
        .into_iter()
        .map(|agent| {
            let tool = tools_by_agent.get(&agent.id).copied();
            (
                agent.id,
                AgentAdmissionFacts::builder()
                    .tool_code(tool.map(str::to_owned))
                    .tool_kind(tool.map(|code| connect_tool_kind(code).to_owned()))
                    .vendor_code(agent.vendor_code)
                    .sponsor_id(agent.sponsor_person_id)
                    .build(),
            )
        })
        .collect())
}

async fn admission_tools_for_agents(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    agent_ids: &[Uuid],
    now_ms: i64,
) -> Result<HashMap<Uuid, &'static str>> {
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant_id, agent_ids)
        .await?;
    let sign_in_ids: Vec<Uuid> = links
        .iter()
        .map(|link| link.agent_sign_in_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if sign_in_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let sign_ins: HashMap<Uuid, (bool, &'static str)> = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant_id, &sign_in_ids)
        .await?
        .into_iter()
        .filter_map(|(row, _)| {
            Some((
                row.id,
                (is_live_connection(&row, now_ms), sign_in_tool(&row)?),
            ))
        })
        .collect();
    Ok(pick_admission_tools(&links, &sign_ins))
}

fn pick_admission_tools(
    links: &[agent_sign_in_agent::Model],
    sign_ins: &HashMap<Uuid, (bool, &'static str)>,
) -> HashMap<Uuid, &'static str> {
    let mut live = HashMap::new();
    let mut latest = HashMap::new();
    for link in links {
        let Some(&(sign_in_live, tool)) = sign_ins.get(&link.agent_sign_in_id) else {
            continue;
        };
        if link.ended_at.is_none() && sign_in_live {
            let key = (link.confirmed_at, link.id);
            live.entry(link.agent_id)
                .and_modify(|cur: &mut (_, _)| {
                    if key < cur.0 {
                        *cur = (key, tool);
                    }
                })
                .or_insert((key, tool));
        }
        let key = (link.created_at, link.id);
        latest
            .entry(link.agent_id)
            .and_modify(|cur: &mut (_, _)| {
                if key > cur.0 {
                    *cur = (key, tool);
                }
            })
            .or_insert((key, tool));
    }
    let mut chosen: HashMap<Uuid, &'static str> = latest
        .into_iter()
        .map(|(id, (_, tool))| (id, tool))
        .collect();
    chosen.extend(live.into_iter().map(|(id, (_, tool))| (id, tool)));
    chosen
}

fn parse_vendor_strength(value: &str) -> Option<(u8, VendorStrength)> {
    match value {
        "self_described" => Some((0, VendorStrength::SelfDescribed)),
        "declared" => Some((1, VendorStrength::Declared)),
        "verified" => Some((2, VendorStrength::Verified)),
        _ => None,
    }
}
