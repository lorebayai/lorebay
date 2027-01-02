use std::cmp::Ordering;
use std::slice::from_ref;
use std::time::Duration;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    ActorChannel, AgentIdentity, Caller, CallerError, OrgRole, Person, PersonSignInLookup,
    RequestAudience, ServerWords, SpaceRole, Tenant, TenantError, TenantKind,
    lock_tenant_for_write, namespace_name, person_by_id, person_matches_identity,
    require_live_tenant, tenants_by_id,
};
use lorebay_messages::{Value, message};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr};
use thiserror::Error;
use tracing::warn;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::{refuse_deleted_account, refuse_inactive_account};
use super::agent_ending::{ORG_DELETED_SENTENCE, sign_in_ended_sentence};
use super::agents::holds_current_refresh;
use super::caller::VerifiedCaller;
use super::named_agents::{NamedAgentError, identity, live_agent_in_connection};
use super::person_sign_in::{Identity, cli_sign_in_is_live};
use super::personal_context::is_personal_tool;
use super::session::session_is_live;
use super::token::{Claims, TokenKind};
use crate::Settings;
use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::{account_person, agent, agent_sign_in};
use crate::messages;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::session::SessionRepository;
use crate::repository::{account::AccountRepository, account_person::AccountPersonRepository};
use crate::{AgentSignInTimers, QualifyingSignIn};

#[derive(Debug, Error)]
pub(crate) enum AccessError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error("{sentence}")]
    AgentEnded { reason: String, sentence: String },
    #[error("{0}")]
    AgentSponsorDeparted(String),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCaller {
    pub tenant_id: String,
    pub account_id: String,
    /// The account's linked person in this tenant.
    pub person_id: String,
    /// Personal for the account-owned namespace, Org otherwise.
    pub tenant_kind: TenantKind,
    pub org_role: Option<OrgRole>,
    pub agent_sign_in_id: String,
    #[builder(default = None)]
    pub vendor_code: Option<String>,
    pub agent: Option<AgentIdentity>,
    /// The Session the call names, when its transport takes one.
    #[builder(default = None)]
    pub session: Option<String>,
    #[builder(default = None)]
    pub channel: Option<lorebay_core::ActorChannel>,
}

/// The sign-in a person caller's token came from, by its ID.
#[derive(Clone, Debug)]
pub enum PersonSignIn {
    Cli(String),
    Session(String),
    Token(lorebay_core::TokenIdentity),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonCaller {
    #[builder(default = None)]
    pub expires_at: Option<DateTime<Utc>>,
    /// The browser session's recorded qualifying sign-in.
    #[builder(default = None)]
    pub qualifying_sign_in: Option<QualifyingSignIn>,
    #[builder(default = None)]
    pub sign_in_device: Option<String>,
    pub tenant_id: String,
    pub account_id: String,
    /// The account's linked person in this tenant.
    pub person_id: String,
    /// Personal for the account-owned namespace, Org otherwise.
    pub tenant_kind: TenantKind,
    pub org_role: Option<OrgRole>,
    pub sign_in: PersonSignIn,
    #[builder(default = None)]
    pub channel: Option<lorebay_core::ActorChannel>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ActiveNamespace {
    pub tenant: Tenant,
    pub kind: TenantKind,
    pub org_role: Option<OrgRole>,
    pub person_id: String,
    pub joined_at: DateTime<FixedOffset>,
    pub reads_only: bool,
}

#[derive(Clone, Copy, TypedBuilder)]
pub(crate) struct AgentVerifyContext<'a> {
    pub clock: &'a dyn Clock,
    pub timers: &'a AgentSignInTimers,
    pub words: &'a ServerWords,
    pub identity: &'a Identity,
}

/// Whether the person's Space-role cap leaves their tools nothing to do but read.
pub(crate) fn reads_only(person: &Person) -> bool {
    person
        .space_role_cap
        .as_ref()
        .is_some_and(|cap| cap.role == SpaceRole::Viewer)
}

pub(crate) async fn active_account_namespaces(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Vec<ActiveNamespace>, AccessError> {
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    refuse_inactive_account(transaction, account_id).await?;
    let links = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_account(account_id)
        .await?;
    let tenant_ids: Vec<_> = links
        .iter()
        .map(|link| link.tenant_id.to_string())
        .collect();
    let mut tenants = tenants_by_id(transaction, &tenant_ids).await?;
    let mut namespaces = Vec::with_capacity(links.len());
    // Core has no cross-tenant batch person read; each link is checked in its tenant.
    for link in links {
        let Some(tenant) = tenants.remove(&link.tenant_id.to_string()) else {
            continue;
        };
        if let Some(namespace) =
            active_namespace(transaction, account.namespace_tenant_id, link, tenant).await?
        {
            namespaces.push(namespace);
        }
    }
    namespaces.sort_by(|left, right| {
        (
            left.kind != TenantKind::Personal,
            left.joined_at,
            &left.tenant.id,
        )
            .cmp(&(
                right.kind != TenantKind::Personal,
                right.joined_at,
                &right.tenant.id,
            ))
    });
    Ok(namespaces)
}

async fn active_namespace(
    transaction: &DatabaseTransaction,
    personal_tenant_id: Uuid,
    link: account_person::Model,
    tenant: Tenant,
) -> Result<Option<ActiveNamespace>, AccessError> {
    let Some(person) = person_by_id(transaction, &tenant.id, &link.person_id.to_string())
        .await?
        .filter(|person| person.removed_at.is_none())
    else {
        return Ok(None);
    };
    let kind = if link.tenant_id == personal_tenant_id {
        TenantKind::Personal
    } else {
        TenantKind::Org
    };
    let org_role = if kind == TenantKind::Org {
        Some(
            link.role
                .as_deref()
                .and_then(OrgRole::parse)
                .ok_or_else(|| anyhow::anyhow!("missing or invalid org role"))?,
        )
    } else {
        None
    };
    let reads_only = reads_only(&person);
    Ok(Some(
        ActiveNamespace::builder()
            .reads_only(reads_only)
            .tenant(tenant)
            .kind(kind)
            .org_role(org_role)
            .person_id(person.id)
            .joined_at(stored_time(person.created_at)?)
            .build(),
    ))
}

pub(crate) async fn verify_agent(
    database: &lorebay_database::Database,
    claims: Claims,
    ctx: &AgentVerifyContext<'_>,
) -> Result<AgentCaller, AccessError> {
    let (account_id, sign_in_id) = agent_token_ids(&claims)?;
    let snapshot = lorebay_database::begin_read(database.connection()).await?;
    let Some(sign_in) = AgentSignInRepository::builder()
        .connection(&snapshot)
        .build()
        .read_by_id(sign_in_id)
        .await?
    else {
        let tenant = claims.tenant_id.as_deref();
        let refusal = missing_sign_in_error(&snapshot, account_id, tenant, ctx.timers, ctx.clock);
        return Err(refusal.await?);
    };
    if sign_in.account_id != account_id {
        return Err(AccessError::Unauthorized);
    }
    accept_agent_sign_in(database, snapshot, sign_in, ctx).await
}

pub(crate) async fn verify_renewal_token(
    database: &lorebay_database::Database,
    hash: &str,
    ctx: &AgentVerifyContext<'_>,
) -> Result<AgentCaller, AccessError> {
    let snapshot = lorebay_database::begin_read(database.connection()).await?;
    let sign_in = AgentSignInRepository::builder()
        .connection(&snapshot)
        .build()
        .read_by_renewal_hash(hash)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let mut caller = accept_agent_sign_in(database, snapshot, sign_in, ctx).await?;
    caller.channel = Some(lorebay_core::ActorChannel::WebApi);
    Ok(caller)
}

/// Checks `sign_in` in the snapshot that found it, taking no lock, then saves its use apart.
async fn accept_agent_sign_in(
    database: &lorebay_database::Database,
    snapshot: DatabaseTransaction,
    sign_in: agent_sign_in::Model,
    ctx: &AgentVerifyContext<'_>,
) -> Result<AgentCaller, AccessError> {
    if sign_in.end_reason.is_none()
        && !account_has_active_person(&snapshot, sign_in.account_id, sign_in.tenant_id).await?
    {
        return Err(departed_sponsor(&snapshot, &sign_in, "removed", ctx.words).await?);
    }
    refuse_deleted_account(&snapshot, sign_in.account_id).await?;
    if !matches!(sign_in.end_reason.as_deref(), Some("removed" | "left")) {
        refuse_inactive_account(&snapshot, sign_in.account_id).await?;
    }
    let tenant_id = sign_in.tenant_id.to_string();
    require_live_tenant(&snapshot, &tenant_id).await?;
    let now = unix_millis(ctx.clock.now()).map_err(anyhow::Error::from)?;
    if sign_in.ended_at.is_some() || sign_in.end_reason.is_some() {
        return Err(
            ended_sign_in_error(&snapshot, &sign_in, ctx.timers, ctx.words, ctx.clock).await?,
        );
    }
    if !holds_current_refresh(&sign_in, now) {
        return Err(AccessError::Unauthorized);
    }
    let kind = tenant_kind(&snapshot, &tenant_id).await?;
    let (person, org_role) = linked_caller_person(&snapshot, sign_in.account_id, &tenant_id, kind)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    snapshot.commit().await?;
    let every = use_saved_every(ctx)?;
    if use_is_due(&sign_in, now, every) {
        save_use(database, async |write| {
            record_use(write, sign_in.id, (now, every), ctx.timers).await
        })
        .await;
    }
    Ok(AgentCaller::builder()
        .tenant_id(tenant_id)
        .account_id(sign_in.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .org_role(org_role)
        .agent_sign_in_id(sign_in.id.to_string())
        .vendor_code(sign_in.vendor_code.clone())
        .agent(None)
        .build())
}

/// Milliseconds between saves: the setting, but at most half of each inactivity limit.
fn use_saved_every(ctx: &AgentVerifyContext<'_>) -> anyhow::Result<i64> {
    let every = ctx
        .identity
        .settings
        .agent_use_saved_every
        .min(ctx.timers.unused / 2)
        .min(ctx.timers.disconnect / 2);
    Ok(i64::try_from(every.as_millis())?)
}

fn use_is_due(sign_in: &agent_sign_in::Model, now: i64, every: i64) -> bool {
    sign_in.first_used_at.is_none()
        || sign_in.unused_notified_at.is_some()
        || sign_in
            .last_used_at
            .is_none_or(|used| wire_time(used) <= now - every)
}

async fn record_use(
    write: &DatabaseTransaction,
    id: Uuid,
    (now, every): (i64, i64),
    timers: &AgentSignInTimers,
) -> anyhow::Result<()> {
    let sign_ins = AgentSignInRepository::builder().connection(write).build();
    // An ending or another call may hold the row; this call then saves nothing.
    let Some(row) = sign_ins
        .lock_unless_held(id)
        .await?
        .filter(|row| use_is_due(row, now, every))
    else {
        return Ok(());
    };
    sign_ins.touch(&row, now, timers.deadline(now)?).await?;
    Ok(())
}

fn agent_token_ids(claims: &Claims) -> Result<(Uuid, Uuid), AccessError> {
    if claims.kind != TokenKind::AgentSignIn {
        return Err(AccessError::Unauthorized);
    }
    let account_id = stored_id(&claims.sub).ok_or(AccessError::Unauthorized)?;
    let sign_in_id = stored_id(&claims.sid).ok_or(AccessError::Unauthorized)?;
    Ok((account_id, sign_in_id))
}

/// Saves a sign-in's last use in a write of its own; the call has passed, so a failure only warns.
pub(crate) async fn save_use(
    database: &lorebay_database::Database,
    save: impl AsyncFnOnce(&DatabaseTransaction) -> anyhow::Result<()>,
) {
    // Only the database bounds the write: dropping it midway can pool a connection still in use.
    let write = async {
        let transaction = database.begin_write().await?;
        save(&transaction).await?;
        anyhow::Ok(database.commit_write(transaction).await?)
    };
    if let Err(error) = write.await {
        warn!(error = %format_args!("{error:#}"), "could not save a sign-in's last use");
    }
}

pub(super) async fn lock_account_link(
    transaction: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
) -> Result<Option<account_person::Model>, AccessError> {
    lock_account_link_checked(transaction, account, tenant, false).await
}

pub(super) async fn lock_account_link_deletion_only(
    transaction: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
) -> Result<Option<account_person::Model>, AccessError> {
    lock_account_link_checked(transaction, account, tenant, true).await
}

async fn lock_account_link_checked(
    transaction: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
    deletion_only: bool,
) -> Result<Option<account_person::Model>, AccessError> {
    if AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(account)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    if deletion_only {
        refuse_deleted_account(transaction, account).await?;
    } else {
        refuse_inactive_account(transaction, account).await?;
    }
    lock_tenant_for_write(transaction, tenant).await?;
    Ok(AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(account, require_stored_id(tenant)?)
        .await?)
}

/// Locks actor and target account/tenant/account_person rows in `people_admin` order.
pub(super) async fn lock_sponsored_control_links(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    actor: (Uuid, Uuid),
    target: (Uuid, Uuid),
    tenant_lock: AgentTenantLock,
) -> Result<(Option<account_person::Model>, Option<account_person::Model>), AccessError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    match target.0.cmp(&actor.0) {
        Ordering::Less => {
            accounts.lock_key_share(target.0).await?;
            accounts.lock_key_share(actor.0).await?;
        }
        Ordering::Greater => {
            accounts.lock_key_share(actor.0).await?;
            accounts.lock_key_share(target.0).await?;
        }
        Ordering::Equal => {
            accounts.lock_key_share(actor.0).await?;
        }
    }
    refuse_inactive_account(transaction, actor.0).await?;
    match tenant_lock {
        AgentTenantLock::Write => {
            lock_tenant_for_write(transaction, &tenant_id.to_string()).await?
        }
        AgentTenantLock::PersonChange => {
            lorebay_core::lock_tenant_for_person_change(transaction, &tenant_id.to_string())
                .await?;
        }
    }
    let links = AccountPersonRepository::builder()
        .connection(transaction)
        .build();
    Ok(if target.0 == actor.0 {
        let row = links.lock_no_key_update(target.0, tenant_id).await?;
        (row.clone(), row)
    } else if actor.1 < target.1 {
        let actor_link = links.lock_share(actor.0, tenant_id).await?;
        let target_link = links.lock_no_key_update(target.0, tenant_id).await?;
        (actor_link, target_link)
    } else {
        let target_link = links.lock_no_key_update(target.0, tenant_id).await?;
        let actor_link = links.lock_share(actor.0, tenant_id).await?;
        (actor_link, target_link)
    })
}

/// Reads trusted sign-in audience after validating the current named-agent link.
pub(crate) async fn request_audience_in_transaction(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    clock: &dyn Clock,
    timers: &AgentSignInTimers,
    words: &ServerWords,
) -> anyhow::Result<RequestAudience> {
    if !caller.is_agent() {
        return Ok(RequestAudience::Direct);
    }
    let row = verified_agent_sign_in(transaction, caller, clock, timers, words).await?;
    // Nobody reads an unattended run's answers alone, so it is told what a posting tool is.
    Ok(if !is_personal_tool(&row) {
        RequestAudience::SharedChannel
    } else {
        RequestAudience::Direct
    })
}

pub(crate) async fn verified_agent_sign_in(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    clock: &dyn Clock,
    timers: &AgentSignInTimers,
    words: &ServerWords,
) -> anyhow::Result<agent_sign_in::Model> {
    let id = caller
        .agent_sign_in_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(AccessError::Unauthorized)?;
    let row = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(id)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    live_sign_in_agent(transaction, caller, &row, (clock, timers, words)).await?;
    Ok(row)
}

/// The agent `caller` names under its sign-in `row`, refused once either can't act.
async fn live_sign_in_agent(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    row: &agent_sign_in::Model,
    (clock, timers, words): (&dyn Clock, &AgentSignInTimers, &ServerWords),
) -> anyhow::Result<agent::Model> {
    if row.tenant_id.to_string() != caller.tenant_id
        || row.sponsor_person_id.to_string() != caller.person_id
        || caller.account_id.as_deref() != Some(row.account_id.to_string().as_str())
    {
        return Err(AccessError::Unauthorized.into());
    }
    refuse_deleted_account(transaction, row.account_id).await?;
    if !matches!(row.end_reason.as_deref(), Some("removed" | "left")) {
        refuse_inactive_account(transaction, row.account_id).await?;
    }
    if row.ended_at.is_some() || row.end_reason.is_some() {
        return Err(ended_sign_in_error(transaction, row, timers, words, clock)
            .await?
            .into());
    }
    if !holds_current_refresh(row, unix_millis(clock.now()).map_err(anyhow::Error::from)?) {
        return Err(AccessError::Unauthorized.into());
    }
    let agent = live_agent_in_connection(
        transaction,
        row.tenant_id,
        row.id,
        require_stored_id(caller.agent()?)?,
    )
    .await
    .map_err(|error| match error {
        NamedAgentError::Caller(error) => anyhow::Error::from(error),
        NamedAgentError::NotFound => CallerError::AgentNotFound.into(),
        error => error.into(),
    })?;
    if agent.account_id != row.account_id || agent.sponsor_person_id != row.sponsor_person_id {
        return Err(CallerError::AgentNotFound.into());
    }
    Ok(agent)
}

/// The caller `agent` is under its sign-in `sign_in`, checked as that sign-in's own token is.
pub(crate) async fn signed_in_agent(
    transaction: &DatabaseTransaction,
    (tenant_id, sign_in, agent): (Uuid, Uuid, Uuid),
    clock: &dyn Clock,
    timers: &AgentSignInTimers,
    words: &ServerWords,
) -> anyhow::Result<Caller> {
    let row = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(sign_in)
        .await?
        .filter(|row| row.tenant_id == tenant_id)
        .ok_or(AccessError::Unauthorized)?;
    refuse_inactive_account(transaction, row.account_id).await?;
    let tenant = tenant_id.to_string();
    let kind = tenant_kind(transaction, &tenant).await?;
    let (person, org_role) = linked_caller_person(transaction, row.account_id, &tenant, kind)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let agent_caller = AgentCaller::builder()
        .tenant_id(tenant)
        .account_id(row.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .org_role(org_role)
        .agent_sign_in_id(sign_in.to_string())
        .vendor_code(row.vendor_code.clone())
        .agent(Some(AgentIdentity {
            id: agent.to_string(),
            name: String::new(),
        }))
        .build();
    let mut caller = VerifiedCaller::Agent(agent_caller).library_caller();
    let named = live_sign_in_agent(transaction, &caller, &row, (clock, timers, words)).await?;
    caller.agent = Some(identity(&named));
    Ok(caller)
}

/// Reads the person caller under `lookup` without locking rows, for pre-settlement reconstruction.
pub(crate) async fn signed_in_person(
    transaction: &DatabaseTransaction,
    lookup: PersonSignInLookup,
    clock: &dyn Clock,
    limits: &Settings,
) -> Result<Option<Caller>, AccessError> {
    let Some((account_id, mut caller)) = person_authority(transaction, lookup, false).await? else {
        return Ok(None);
    };
    let Some((sign_in, device)) =
        person_sign_in_state(transaction, account_id, lookup, (clock, limits), false).await?
    else {
        return Ok(None);
    };
    let mut person_caller = match sign_in {
        PersonSignIn::Session(id) => PersonCaller::builder()
            .tenant_id(caller.tenant_id)
            .account_id(account_id.to_string())
            .person_id(caller.person_id)
            .tenant_kind(caller.tenant_kind)
            .org_role(caller.org_role)
            .sign_in(PersonSignIn::Session(id))
            .channel(lookup.channel)
            .build(),
        PersonSignIn::Cli(id) => PersonCaller::builder()
            .tenant_id(caller.tenant_id)
            .account_id(account_id.to_string())
            .person_id(caller.person_id)
            .tenant_kind(caller.tenant_kind)
            .org_role(caller.org_role)
            .sign_in(PersonSignIn::Cli(id))
            .sign_in_device(device)
            .channel(lookup.channel)
            .build(),
        PersonSignIn::Token(_) => return Ok(None),
    };
    person_caller.channel = lookup.channel;
    caller = VerifiedCaller::Person(person_caller).library_caller();
    caller.channel = lookup.channel;
    Ok(Some(caller))
}

/// Locks and validates the person's account, tenant, and link in global lock order before Host Entitlements.
pub(crate) async fn lock_person_authority(
    transaction: &DatabaseTransaction,
    lookup: PersonSignInLookup,
) -> Result<Option<Caller>, AccessError> {
    Ok(person_authority(transaction, lookup, true)
        .await?
        .map(|(_, caller)| caller))
}

/// Locks and validates the person's browser session or CLI sign-in after Host Entitlements.
pub(crate) async fn lock_person_sign_in(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    lookup: PersonSignInLookup,
    clock: &dyn Clock,
    limits: &Settings,
) -> Result<Option<Option<String>>, AccessError> {
    Ok(
        person_sign_in_state(transaction, account_id, lookup, (clock, limits), true)
            .await?
            .map(|(_, device)| device),
    )
}

async fn person_authority(
    transaction: &DatabaseTransaction,
    lookup: PersonSignInLookup,
    locked: bool,
) -> Result<Option<(Uuid, Caller)>, AccessError> {
    if matches!(
        lookup.channel,
        Some(ActorChannel::WebApi | ActorChannel::Mcp)
    ) {
        return Ok(None);
    }
    let Some(initial) = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_person(lookup.tenant_id, lookup.person)
        .await?
    else {
        return Ok(None);
    };
    let account_id = initial.account_id;
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = if locked {
        accounts.lock_share(account_id).await?
    } else {
        accounts.by_id(account_id).await?
    };
    if account.is_none() {
        return Ok(None);
    }
    refuse_inactive_account(transaction, account_id).await?;
    let tenant = lookup.tenant_id.to_string();
    let kind = tenant_kind(transaction, &tenant).await?;
    let Some(link) = person_authority_link(transaction, account_id, &tenant, locked).await? else {
        return Ok(None);
    };
    let org_role = link_org_role(&link, kind)?;
    let Some(linked) = active_linked_person(transaction, &tenant, Some(link)).await? else {
        return Ok(None);
    };
    if linked.id != lookup.person.to_string() {
        return Ok(None);
    }
    let person_caller = PersonCaller::builder()
        .tenant_id(tenant)
        .account_id(account_id.to_string())
        .person_id(linked.id)
        .tenant_kind(kind)
        .org_role(org_role)
        .sign_in(PersonSignIn::Session(lookup.sign_in.to_string()))
        .channel(lookup.channel)
        .build();
    let mut caller = VerifiedCaller::Person(person_caller).library_caller();
    caller.channel = lookup.channel;
    Ok(Some((account_id, caller)))
}

async fn person_authority_link(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    tenant: &str,
    locked: bool,
) -> Result<Option<account_person::Model>, AccessError> {
    if locked {
        lock_tenant_for_write(transaction, tenant).await?;
        Ok(AccountPersonRepository::builder()
            .connection(transaction)
            .build()
            .lock_share(account_id, require_stored_id(tenant)?)
            .await?)
    } else {
        Ok(person_link(transaction, account_id, tenant).await?)
    }
}

async fn person_sign_in_state(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    lookup: PersonSignInLookup,
    (clock, limits): (&dyn Clock, &Settings),
    locked: bool,
) -> Result<Option<(PersonSignIn, Option<String>)>, AccessError> {
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    match lookup.channel {
        Some(ActorChannel::WebApi | ActorChannel::Mcp) => Ok(None),
        Some(ActorChannel::Web) => {
            let live = browser_session_live(
                transaction,
                account_id,
                lookup.sign_in,
                (now, limits.browser_idle),
                locked,
            )
            .await?;
            Ok(live.then(|| (PersonSignIn::Session(lookup.sign_in.to_string()), None)))
        }
        Some(ActorChannel::Cli) => {
            let device = cli_sign_in_device(
                transaction,
                account_id,
                lookup,
                (now, limits.cli_idle),
                locked,
            )
            .await?;
            Ok(device.map(|name| (PersonSignIn::Cli(lookup.sign_in.to_string()), Some(name))))
        }
        None => {
            let sessions = SessionRepository::builder().connection(transaction).build();
            let session = if locked {
                sessions.lock_for_no_key_update(lookup.sign_in).await?
            } else {
                sessions.by_id(lookup.sign_in).await?
            };
            if let Some(row) = session {
                let live = row.account_id == account_id
                    && session_is_live(&row, now, limits.browser_idle)?;
                return Ok(live.then(|| (PersonSignIn::Session(lookup.sign_in.to_string()), None)));
            }
            let device = cli_sign_in_device(
                transaction,
                account_id,
                lookup,
                (now, limits.cli_idle),
                locked,
            )
            .await?;
            Ok(device.map(|name| (PersonSignIn::Cli(lookup.sign_in.to_string()), Some(name))))
        }
    }
}

async fn browser_session_live(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    sign_in: Uuid,
    (now, browser_idle): (i64, Duration),
    locked: bool,
) -> Result<bool, AccessError> {
    let sessions = SessionRepository::builder().connection(transaction).build();
    let Some(row) = (if locked {
        sessions.lock_for_no_key_update(sign_in).await?
    } else {
        sessions.by_id(sign_in).await?
    }) else {
        return Ok(false);
    };
    Ok(row.account_id == account_id && session_is_live(&row, now, browser_idle)?)
}

async fn cli_sign_in_device(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    lookup: PersonSignInLookup,
    (now, cli_idle): (i64, Duration),
    locked: bool,
) -> Result<Option<String>, AccessError> {
    let sign_ins = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let row = if locked {
        sign_ins.lock_for_no_key_update(lookup.sign_in).await?
    } else {
        sign_ins.read_by_id(lookup.sign_in).await?
    };
    Ok(row
        .filter(|row| {
            row.account_id == account_id
                && row.tenant_id == lookup.tenant_id
                && row.person_id == lookup.person
                && cli_sign_in_is_live(row, now, cli_idle)
        })
        .map(|row| row.device_name))
}

/// Reads the caller's active account link and org role inside a transaction without locking.
pub(crate) async fn read_caller_in_transaction(
    transaction: &DatabaseTransaction,
    caller: &lorebay_core::Caller,
) -> Result<Option<lorebay_core::Caller>, AccessError> {
    let Some((tenant_id, person_id)) =
        stored_id(&caller.tenant_id).zip(stored_id(&caller.person_id))
    else {
        return Ok(None);
    };
    let Some(initial) = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_person(tenant_id, person_id)
        .await?
    else {
        return Ok(None);
    };
    refuse_inactive_account(transaction, initial.account_id).await?;
    let Some((person, role)) = linked_caller_person(
        transaction,
        initial.account_id,
        &caller.tenant_id,
        caller.tenant_kind,
    )
    .await?
    else {
        return Ok(None);
    };
    if person.id != caller.person_id {
        return Ok(None);
    }
    Ok(Some(lorebay_core::Caller {
        org_role: role,
        ..caller.clone()
    }))
}

/// Locks the caller's org link inside a write transaction and returns an updated `Caller` with the current `org_role`.
pub(crate) async fn refresh_caller_in_transaction(
    transaction: &DatabaseTransaction,
    caller: &lorebay_core::Caller,
) -> Result<Option<lorebay_core::Caller>, AccessError> {
    let (Some(tenant_id), Some(person_id)) =
        (stored_id(&caller.tenant_id), stored_id(&caller.person_id))
    else {
        return Ok(None);
    };
    let Some(initial) = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_person(tenant_id, person_id)
        .await?
    else {
        return Ok(None);
    };
    let link = lock_account_link(transaction, initial.account_id, &caller.tenant_id).await?;
    let Some(link) = link else {
        return Ok(None);
    };
    let role = link_org_role(&link, caller.tenant_kind)?;
    if active_linked_person(transaction, &caller.tenant_id, Some(link))
        .await?
        .is_none_or(|person| person.id != caller.person_id)
    {
        return Ok(None);
    }
    Ok(Some(lorebay_core::Caller {
        org_role: role,
        ..caller.clone()
    }))
}

pub(super) fn link_org_role(
    link: &account_person::Model,
    kind: TenantKind,
) -> Result<Option<OrgRole>, AccessError> {
    if kind == TenantKind::Org {
        Ok(Some(
            link.role
                .as_deref()
                .and_then(OrgRole::parse)
                .ok_or_else(|| anyhow::anyhow!("missing or invalid org role"))?,
        ))
    } else {
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AgentTenantLock {
    PersonChange,
    Write,
}

pub(super) async fn lock_agent_graph(
    transaction: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
    tenant_lock: AgentTenantLock,
) -> Result<Option<account_person::Model>, AccessError> {
    if AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(account)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    refuse_inactive_account(transaction, account).await?;
    match tenant_lock {
        AgentTenantLock::Write => lock_tenant_for_write(transaction, tenant).await?,
        AgentTenantLock::PersonChange => {
            lorebay_core::lock_tenant_for_person_change(transaction, tenant).await?;
        }
    }
    Ok(AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_no_key_update(account, require_stored_id(tenant)?)
        .await?)
}

pub(super) async fn active_linked_person(
    connection: &DatabaseTransaction,
    tenant: &str,
    link: Option<account_person::Model>,
) -> Result<Option<Person>, TenantError> {
    let Some(link) = link else { return Ok(None) };
    Ok(
        person_by_id(connection, tenant, &link.person_id.to_string())
            .await?
            .filter(|person| person.removed_at.is_none()),
    )
}

pub(crate) async fn linked_person(
    connection: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
) -> Result<Option<Person>, TenantError> {
    let link = person_link(connection, account, tenant).await?;
    active_linked_person(connection, tenant, link).await
}

pub(crate) async fn person_in_tenant(
    connection: &DatabaseConnection,
    person: &PersonCaller,
    tenant: &str,
) -> Result<Option<PersonCaller>, AccessError> {
    let transaction = lorebay_database::begin_read(connection).await?;
    let tenant_kind = tenant_kind(&transaction, tenant).await?;
    let account_id = require_stored_id(&person.account_id)?;
    let linked = match linked_caller_person(&transaction, account_id, tenant, tenant_kind).await {
        Ok(linked) => linked,
        Err(AccessError::Tenant(TenantError::NotFound)) => None,
        Err(error) => return Err(error),
    };
    transaction.commit().await?;
    Ok(linked.map(|(linked, org_role)| PersonCaller {
        tenant_id: tenant.to_owned(),
        person_id: linked.id,
        tenant_kind,
        org_role,
        ..person.clone()
    }))
}

pub(crate) async fn linked_caller_person(
    connection: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
    kind: TenantKind,
) -> Result<Option<(Person, Option<OrgRole>)>, AccessError> {
    let Some(link) = person_link(connection, account, tenant).await? else {
        return Ok(None);
    };
    let role = link_org_role(&link, kind)?;
    Ok(active_linked_person(connection, tenant, Some(link))
        .await?
        .map(|person| (person, role)))
}

async fn person_link(
    connection: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
) -> Result<Option<account_person::Model>, TenantError> {
    require_live_tenant(connection, tenant).await?;
    Ok(AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account_and_tenant(account, require_stored_id(tenant)?)
        .await?)
}

pub(crate) async fn tenant_kind(
    connection: &DatabaseTransaction,
    tenant: &str,
) -> Result<TenantKind, DbErr> {
    Ok(
        if AccountRepository::builder()
            .connection(connection)
            .build()
            .by_namespace(require_stored_id(tenant)?)
            .await?
            .is_some()
        {
            TenantKind::Personal
        } else {
            TenantKind::Org
        },
    )
}

pub(super) async fn account_has_active_person(
    connection: &DatabaseTransaction,
    account: Uuid,
    tenant: Uuid,
) -> Result<bool, DbErr> {
    let Some(link) = AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account_and_tenant(account, tenant)
        .await?
    else {
        return Ok(false);
    };
    person_matches_identity(connection, &link.person_id.to_string(), None).await
}

pub(crate) async fn ended_sign_in_error(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
    timers: &AgentSignInTimers,
    words: &ServerWords,
    clock: &dyn Clock,
) -> Result<AccessError, AccessError> {
    let cutoff = timers.retention_cutoff(clock)?;
    if sign_in.ended_at.is_some_and(|at| wire_time(at) < cutoff) {
        return Ok(AccessError::Unauthorized);
    }
    let reason = sign_in
        .end_reason
        .as_deref()
        .ok_or_else(|| DbErr::Type("Missing stored agent sign-in end reason".into()))?;
    match reason {
        "removed" | "left" => departed_sponsor(transaction, sign_in, reason, words).await,
        "account_deleted" => departed_sponsor(transaction, sign_in, "left", words).await,
        _ => Ok(AccessError::AgentEnded {
            reason: reason.into(),
            sentence: sign_in_ended_sentence(transaction, sign_in, timers.disconnect).await?,
        }),
    }
}

/// Why a signed token's sign-in has no row: its org's deletion removed it, or nothing is known.
pub(crate) async fn missing_sign_in_error(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    tenant_id: Option<&str>,
    timers: &AgentSignInTimers,
    clock: &dyn Clock,
) -> Result<AccessError, AccessError> {
    let Some(tenant_id) = tenant_id.and_then(stored_id) else {
        return Ok(AccessError::Unauthorized);
    };
    let tenant = Scope {
        kind: ScopeKind::Tenant,
        id: tenant_id,
    };
    let Some(deletion) = covering_tombstones(transaction, &[tenant])
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .find(|tombstone| tombstone.cause == ErasureCause::Deletion)
    else {
        return Ok(AccessError::Unauthorized);
    };
    refuse_inactive_account(transaction, account_id).await?;
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?;
    // A Personal namespace's token must never hear that an org was deleted.
    if account.is_none_or(|account| account.namespace_tenant_id == tenant_id)
        || wire_time(deletion.created_at) < timers.retention_cutoff(clock)?
    {
        return Ok(AccessError::Unauthorized);
    }
    Ok(AccessError::AgentEnded {
        reason: "org_deleted".into(),
        sentence: ORG_DELETED_SENTENCE.into(),
    })
}

pub(super) async fn departed_sponsor(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
    reason: &str,
    words: &lorebay_core::ServerWords,
) -> Result<AccessError, AccessError> {
    let id = sign_in.tenant_id.to_string();
    let tenant = tenants_by_id(transaction, from_ref(&id))
        .await?
        .remove(&id)
        .ok_or(AccessError::Unauthorized)?;
    let sponsor = person_by_id(transaction, &id, &sign_in.sponsor_person_id.to_string())
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let subject = carried_agent_subject(transaction, sign_in).await?;
    if account_has_active_person(transaction, sign_in.account_id, sign_in.tenant_id).await? {
        let kind = tenant_kind(transaction, &id).await?;
        let namespace = namespace_name(kind, tenant.name).name;
        let sponsor = sponsor.name;
        return Ok(AccessError::AgentSponsorDeparted(format!(
            "{sponsor} is back in {namespace}. To come back, {sponsor} reconnects Lorebay in this tool, then pastes a join prompt."
        )));
    }
    let bring_back = words.render(
        lorebay_core::ServerWordPlace::DepartedSponsorBringBack,
        &lorebay_core::ServerWordsInput::builder()
            .sponsor(&sponsor.name)
            .tenant("the organization")
            .build(),
    );
    let departure = message!(
        messages,
        "departed-sponsor-no-access",
        left = Value::Text(
            if reason == "left" || sponsor.left {
                "yes"
            } else {
                "no"
            }
            .into()
        ),
        sponsor = Value::Text(sponsor.name),
        agent = Value::Text(subject),
    )
    .english();
    Ok(AccessError::AgentSponsorDeparted(
        format!("{departure} {bring_back}").trim_end().to_owned(),
    ))
}

async fn carried_agent_subject(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
) -> Result<String, DbErr> {
    let links = crate::repository::agent_sign_in_agent::AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(sign_in.tenant_id, sign_in.id)
        .await?;
    let carried_ids = links
        .into_iter()
        .filter(|link| {
            link.ended_at
                .is_none_or(|at| sign_in.ended_at.is_some_and(|ended| at >= ended))
        })
        .map(|link| link.agent_id)
        .collect::<Vec<_>>();
    let agents = crate::repository::agent::AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(sign_in.tenant_id, &carried_ids)
        .await?;
    let mut names = agents
        .into_iter()
        .map(|agent| agent.name)
        .collect::<Vec<_>>();
    names.sort();
    Ok(match names.as_slice() {
        [] => "This tool".into(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    })
}
