use anyhow::Context as _;
use chrono::{DateTime, Utc};
use lorebay_core::{
    AccountCall, ActorChannel, CallTarget, Caller, CallerError, FreshAction, FreshAsk, FreshNeed,
    RecordRef, Refs, TenantError, TenantKind, TenantSlug, Write, WriteOperation, person_by_id,
    tenants_by_slug,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, claim_write,
};
use lorebay_types::{Reference, Secret, is_id_shaped};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::issue::{give_account_link, lock_offering_org};
use super::{NewSetupLink, SetupLinkError};
use crate::domain::access::{AccessError, AgentCaller, PersonSignIn, linked_person};
use crate::domain::account_change::read_personal_slug;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::caller::VerifiedCaller;
use crate::domain::password_setup::reset_sign_in;
use crate::domain::sign_up::unconfirmed;
use crate::domain::stored::require_stored_id;
use crate::entity::{account, account_person};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AuthState, OrgRole, setup_link_address};

const OPERATION: WriteOperation = WriteOperation::CreateSetupLink;
const ACCOUNT_LINK_ROUTE: &str = "/v1/server/accounts/{account}/setup-links";

/// An account whose sign-in a link reset.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResetAccount {
    pub id: Uuid,
    pub person_id: Option<Uuid>,
    pub username: String,
    pub name: String,
    pub own: bool,
    /// Absent when a committed write is answered again: a link's address is shown once.
    pub link: Option<GivenAddress>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GivenAddress {
    pub url: Secret<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub(crate) enum AccountLinkError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error("only a Server admin can give this link")]
    AdminOnly { name: String },
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("a browser session asked")]
    CliOnly,
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Link(#[from] SetupLinkError),
    #[error("the request requires an idempotency key")]
    MissingKey,
    #[error("this server has no org")]
    NoServerOrg,
    #[error("no such account")]
    NotFound,
    #[error("setup links are unavailable for this store")]
    NotOffered {
        org: String,
        provider: Option<String>,
    },
    #[error("an agent asked")]
    PersonOnly { sponsor: String },
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LinkRequest<'a> {
    caller: &'a Caller,
    actor: Uuid,
    org: Uuid,
    /// The account as the caller named it.
    named: &'a str,
    key: IdempotencyKey,
}

/// What the locks show the caller may act on.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Authorized {
    target: account::Model,
    username: String,
    person_id: Option<Uuid>,
    own: bool,
}

/// Resets an account's sign-in and gives the link that sets its new password.
pub(crate) async fn reset_account_by_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    named: &str,
    key: Option<IdempotencyKey>,
) -> Result<ResetAccount, AccountLinkError> {
    let person = match caller {
        VerifiedCaller::Person(person) if matches!(person.sign_in, PersonSignIn::Cli(_)) => person,
        VerifiedCaller::Person(_) => return Err(AccountLinkError::CliOnly),
        VerifiedCaller::Agent(agent) => return Err(refuse_agent(state, agent).await),
    };
    let key = key.ok_or(AccountLinkError::MissingKey)?;
    let org = state
        .org_tenant
        .get()
        .ok_or(AccountLinkError::NoServerOrg)?;
    let library_caller = caller.library_caller();
    let request = LinkRequest::builder()
        .caller(&library_caller)
        .actor(require_stored_id(&person.account_id)?)
        .org(require_stored_id(org)?)
        .named(named)
        .key(key)
        .build();
    let transaction = state.database.begin_write().await?;
    let attempt = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            write_reset(state, write, request).await
        })
        .await;
    match attempt {
        Ok(outcome) => {
            state
                .library
                .finish_write(transaction, &outcome.records, None)
                .await?;
            Ok(outcome.value)
        }
        Err(error) => {
            transaction.rollback().await?;
            Err(error)
        }
    }
}

async fn refuse_agent(state: &AuthState, agent: &AgentCaller) -> AccountLinkError {
    match sponsor_name(state, agent).await {
        Ok(sponsor) => AccountLinkError::PersonOnly { sponsor },
        Err(error) => error.into(),
    }
}

async fn sponsor_name(state: &AuthState, agent: &AgentCaller) -> anyhow::Result<String> {
    let transaction = begin_read(state.database.connection()).await?;
    let sponsor = person_by_id(&transaction, &agent.tenant_id, &agent.person_id)
        .await?
        .context("missing the agent's person")?;
    transaction.commit().await?;
    Ok(sponsor.name)
}

async fn write_reset(
    state: &AuthState,
    write: &mut Write<'_>,
    request: LinkRequest<'_>,
) -> Result<ResetAccount, AccountLinkError> {
    let actor_link = org_link(write.transaction(), request.actor, request.org).await?;
    let scoped = ask_policy(state, write, request, actor_link.as_ref()).await?;
    let reference = Reference::parse(request.named);
    let target = named_account(write.transaction(), request.org, reference).await?;
    let keyed = keyed_write(state, request, target)?;
    let claim = claim_write(write.transaction(), &keyed).await?;
    let authorized = authorize(
        state,
        write.transaction(),
        request,
        target,
        actor_link.as_ref(),
    )
    .await?;
    if let Some(caller) = &scoped {
        write
            .begin_operation(caller, OPERATION, CallTarget::None)
            .await??;
    }
    let claimed = match claim {
        Claim::Recorded(_) => {
            write.finish_without_record();
            return Ok(answer(authorized, None));
        }
        Claim::Fresh(claimed) => claimed,
    };
    let transaction = write.transaction();
    require_fresh(state, transaction, request.caller, &keyed, &authorized).await?;
    let issuer = actor_link.map(|link| link.person_id);
    let (id, address) =
        give_link_and_reset(state, transaction, request.org, &authorized, issuer).await?;
    let recorded = RecordedOutcome {
        status: 201,
        result_ids: vec![authorized.target.id],
        erasure_entry_id: None,
    };
    claimed.record(write.transaction(), &recorded).await?;
    record_link(write, scoped.as_ref(), &authorized, id)?;
    Ok(answer(authorized, Some(address)))
}

async fn ask_policy(
    state: &AuthState,
    write: &mut Write<'_>,
    request: LinkRequest<'_>,
    membership: Option<&account_person::Model>,
) -> Result<Option<Caller>, AccountLinkError> {
    let Some(member) = membership else {
        let call = AccountCall::builder()
            .account_id(request.actor)
            .operation(OPERATION)
            .channel(request.caller.channel.unwrap_or(ActorChannel::Cli))
            .build();
        state
            .library
            .allow_account_call(write.transaction(), &call)
            .await??;
        return Ok(None);
    };
    let caller = Caller {
        tenant_id: request.org.to_string(),
        tenant_kind: TenantKind::Org,
        person_id: member.person_id.to_string(),
        org_role: member.role.as_deref().and_then(OrgRole::parse),
        ..request.caller.clone()
    };
    write.ask_caller_policy(&caller, OPERATION).await??;
    Ok(Some(caller))
}

async fn org_link(
    transaction: &DatabaseTransaction,
    account: Uuid,
    org: Uuid,
) -> Result<Option<account_person::Model>, DbErr> {
    AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_account_and_tenant(account, org)
        .await
}

async fn named_account(
    transaction: &DatabaseTransaction,
    org: Uuid,
    reference: Reference<'_>,
) -> Result<Option<Uuid>, AccountLinkError> {
    match reference {
        Reference::Id(id) => {
            let accounts = AccountRepository::builder().connection(transaction).build();
            let account = accounts
                .by_id(id)
                .await?
                .filter(|account| !unconfirmed(account))
                .map(|account| account.id);
            let alias = AccountPersonRepository::builder()
                .connection(transaction)
                .build()
                .by_person(org, id)
                .await?
                .map(|link| link.account_id);
            if account.is_some() && alias.is_some() && account != alias {
                return Ok(None);
            }
            let Some(target) = account.or(alias) else {
                return Ok(None);
            };
            // A retained UUID-shaped username can make even a successful ID lookup ambiguous.
            let username = account_with_current_username(transaction, &id.to_string()).await?;
            Ok((username.is_none() || username == Some(target)).then_some(target))
        }
        Reference::Name(name)
            if !is_id_shaped(name) && TenantSlug::stored(name.to_owned()).is_ok() =>
        {
            account_with_current_username(transaction, name).await
        }
        Reference::Name(_) => Ok(None),
    }
}

async fn account_with_current_username(
    transaction: &DatabaseTransaction,
    name: &str,
) -> Result<Option<Uuid>, AccountLinkError> {
    let tenants = tenants_by_slug(transaction, &[name.to_owned()]).await?;
    let Some(personal) = tenants.get(name).filter(|tenant| tenant.slug == name) else {
        return Ok(None);
    };
    Ok(AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_namespace(require_stored_id(&personal.id)?)
        .await?
        .filter(|account| !unconfirmed(account))
        .map(|account| account.id))
}

fn keyed_write(
    state: &AuthState,
    request: LinkRequest<'_>,
    target: Option<Uuid>,
) -> Result<KeyedWrite, AccountLinkError> {
    let call = RouteCall::builder()
        .method("POST")
        .route(ACCOUNT_LINK_ROUTE)
        .tenant_id(Some(request.org))
        .object_ids(target.into_iter().collect::<Vec<_>>())
        .build();
    let digest = RequestDigest::route_only(&call).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(request.actor))
        .key(request.key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

/// Locks the accounts, then the org, and checks that the caller may give this link.
async fn authorize(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    request: LinkRequest<'_>,
    target: Option<Uuid>,
    membership: Option<&account_person::Model>,
) -> Result<Authorized, AccountLinkError> {
    lock_accounts(transaction, request.actor, target).await?;
    // Stopping an account leaves its CLI sign-ins, so the caller is read again under the lock.
    refuse_inactive_account(transaction, request.actor).await?;
    let own = target == Some(request.actor);
    if own && membership.is_none() {
        state
            .library
            .allow_account_write(transaction, request.actor, OPERATION)
            .await??;
    }
    check_offering_org(state, transaction, request.org).await?;
    let current = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(request.actor, request.org)
        .await?;
    // The policy decision belongs to the exact membership and role it saw.
    if current.as_ref() != membership {
        return Err(AccountLinkError::NotFound);
    }
    if !own {
        require_server_admin(transaction, request, membership, target).await?;
    }
    let target = target.ok_or(AccountLinkError::NotFound)?;
    match refuse_inactive_account(transaction, target).await {
        Ok(()) => {}
        // These would read as the caller's own sign-in ending.
        Err(AccessError::AccountDeleted | AccessError::AccountStopped) => {
            return Err(AccountLinkError::NotFound);
        }
        Err(error) => return Err(error.into()),
    }
    let target = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(target)
        .await?
        .ok_or(AccountLinkError::NotFound)?;
    if unconfirmed(&target) {
        return Err(AccountLinkError::NotFound);
    }
    let username = read_personal_slug(transaction, target.namespace_tenant_id).await?;
    if matches!(Reference::parse(request.named), Reference::Name(name) if name != username) {
        return Err(AccountLinkError::NotFound);
    }
    let person_id = org_link(transaction, target.id, request.org)
        .await?
        .map(|link| link.person_id);
    Ok(Authorized::builder()
        .target(target)
        .username(username)
        .person_id(person_id)
        .own(own)
        .build())
}

// After the claim, lock accounts by ascending ID to serialize cross-resets. Then lock the org,
// actor membership, actor sign-in, target links and target credentials in that order.
async fn lock_accounts(
    transaction: &DatabaseTransaction,
    actor: Uuid,
    target: Option<Uuid>,
) -> Result<(), DbErr> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let target = target.unwrap_or(actor);
    accounts.lock_for_no_key_update(actor.min(target)).await?;
    if actor != target {
        accounts.lock_for_no_key_update(actor.max(target)).await?;
    }
    Ok(())
}

/// Server admins are the admins of the server's org. A member learns only the names of its people.
async fn require_server_admin(
    transaction: &DatabaseTransaction,
    request: LinkRequest<'_>,
    membership: Option<&account_person::Model>,
    target: Option<Uuid>,
) -> Result<(), AccountLinkError> {
    let org = request.org.to_string();
    let actor = linked_person(transaction, request.actor, &org).await?;
    let role = membership.and_then(|link| link.role.as_deref());
    if actor.is_some() && role == Some(OrgRole::Admin.as_str()) {
        return Ok(());
    }
    let named = match target {
        Some(target) if actor.is_some() => linked_person(transaction, target, &org).await?,
        _ => None,
    };
    Err(named.map_or(AccountLinkError::NotFound, |person| {
        AccountLinkError::AdminOnly { name: person.name }
    }))
}

async fn require_fresh(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    keyed: &KeyedWrite,
    authorized: &Authorized,
) -> Result<(), AccountLinkError> {
    let step = if authorized.own {
        "step.create_own_setup_link"
    } else {
        "step.create_setup_link"
    };
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "create_setup_link",
            step,
            target: if authorized.own {
                ""
            } else {
                &authorized.target.name
            },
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

/// Returns the link's ID and what the answer shows of it.
async fn give_link_and_reset(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    org: Uuid,
    authorized: &Authorized,
    issuer: Option<Uuid>,
) -> Result<(Uuid, GivenAddress), AccountLinkError> {
    let link = NewSetupLink::builder()
        .tenant_id(org)
        .role(OrgRole::Member)
        .issued_by(issuer)
        .build();
    let given = give_account_link(state, transaction, link, authorized.target.id).await?;
    reset_sign_in(state, transaction, authorized.target.id).await?;
    let address = GivenAddress::builder()
        .url(setup_link_address(&state.bases, &given.code))
        .expires_at(given.expires_at)
        .build();
    Ok((given.id, address))
}

fn record_link(
    write: &mut Write<'_>,
    actor: Option<&Caller>,
    authorized: &Authorized,
    link: Uuid,
) -> Result<(), AccountLinkError> {
    if let Some(actor) = actor {
        let (kind, id) = authorized
            .person_id
            .map_or(("account", authorized.target.id), |id| ("person", id));
        let refs = Refs::builder()
            .record(Some(RecordRef::builder().kind(kind).id(id).build()))
            .build();
        write.record_account_setup_link(&actor.tenant_id, refs, link);
    } else {
        write.record_self_setup_link(authorized.target.id)?;
    }
    Ok(())
}

fn answer(authorized: Authorized, link: Option<GivenAddress>) -> ResetAccount {
    ResetAccount::builder()
        .id(authorized.target.id)
        .person_id(authorized.person_id)
        .username(authorized.username)
        .name(authorized.target.name)
        .own(authorized.own)
        .link(link)
        .build()
}

async fn check_offering_org(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    org: Uuid,
) -> Result<(), AccountLinkError> {
    match lock_offering_org(state, transaction, org).await {
        Err(SetupLinkError::NotOffered { org })
            if state.people_source != crate::PeopleSource::UsersFile =>
        {
            let provider = state
                .account_store()
                .provider_display_name()
                .map(str::to_owned);
            Err(AccountLinkError::NotOffered { org, provider })
        }
        result => Ok(result?),
    }
}
