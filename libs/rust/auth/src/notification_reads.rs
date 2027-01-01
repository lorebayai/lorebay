use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};

use chrono::{DateTime, Utc};
use lorebay_core::{OrgRole, PersonIdentities, TenantError, require_live_tenant};
use lorebay_messages::{AccountLanguage, Locale};
use lorebay_types::Secret;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account;
use crate::repository::account::{AccountEmailRow, AccountRepository};
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;

/// The level of account email lookup requested for a notification delivery check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountEmailLookup {
    Status,
    VerifiedAddress,
}

/// One account status or verified-address read request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountEmailRead {
    pub account_id: Uuid,
    pub lookup: AccountEmailLookup,
}

/// Current account status or redacted verified email address for notification delivery.
#[derive(Clone)]
pub enum AccountEmailState {
    Active,
    Deleting,
    Gone,
    Unverified,
    Verified { address: Secret<String> },
}

impl Debug for AccountEmailState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Active => "Active",
            Self::Deleting => "Deleting",
            Self::Gone => "Gone",
            Self::Unverified => "Unverified",
            Self::Verified { .. } => "Verified { .. }",
        })
    }
}

impl PartialEq for AccountEmailState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Active, Self::Active)
            | (Self::Deleting, Self::Deleting)
            | (Self::Gone, Self::Gone)
            | (Self::Unverified, Self::Unverified) => true,
            (Self::Verified { address: left }, Self::Verified { address: right }) => {
                left.expose() == right.expose()
            }
            _ => false,
        }
    }
}

impl Eq for AccountEmailState {}

/// What a server's stops mean for an account that was ever stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountStop {
    /// The account works again, since it last started at `at`.
    Restarted {
        at: DateTime<Utc>,
    },
    Stopped,
}

/// Current live status and time zone of a single account for settings reads and writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveAccountStatus {
    Active { time_zone: String },
    Deleting,
    Gone,
    Stopped,
}

/// Locks a single account `FOR NO KEY UPDATE` and checks whether deletion has started.
pub async fn lock_notification_account_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<LiveAccountStatus, DbErr> {
    let account = AccountRepository::builder()
        .connection(tx)
        .build()
        .lock_for_no_key_update(account_id)
        .await?;
    live_account_status(tx, account).await
}

/// Bumps the account's display revision inside an open write transaction.
pub async fn raise_display_revision_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Option<i64>, DbErr> {
    AccountRepository::builder()
        .connection(tx)
        .build()
        .raise_display_revision(account_id)
        .await
}

/// Reads display revisions for existing accounts by ID.
pub async fn display_revisions_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>, DbErr> {
    use account::Column as C;
    let mut revisions = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        revisions.extend(
            account::Entity::find()
                .select_only()
                .columns([C::Id, C::DisplayRevision])
                .filter(C::Id.is_in(batch.iter().copied()))
                .into_tuple::<(Uuid, i64)>()
                .all(connection)
                .await?,
        );
    }
    Ok(revisions)
}

/// Reads a single account's live status and time zone without row locks (safe in read transactions).
pub async fn read_notification_account_in(
    connection: &impl ConnectionTrait,
    account_id: Uuid,
) -> Result<LiveAccountStatus, DbErr> {
    let account = AccountRepository::builder()
        .connection(connection)
        .build()
        .by_id(account_id)
        .await?;
    live_account_status(connection, account).await
}

/// Maps tenant person IDs to their linked account IDs, preserving historical links past person removal.
pub async fn notification_accounts_in(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, DbErr> {
    let ids = unique_ids(person_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let links = AccountPersonRepository::builder()
        .connection(connection)
        .build();
    let mut accounts = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        for row in links.accounts_by_persons(tenant_id, batch).await? {
            accounts.insert(row.person_id, row.account_id);
        }
    }
    Ok(accounts)
}

/// Resolves active people with live accounts in a live tenant, in the supplied snapshot.
pub async fn person_identities_in(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<PersonIdentities, DbErr> {
    match require_live_tenant(transaction, &tenant_id.to_string()).await {
        Ok(()) => {}
        Err(TenantError::NotFound) => return Ok(HashMap::new()),
        Err(TenantError::Database(error)) => return Err(error),
        Err(error) => return Err(DbErr::Custom(error.to_string())),
    }
    let ids = unique_ids(ids);
    let links = AccountPersonRepository::builder()
        .connection(transaction)
        .build();
    let mut identities = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        for (person, account, role) in links.person_identities(tenant_id, batch).await? {
            identities.insert(person, (account, role.as_deref().and_then(OrgRole::parse)));
        }
    }
    Ok(identities)
}

/// Reads each account's `(tenant_id, person_id)` links sorted by `(tenant_id, person_id)`.
pub async fn notification_tenant_links_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>, DbErr> {
    let ids = unique_ids(account_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let repository = AccountPersonRepository::builder()
        .connection(connection)
        .build();
    let mut links: HashMap<Uuid, Vec<(Uuid, Uuid)>> = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        for row in repository.links_by_accounts(batch).await? {
            links
                .entry(row.account_id)
                .or_default()
                .push((row.tenant_id, row.person_id));
        }
    }
    for pairs in links.values_mut() {
        pairs.sort_unstable();
    }
    Ok(links)
}

/// Returns the subset of accounts with an active deletion change record.
pub async fn deleting_accounts_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    let ids = unique_ids(account_ids);
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let changes = AccountChangeRepository::builder()
        .connection(connection)
        .build();
    let mut deleting = HashSet::new();
    for batch in ids.chunks(READ_BATCH) {
        deleting.extend(changes.deleting_by_accounts(batch).await?);
    }
    Ok(deleting)
}

/// Reads each existing account's profile time zone name.
pub async fn account_time_zones_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids = unique_ids(account_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let accounts = AccountRepository::builder().connection(connection).build();
    let mut zones = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        zones.extend(accounts.time_zones_by_ids(batch).await?);
    }
    Ok(zones)
}

/// Reads the stop of each account a server ever stopped; the others are left out.
pub async fn account_stops_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, AccountStop>, DbErr> {
    let accounts = AccountRepository::builder().connection(connection).build();
    let mut stops = HashMap::new();
    for batch in unique_ids(account_ids).chunks(READ_BATCH) {
        for (account_id, stopped_at, restarted_at) in accounts.stops_by_ids(batch).await? {
            let stop = match (stopped_at, restarted_at) {
                (Some(_), _) => AccountStop::Stopped,
                (None, Some(at)) => AccountStop::Restarted { at: at.to_utc() },
                (None, None) => continue,
            };
            stops.insert(account_id, stop);
        }
    }
    Ok(stops)
}

pub(crate) fn account_language_from(
    chosen: Option<&str>,
    detected: Option<&str>,
) -> AccountLanguage {
    AccountLanguage {
        language: chosen.and_then(Locale::from_tag),
        language_detected: detected.and_then(Locale::from_tag),
    }
}

/// Reads each existing account's chosen and detected language.
pub async fn account_languages_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, AccountLanguage>, DbErr> {
    let accounts = AccountRepository::builder().connection(connection).build();
    let mut languages = HashMap::new();
    for batch in unique_ids(account_ids).chunks(READ_BATCH) {
        for (account_id, chosen, detected) in accounts.languages_by_ids(batch).await? {
            let language = account_language_from(chosen.as_deref(), detected.as_deref());
            languages.insert(account_id, language);
        }
    }
    Ok(languages)
}

/// Reads each account's Personal `(tenant_id, person_id)` namespace link.
pub async fn personal_namespaces_in(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, (Uuid, Uuid)>, DbErr> {
    let ids = unique_ids(account_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let accounts = AccountRepository::builder().connection(connection).build();
    let mut namespaces = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        for (account_id, tenant_id, person_id) in accounts.personal_namespaces_by_ids(batch).await?
        {
            namespaces.insert(account_id, (tenant_id, person_id));
        }
    }
    Ok(namespaces)
}

/// Reads which of the tenants are Personal namespaces.
pub async fn personal_tenants_in(
    connection: &impl ConnectionTrait,
    tenant_ids: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    let accounts = AccountRepository::builder().connection(connection).build();
    let mut personal = HashSet::new();
    for batch in unique_ids(tenant_ids).chunks(READ_BATCH) {
        personal.extend(accounts.namespaces_among(batch).await?);
    }
    Ok(personal)
}

/// Reads explicit account state in one snapshot per batch, promoting duplicate lookups to verified addresses.
pub async fn account_email_states_in(
    connection: &impl ConnectionTrait,
    accounts: &[AccountEmailRead],
) -> Result<HashMap<Uuid, AccountEmailState>, DbErr> {
    let lookups = merged_lookups(accounts);
    if lookups.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = lookups.keys().copied().collect();
    let account_repo = AccountRepository::builder().connection(connection).build();
    let mut states = HashMap::with_capacity(ids.len());
    for batch in ids.chunks(READ_BATCH) {
        let mut rows: HashMap<Uuid, AccountEmailRow> = account_repo
            .email_rows_by_ids(batch)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
        for &account_id in batch {
            let state = email_state_for_row(rows.remove(&account_id), lookups[&account_id]);
            states.insert(account_id, state);
        }
    }
    Ok(states)
}

/// Reads one keyset page of account IDs strictly after `after` in ascending ID order.
pub async fn account_ids_page_in(
    connection: &impl ConnectionTrait,
    after: Option<Uuid>,
    limit: u64,
) -> Result<Vec<Uuid>, DbErr> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    AccountRepository::builder()
        .connection(connection)
        .build()
        .ids_page(after, limit)
        .await
}

/// Locks live accounts in ascending ID order with `FOR KEY SHARE` on Postgres and returns their time zones.
pub async fn lock_live_accounts_key_share_in(
    transaction: &DatabaseTransaction,
    account_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let ids = unique_ids(account_ids);
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let accounts = AccountRepository::builder().connection(transaction).build();
    let mut locked = BTreeMap::new();
    for batch in ids.chunks(READ_BATCH) {
        locked.extend(accounts.lock_key_share_time_zones(batch).await?);
    }
    Ok(locked)
}

/// Reads display names by ID for agents across all tenants.
pub async fn agent_names_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let ids = unique_ids(ids);
    let agents = AgentRepository::builder().connection(connection).build();
    let mut names = BTreeMap::new();
    for batch in ids.chunks(READ_BATCH) {
        names.extend(agents.names_by_ids(batch).await?);
    }
    Ok(names)
}

/// Reads the vendor code of each ID that names an agent or an agent sign-in, across all tenants.
pub async fn tool_codes_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids = unique_ids(ids);
    let agents = AgentRepository::builder().connection(connection).build();
    let sign_ins = AgentSignInRepository::builder()
        .connection(connection)
        .build();
    let mut codes = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        codes.extend(agents.vendor_codes_by_ids(batch).await?);
        codes.extend(sign_ins.vendor_codes_by_ids(batch).await?);
    }
    Ok(codes)
}

/// Reads each agent's person ID by agent ID, across all tenants.
pub async fn agent_sponsors_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, DbErr> {
    let ids = unique_ids(ids);
    let agents = AgentRepository::builder().connection(connection).build();
    let mut sponsors = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        sponsors.extend(agents.sponsors_by_ids(batch).await?);
    }
    Ok(sponsors)
}

/// Reads sign-in display names (agent tool names and person sign-in device names) by ID.
pub async fn sign_in_names_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbErr> {
    let ids = unique_ids(ids);
    let agent_sign_ins = AgentSignInRepository::builder()
        .connection(connection)
        .build();
    let person_sign_ins = PersonSignInRepository::builder()
        .connection(connection)
        .build();
    let mut names = BTreeMap::new();
    for batch in ids.chunks(READ_BATCH) {
        names.extend(agent_sign_ins.tool_names_by_ids(batch).await?);
    }
    let remaining: Vec<_> = ids
        .into_iter()
        .filter(|id| !names.contains_key(id))
        .collect();
    for batch in remaining.chunks(READ_BATCH) {
        names.extend(person_sign_ins.device_names_by_ids(batch).await?);
    }
    Ok(names)
}

const READ_BATCH: usize = 500;

fn unique_ids(ids: &[Uuid]) -> Vec<Uuid> {
    ids.iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn merged_lookups(accounts: &[AccountEmailRead]) -> BTreeMap<Uuid, AccountEmailLookup> {
    let mut lookups = BTreeMap::new();
    for read in accounts {
        lookups
            .entry(read.account_id)
            .and_modify(|existing| {
                if read.lookup == AccountEmailLookup::VerifiedAddress {
                    *existing = AccountEmailLookup::VerifiedAddress;
                }
            })
            .or_insert(read.lookup);
    }
    lookups
}

fn email_state_for_row(
    row: Option<AccountEmailRow>,
    lookup: AccountEmailLookup,
) -> AccountEmailState {
    let Some(row) = row else {
        return AccountEmailState::Gone;
    };
    if row.deleting {
        return AccountEmailState::Deleting;
    }
    match lookup {
        AccountEmailLookup::Status => AccountEmailState::Active,
        AccountEmailLookup::VerifiedAddress => match (row.email, row.email_verified_at) {
            (Some(address), Some(_)) => AccountEmailState::Verified {
                address: Secret::from(address),
            },
            _ => AccountEmailState::Unverified,
        },
    }
}

async fn live_account_status(
    connection: &impl ConnectionTrait,
    account: Option<account::Model>,
) -> Result<LiveAccountStatus, DbErr> {
    let Some(account) = account else {
        return Ok(LiveAccountStatus::Gone);
    };
    let deleting = AccountChangeRepository::builder()
        .connection(connection)
        .build()
        .deletion_by_account(account.id)
        .await?
        .is_some();
    if deleting {
        return Ok(LiveAccountStatus::Deleting);
    }
    if account.stopped_at.is_some() {
        return Ok(LiveAccountStatus::Stopped);
    }
    Ok(LiveAccountStatus::Active {
        time_zone: account.time_zone,
    })
}
