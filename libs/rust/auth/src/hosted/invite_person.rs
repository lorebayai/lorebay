use std::future::Future;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_core::{
    Caller, OrgRole, Person, PersonError, TenantError, TenantSlug, active_person_by_username,
    resolve_tenant,
};
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::add_person::{add_in, authorize_org_admin};
use crate::domain::primary_key;
use crate::domain::profile::validate_name;
use crate::domain::sign_up::address_conflict;
use crate::domain::sign_up_discard;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::inbound::ensure_account::link_identity;
use crate::repository::account::AccountRepository;
use crate::sign_up_policy::address::{address_key, normalized_address};
use crate::{
    AccountInbound, AddOrgPersonError, AuthState, InboundError, OrgPersonJoin, OutsideAccount,
    SignUpAsk, begin_org_write,
};

#[derive(Debug, Error)]
pub enum InviteOrgPersonError {
    #[error(transparent)]
    AddPerson(#[from] AddOrgPersonError),
    #[error(transparent)]
    Inbound(#[from] InboundError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// An org admin's request to add a person by verified email.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgPersonInvitation {
    /// The org's ID, or its current or a former slug.
    pub namespace: String,
    pub actor_account_id: Uuid,
    pub email: String,
    pub username: String,
    pub name: String,
    pub role: OrgRole,
    pub caller: Caller,
}

/// Adds or restores an existing account without contacting its provider, in every sign-up mode.
/// For a new account, checks the admin and sign-up policy under lock before calling `provision`
/// outside any transaction. That callback must return a fresh, verified provider identity owned
/// by this call; `cleanup` deletes it if locked revalidation or the atomic account/person commit fails.
/// Cleanup is best-effort: a failure is logged and the original error is returned.
pub async fn invite_org_person<P, C, PF, CF>(
    state: &AuthState,
    mut invitation: OrgPersonInvitation,
    provision: P,
    cleanup: C,
) -> Result<Person, InviteOrgPersonError>
where
    P: FnOnce() -> PF,
    C: FnOnce(OutsideAccount) -> CF,
    PF: Future<Output = Result<OutsideAccount>>,
    CF: Future<Output = Result<()>>,
{
    invitation.email =
        normalized_address(&invitation.email).ok_or(InboundError::ProviderEmailUnverified)?;
    if let Some(person) = invite_write(state, &invitation, None).await? {
        return Ok(person);
    }
    let outside = provision().await?;
    let result = async {
        let result = invite_write(state, &invitation, Some(outside.clone())).await;
        if matches!(
            &result,
            Err(InviteOrgPersonError::Inbound(InboundError::Internal(error)))
                if address_conflict(error)
        ) {
            let key = address_key(&state.identity.hash_key, &invitation.email);
            sign_up_discard::discard(state, Some(&key), None, None).await?;
            return match invite_write(state, &invitation, Some(outside.clone())).await {
                Err(InviteOrgPersonError::Inbound(InboundError::Internal(error)))
                    if address_conflict(&error) =>
                {
                    Err(InboundError::EmailUnavailable.into())
                }
                result => result,
            };
        }
        result
    }
    .await;
    match result {
        Ok(Some(person)) => Ok(person),
        result => {
            if let Err(error) = cleanup(outside).await {
                tracing::error!(%error, "could not clean up refused org invitation provider identity");
            }
            result?
                .context("org invitation did not create its person")
                .map_err(Into::into)
        }
    }
}

async fn invite_write(
    state: &AuthState,
    invitation: &OrgPersonInvitation,
    outside: Option<OutsideAccount>,
) -> Result<Option<Person>, InviteOrgPersonError> {
    let transaction = begin_org_write(&state.database)
        .await
        .map_err(anyhow::Error::from)?;
    let result = prepare_invitation(state, &transaction, invitation, outside).await;
    finish_write(&state.library, transaction, result, "org invitation").await
}

async fn prepare_invitation(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    invitation: &OrgPersonInvitation,
    outside: Option<OutsideAccount>,
) -> Result<PreparedWrite<Option<Person>>, InviteOrgPersonError> {
    let tenant = resolve_tenant(transaction, &invitation.namespace)
        .await
        .map_err(AddOrgPersonError::from)?;
    if invitation.caller.tenant_id != tenant.id {
        return Err(AddOrgPersonError::Tenant(TenantError::NotFound).into());
    }
    let key = address_key(&state.identity.hash_key, &invitation.email);
    let account = AccountRepository {
        connection: transaction,
    }
    .by_verified_email_key(&key)
    .await
    .map_err(anyhow::Error::from)?;
    let join = OrgPersonJoin::builder()
        .tenant_id(Uuid::parse_str(&tenant.id).map_err(anyhow::Error::from)?)
        .actor_account_id(invitation.actor_account_id)
        .target_account_id(
            account
                .as_ref()
                .map_or_else(primary_key, |account| account.id),
        )
        .username(invitation.username.clone())
        .name(invitation.name.clone())
        .role(invitation.role)
        .caller(invitation.caller.clone())
        .build();
    if account.is_some() {
        return join_existing(state, transaction, &join, &invitation.email, outside).await;
    }
    if let Some(outside) = outside {
        return create_invited_person(state, transaction, &join, &invitation.email, outside).await;
    }
    authorize_org_admin(transaction, &join, None).await?;
    check_invitation(state, transaction, &join, &invitation.email).await?;
    Ok(PreparedWrite::empty(None))
}

async fn join_existing(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    join: &OrgPersonJoin,
    email: &str,
    outside: Option<OutsideAccount>,
) -> Result<PreparedWrite<Option<Person>>, InviteOrgPersonError> {
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            let person = add_in(write, join).await?;
            let key = address_key(&state.identity.hash_key, email);
            AccountRepository {
                connection: transaction,
            }
            .lock_key_share(join.target_account_id)
            .await
            .map_err(anyhow::Error::from)?
            .filter(|holder| {
                holder.email_key.as_deref() == Some(key.as_str())
                    && holder.email_verified_at.is_some()
            })
            .ok_or(InboundError::EmailUnavailable)?;
            if let Some(outside) = outside {
                verify_invited_identity(&outside, email)?;
                let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
                link_identity(transaction, outside, join.target_account_id, now)
                    .await
                    .map_err(anyhow::Error::from)?;
            }
            Ok::<_, InviteOrgPersonError>(Some(person))
        })
        .await?;
    Ok(PreparedWrite::from(outcome))
}

async fn create_invited_person(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    join: &OrgPersonJoin,
    email: &str,
    outside: OutsideAccount,
) -> Result<PreparedWrite<Option<Person>>, InviteOrgPersonError> {
    verify_invited_identity(&outside, email)?;
    authorize_org_admin(transaction, join, None).await?;
    check_invitation(state, transaction, join, email).await?;
    let key = address_key(&state.identity.hash_key, email);
    // Auth composes two completed Core entries here: the new Personal namespace
    // and a person in an existing org. Actor and org locks span both entries;
    // their records commit once, so a failed join rolls back the account too.
    let account = AccountInbound::new(state.clone())
        .prepare_account_creation(transaction, outside, email.to_owned(), key)
        .await?;
    let join = OrgPersonJoin {
        target_account_id: account.value,
        ..join.clone()
    };
    let joined = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            add_in(write, &join)
                .await
                .map(Some)
                .map_err(InviteOrgPersonError::from)
        })
        .await?;
    let mut records = account.records;
    records.extend(joined.records);
    Ok(PreparedWrite::records(joined.value, records))
}

async fn check_invitation(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    join: &OrgPersonJoin,
    email: &str,
) -> Result<(), InviteOrgPersonError> {
    validate_name(&join.name, state.library.settings().core.texts.name)
        .map_err(AddOrgPersonError::from)?;
    TenantSlug::try_from(join.username.clone())
        .map_err(|_| AddOrgPersonError::Person(PersonError::InvalidName))?;
    if active_person_by_username(transaction, &join.tenant_id.to_string(), &join.username)
        .await
        .map_err(AddOrgPersonError::from)?
        .is_some()
    {
        return Err(AddOrgPersonError::Person(PersonError::UsernameTaken).into());
    }
    let ask = SignUpAsk::builder()
        .address(email)
        .address_key(address_key(&state.identity.hash_key, email))
        .invited_by_admin(true)
        .build();
    if !state.sign_up_policy.may_sign_up(transaction, &ask).await? {
        return Err(InboundError::SignUpNotAllowed.into());
    }
    Ok(())
}

fn verify_invited_identity(outside: &OutsideAccount, email: &str) -> Result<(), InboundError> {
    if !outside.email_verified
        || outside
            .email
            .as_deref()
            .and_then(normalized_address)
            .as_deref()
            != Some(email)
    {
        return Err(InboundError::ProviderEmailUnverified);
    }
    Ok(())
}
