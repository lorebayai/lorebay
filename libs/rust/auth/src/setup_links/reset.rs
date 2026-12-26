use std::collections::BTreeSet;

use anyhow::Context as _;
use chrono::{DateTime, Utc};
use lorebay_core::{
    CallTarget, Caller, CallerError, FreshAction, FreshAsk, FreshNeed, RecordRef, Refs,
    TenantError, TenantKind, TenantSlug, Write, WriteOperation, person_by_id, tenants_by_slug,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, claim_write,
};
use lorebay_types::Secret;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::issue::{give_account_link, lock_offering_org};
use super::{NewSetupLink, SetupLinkError};
use crate::domain::access::{AccessError, AgentCaller, linked_person};
use crate::domain::account_change::read_personal_slug;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::caller::VerifiedCaller;
use crate::domain::password_setup::reset_sign_in;
use crate::domain::stored::require_stored_id;
use crate::entity::{account, account_person};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AuthState, OrgRole, setup_link_address};

const ACCOUNT_LINK_ROUTE: &str = "/v1/server/accounts/{account}/setup-links";

/// An account whose sign-in a link reset.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResetAccount {
    pub id: Uuid,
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
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Link(#[from] SetupLinkError),
    #[error("this server has no org")]
    NoServerOrg,
    #[error("no such account")]
    NotFound,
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
    own: bool,
    /// Absent for an account never in the org, which can only reset itself.
    actor_link: Option<account_person::Model>,
}

/// Resets an account's sign-in and gives the link that sets its new password.
pub(crate) async fn reset_account_by_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    named: &str,
    key: IdempotencyKey,
) -> Result<ResetAccount, AccountLinkError> {
    let person = match caller {
        VerifiedCaller::Person(person) => person,
        VerifiedCaller::Agent(agent) => return Err(refuse_agent(state, agent).await),
    };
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
    // Read before the claim so the key, and a confirmed step, hold the account they were made for.
    let target = named_account(write.transaction(), request.org, request.named).await?;
    let keyed = keyed_write(state, request, target)?;
    let claim = claim_write(write.transaction(), &keyed).await?;
    let authorized = authorize(state, write.transaction(), request, target).await?;
    write
        .begin_operation(
            request.caller,
            WriteOperation::CreateSetupLink,
            CallTarget::None,
        )
        .await??;
    let claimed = match claim {
        Claim::Recorded(_) => {
            write.finish_without_record();
            return answer(write.transaction(), &authorized, None).await;
        }
        Claim::Fresh(claimed) => claimed,
    };
    let transaction = write.transaction();
    require_fresh(state, transaction, request.caller, &keyed, &authorized).await?;
    let link = give_link_and_reset(state, write.transaction(), request, &authorized).await?;
    let recorded = RecordedOutcome {
        status: 201,
        result_ids: vec![authorized.target.id],
        erasure_entry_id: None,
    };
    claimed.record(write.transaction(), &recorded).await?;
    record_link(write, request, &authorized, link.0).await?;
    answer(write.transaction(), &authorized, Some(link.1)).await
}

/// The account `named` means: an account ID, a person ID of the org or a username. Two mean none.
async fn named_account(
    transaction: &DatabaseTransaction,
    org: Uuid,
    named: &str,
) -> Result<Option<Uuid>, AccountLinkError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let mut matches = BTreeSet::new();
    let id = Uuid::parse_str(named).ok();
    if let Some(id) = id {
        matches.extend(accounts.by_id(id).await?.map(|account| account.id));
        let link = AccountPersonRepository::builder()
            .connection(transaction)
            .build()
            .by_person(org, id)
            .await?;
        matches.extend(link.map(|link| link.account_id));
    }
    // An ID that finds nothing is never read as a username, and nor is a text no slug can be.
    let may_be_username = id.is_none() || !matches.is_empty();
    if may_be_username && TenantSlug::stored(named.to_owned()).is_ok() {
        let mut tenants = tenants_by_slug(transaction, &[named.to_owned()]).await?;
        // A former username still finds its namespace, but no longer names the account.
        if let Some(personal) = tenants.remove(named).filter(|tenant| tenant.slug == named) {
            let namespace = require_stored_id(&personal.id)?;
            let account = accounts.by_namespace(namespace).await?;
            matches.extend(account.map(|account| account.id));
        }
    }
    Ok(matches.pop_first().filter(|_| matches.is_empty()))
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
    let digest = RequestDigest::of(&call, &request.named).map_err(anyhow::Error::from)?;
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
) -> Result<Authorized, AccountLinkError> {
    lock_accounts(transaction, request.actor, target).await?;
    // Stopping an account leaves its CLI sign-ins, so the caller is read again under the lock.
    refuse_inactive_account(transaction, request.actor).await?;
    lock_offering_org(state, transaction, request.org).await?;
    let actor_link = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(request.actor, request.org)
        .await?;
    let own = target == Some(request.actor);
    if !own {
        require_server_admin(transaction, request, actor_link.as_ref(), target).await?;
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
    Ok(Authorized::builder()
        .target(target)
        .own(own)
        .actor_link(actor_link)
        .build())
}

/// Account rows lock first, by ascending ID, before the org, the links and any sign-in: every
/// caller takes this order, so two admins giving each other links never deadlock.
async fn lock_accounts(
    transaction: &DatabaseTransaction,
    actor: Uuid,
    target: Option<Uuid>,
) -> Result<(), DbErr> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let ids: BTreeSet<Uuid> = [Some(actor), target].into_iter().flatten().collect();
    for id in ids {
        if Some(id) == target {
            accounts.lock_for_no_key_update(id).await?;
        } else {
            accounts.lock_key_share(id).await?;
        }
    }
    Ok(())
}

/// Server admins are the admins of the server's org. A member learns only the names of its people.
async fn require_server_admin(
    transaction: &DatabaseTransaction,
    request: LinkRequest<'_>,
    actor_link: Option<&account_person::Model>,
    target: Option<Uuid>,
) -> Result<(), AccountLinkError> {
    let org = request.org.to_string();
    let actor = linked_person(transaction, request.actor, &org).await?;
    if actor.is_some()
        && actor_link.and_then(|link| link.role.as_deref()) == Some(OrgRole::Admin.as_str())
    {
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
    let label = if authorized.own {
        "making a setup link for your account"
    } else {
        "making a setup link for {target}"
    };
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "create_setup_link",
            label,
            target: &authorized.target.name,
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
    request: LinkRequest<'_>,
    authorized: &Authorized,
) -> Result<(Uuid, GivenAddress), AccountLinkError> {
    let link = NewSetupLink::builder()
        .tenant_id(request.org)
        .role(OrgRole::Member)
        .issued_by(authorized.actor_link.as_ref().map(|link| link.person_id))
        .build();
    let given = give_account_link(state, transaction, link, authorized.target.id).await?;
    reset_sign_in(state, transaction, authorized.target.id).await?;
    let address = GivenAddress {
        url: setup_link_address(&state.bases, &given.code).into(),
        expires_at: given.expires_at,
    };
    Ok((given.id, address))
}

async fn record_link(
    write: &mut Write<'_>,
    request: LinkRequest<'_>,
    authorized: &Authorized,
    link: Uuid,
) -> Result<(), AccountLinkError> {
    let target_link = AccountPersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_account_and_tenant(authorized.target.id, request.org)
        .await?;
    let record = match target_link {
        Some(target) => RecordRef::builder()
            .kind("person")
            .id(target.person_id)
            .build(),
        None => RecordRef::builder()
            .kind("account")
            .id(authorized.target.id)
            .build(),
    };
    let refs = Refs::builder().record(Some(record)).build();
    let org = request.org.to_string();
    let Some(actor) = &authorized.actor_link else {
        // The org has nobody to name for an account that was never in it, so no event.
        write.record(WriteOperation::CreateSetupLink, &org, vec![refs]);
        return Ok(());
    };
    let caller = Caller {
        tenant_id: org.clone(),
        tenant_kind: TenantKind::Org,
        person_id: actor.person_id.to_string(),
        org_role: actor.role.as_deref().and_then(OrgRole::parse),
        ..request.caller.clone()
    };
    write.record_account_setup_link(&caller, &org, refs, link);
    Ok(())
}

async fn answer(
    transaction: &DatabaseTransaction,
    authorized: &Authorized,
    link: Option<GivenAddress>,
) -> Result<ResetAccount, AccountLinkError> {
    let username = read_personal_slug(transaction, authorized.target.namespace_tenant_id).await?;
    Ok(ResetAccount::builder()
        .id(authorized.target.id)
        .username(username)
        .name(authorized.target.name.clone())
        .own(authorized.own)
        .link(link)
        .build())
}
