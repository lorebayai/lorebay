use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use lorebay_core::{OrgRole, TenantError, TenantKind, require_live_tenant, tenants_by_id};
use lorebay_messages::AccountLanguage;
use lorebay_types::{Secret, unix_millis};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, ExprTrait,
    PaginatorTrait, QueryFilter,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::access::tenant_kind;
use crate::domain::session::{RECOVERY_METHOD, session_idle_cutoff};
use crate::domain::stored::stored_time;
use crate::entity::{agent_sign_in, person_sign_in, session};
use crate::repository::account::{AccountEmailRow, AccountRepository};
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::session::SessionRepository;
use crate::{InboundError, OutsideIdentity, account_languages_in};

/// State of a retained account-to-person link.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountPersonState {
    Active,
    Removed,
    TenantDeleting,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountPerson {
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    /// Only active org links have a role.
    pub role: Option<OrgRole>,
    pub state: AccountPersonState,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountAddress {
    pub address: Secret<String>,
    pub verified: bool,
}

/// Returns the kind of a live tenant or `NotFound` in the supplied snapshot.
pub async fn tenant_kind_in(
    tx: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<TenantKind, TenantError> {
    require_live_tenant(tx, tenant_id).await?;
    Ok(tenant_kind(tx, tenant_id).await?)
}

/// Reads retained links in tenant and person ID order, or none for a missing or deleting account.
pub async fn account_people_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Vec<AccountPerson>, TenantError> {
    if live_account(tx, account_id).await?.is_none() {
        return Ok(Vec::new());
    }
    let links = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .account_people(account_id)
        .await?;
    let ids: Vec<_> = links
        .iter()
        .map(|link| link.tenant_id.to_string())
        .collect();
    let live_tenants = tenants_by_id(tx, &ids).await?;
    Ok(links
        .into_iter()
        .zip(ids)
        .map(|(link, id)| {
            let state = if !live_tenants.contains_key(&id) {
                AccountPersonState::TenantDeleting
            } else if link.removed_at.is_some() {
                AccountPersonState::Removed
            } else {
                AccountPersonState::Active
            };
            let role = link
                .role
                .as_deref()
                .filter(|_| state == AccountPersonState::Active)
                .and_then(OrgRole::parse);
            AccountPerson {
                tenant_id: link.tenant_id,
                person_id: link.person_id,
                role,
                state,
            }
        })
        .collect())
}

/// Reads the current address of a live account, including an unverified address.
pub async fn account_address_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Option<AccountAddress>, DbErr> {
    Ok(live_account(tx, account_id).await?.and_then(|row| {
        row.email.map(|address| AccountAddress {
            address: address.into(),
            verified: row.email_verified_at.is_some(),
        })
    }))
}

/// Returns outside identity pairs by issuer then subject, or an empty list for a missing, deleting or unlinked account.
pub async fn account_identities_in(
    connection: &impl ConnectionTrait,
    account: Uuid,
) -> Result<Vec<OutsideIdentity>, InboundError> {
    Ok(AccountIdentityRepository::builder()
        .connection(connection)
        .build()
        .by_account(account)
        .await?
        .into_iter()
        .map(|row| OutsideIdentity {
            issuer: row.issuer,
            subject: row.subject,
        })
        .collect())
}

/// Reads the account's languages: neither for a missing or deleted account.
pub async fn account_language_in(
    connection: &impl ConnectionTrait,
    account: Uuid,
) -> Result<AccountLanguage, InboundError> {
    let languages = account_languages_in(connection, &[account]).await?;
    Ok(languages.get(&account).copied().unwrap_or_default())
}

/// Counts browser, CLI and agent sign-ins whose credentials are still live.
pub async fn count_live_sign_ins(
    db: &impl ConnectionTrait,
    now: SystemTime,
    settings: &crate::Settings,
) -> Result<u64, DbErr> {
    let now = chrono::DateTime::<Utc>::from(now);
    let browser = session::Entity::find()
        .filter(session::Column::EndedAt.is_null())
        .filter(session::Column::LastUsedAt.gt(session_idle_cutoff(
            now.timestamp_millis(),
            settings.browser_idle,
        )?))
        .count(db)
        .await?;
    let cli = person_sign_in::Entity::find()
        .filter(person_sign_in::Column::EndedAt.is_null())
        .filter(person_sign_in::Column::ExpiresAt.gt(now.fixed_offset()))
        .filter(person_sign_in::Column::LastUsedAt.gt(session_idle_cutoff(
            now.timestamp_millis(),
            settings.cli_idle,
        )?))
        .count(db)
        .await?;
    let agent = agent_sign_in::Entity::find()
        .filter(agent_sign_in::Column::EndedAt.is_null())
        .filter(
            agent_sign_in::Column::RefreshExpiresAt
                .gt(now.fixed_offset())
                .or(agent_sign_in::Column::RunCodeExpiresAt.gt(now.fixed_offset())),
        )
        .count(db)
        .await?;
    Ok(browser + cli + agent)
}

/// Whether the ID is the account's browser session, not ended and used within `browser_idle`.
/// Before writing on the answer, lock the account with `lock_notification_account_in`.
pub async fn session_is_live_in(
    connection: &impl ConnectionTrait,
    account: Uuid,
    session: Uuid,
    browser_idle: Duration,
) -> Result<bool, InboundError> {
    // The read takes no clock, so it measures against the system's.
    let cutoff = session_idle_cutoff(Utc::now().timestamp_millis(), browser_idle)?;
    let row = SessionRepository::builder()
        .connection(connection)
        .build()
        .live_session(session, cutoff)
        .await?;
    Ok(row.is_some_and(|row| row.account_id == account))
}

/// Returns the IDs from `session_ids` not ended and used within `browser_idle` of `now`.
pub async fn live_sessions_in(
    connection: &impl ConnectionTrait,
    now: SystemTime,
    session_ids: &[Uuid],
    browser_idle: Duration,
) -> Result<HashSet<Uuid>, InboundError> {
    let now = unix_millis(now).map_err(anyhow::Error::from)?;
    let cutoff = session_idle_cutoff(now, browser_idle)?;
    Ok(SessionRepository::builder()
        .connection(connection)
        .build()
        .live_ids_in(session_ids, cutoff)
        .await?)
}

/// Whether the account started a recovery sign-in at or after `since`, ended or not, while its record is kept.
pub async fn signed_in_by_recovery_since_in(
    connection: &impl ConnectionTrait,
    account: Uuid,
    since: DateTime<Utc>,
) -> Result<bool, InboundError> {
    let millis = since.timestamp_millis();
    // Stored times use whole milliseconds; round sub-millisecond inputs up so earlier sign-ins never match.
    let rounded = if since.timestamp_subsec_nanos() % 1_000_000 != 0 {
        millis
            .checked_add(1)
            .ok_or_else(|| DbErr::Type(format!("Invalid stored Unix milliseconds: {millis}")))?
    } else {
        millis
    };
    let since = stored_time(rounded)?;
    Ok(SessionRepository::builder()
        .connection(connection)
        .build()
        .signed_in_with_since(account, RECOVERY_METHOD, since)
        .await?)
}

async fn live_account(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Option<AccountEmailRow>, DbErr> {
    Ok(AccountRepository::builder()
        .connection(tx)
        .build()
        .email_rows_by_ids(&[account_id])
        .await?
        .into_iter()
        .find(|row| !row.deleting))
}
