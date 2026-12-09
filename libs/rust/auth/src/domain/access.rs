use lorebay_core::{
    Person, TenantError, TenantKind, lock_tenant_for_write, person_by_id, person_matches_identity,
    require_live_tenant,
};
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_deletion::refuse_deleted_account;
use super::token::{Claims, TokenKind};
use crate::OrgTenant;
use crate::domain::stored::{require_stored_id, stored_id, wire_time};
use crate::entity::account_person;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::{account::AccountRepository, account_person::AccountPersonRepository};

#[derive(Debug, Error)]
pub(crate) enum AccessError {
    #[error("This account was deleted.")]
    AccountDeleted,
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
    pub agent_sign_in_id: String,
    pub name: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonCaller {
    pub tenant_id: String,
    pub account_id: String,
    /// The account's linked person in this tenant.
    pub person_id: String,
    /// Personal for the account-owned namespace, Org otherwise.
    pub tenant_kind: TenantKind,
    pub person_sign_in_id: String,
}

pub(crate) async fn verify_agent(
    database: &DatabaseConnection,
    claims: Claims,
    org_tenant: &OrgTenant,
    clock: &dyn Clock,
) -> Result<AgentCaller, AccessError> {
    // TODO(#351): read the tenant from the verified sign-in.
    let tenant_id = org_tenant.get().ok_or(AccessError::Unauthorized)?;
    if claims.kind != TokenKind::AgentSignIn {
        return Err(AccessError::Unauthorized);
    }
    let account_id = stored_id(&claims.sub).ok_or(AccessError::Unauthorized)?;
    let sign_in_id = stored_id(&claims.sid).ok_or(AccessError::Unauthorized)?;
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let transaction = database.begin().await?;
    let sign_in = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .read_by_id(sign_in_id)
        .await?
        .filter(|sign_in| {
            sign_in.account_id == account_id && wire_time(sign_in.refresh_expires_at) > now
        })
        .ok_or(AccessError::Unauthorized)?;
    refuse_deleted_account(&transaction, sign_in.account_id).await?;
    if !account_matches_identity(&transaction, sign_in.account_id).await? {
        return Err(AccessError::Unauthorized);
    }
    let person = linked_person(&transaction, sign_in.account_id, tenant_id)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let kind = tenant_kind(&transaction, tenant_id).await?;
    transaction.commit().await?;
    Ok(AgentCaller::builder()
        .tenant_id(tenant_id)
        .account_id(sign_in.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .agent_sign_in_id(sign_in.id.to_string())
        .name(sign_in.name)
        .build())
}

pub(super) async fn lock_account_link(
    transaction: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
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
    refuse_deleted_account(transaction, account).await?;
    lock_tenant_for_write(transaction, tenant).await?;
    Ok(AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(account, require_stored_id(tenant)?)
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

pub(super) async fn linked_person(
    connection: &DatabaseTransaction,
    account: Uuid,
    tenant: &str,
) -> Result<Option<Person>, TenantError> {
    require_live_tenant(connection, tenant).await?;
    let link = AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account_and_tenant(account, require_stored_id(tenant)?)
        .await?;
    active_linked_person(connection, tenant, link).await
}

pub(super) async fn tenant_kind(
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

// TODO(#349): check the target namespace's link first once routes target Personal namespaces.
pub(super) async fn account_matches_identity(
    connection: &DatabaseTransaction,
    account: Uuid,
) -> Result<bool, TenantError> {
    let Some(account) = AccountRepository::builder()
        .connection(connection)
        .build()
        .by_id(account)
        .await?
    else {
        return Ok(false);
    };
    let links = AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account(account.id)
        .await?;
    // Only the org's identity reflects users-file removal and rename.
    for link in links
        .into_iter()
        .filter(|link| link.tenant_id != account.namespace_tenant_id)
    {
        if person_matches_identity(connection, &link.person_id.to_string(), None).await? {
            return Ok(true);
        }
    }
    Ok(false)
}
