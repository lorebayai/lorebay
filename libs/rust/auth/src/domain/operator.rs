use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use anyhow::{Result, anyhow, ensure};
use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    ACCOUNT_EXPORTED, LibraryState, RecordRef, Refs, Tenant, WriteOperation, tenants_by_id,
};
use lorebay_database::Database;
use lorebay_messages::{AccountLanguage, Locale};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones, guard_tombstones};
use lorebay_types::HashKey;
use sea_orm::{ActiveEnum, ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::operator_org::{OrgObjectorsHook, org_objectors_in};
use crate::domain::access::AccessError;
use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::refuse_deleted_account;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, agent_sign_in, oauth_client, operator_act, person_sign_in};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::{AccountChangeKind, AccountChangeRepository};
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_person::{AccountOrgPersonRow, AccountPersonRepository};
use crate::repository::account_previous_email::AccountPreviousEmailRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::appearance::AppearanceRepository;
use crate::repository::device::DeviceRepository;
use crate::repository::operator_act::OperatorActRepository;
pub use crate::repository::operator_act::{OperatorActState, OperatorCommand};
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::session::SessionRepository;
use crate::sign_up_policy::{address_key, normalized_address};

/// Event metadata key carrying the originating operator act UUID.
pub const OPERATOR_ACT_METADATA_KEY: &str = "operator_act";

/// A recorded operator act returned by `act list`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OperatorAct {
    pub id: Uuid,
    pub command: String,
    pub account_id: Option<Uuid>,
    pub tenant_id: Option<Uuid>,
    pub proof_one: Option<String>,
    pub proof_two: Option<String>,
    pub message_hash: Option<String>,
    pub target_kind: Option<String>,
    pub target_id: Option<Uuid>,
    pub field: Option<String>,
    pub by_name: String,
    pub reason: String,
    pub state: String,
    pub wait_started_at: Option<DateTime<Utc>>,
    pub used_at: Option<DateTime<Utc>>,
    pub decided_by_name: Option<String>,
    pub decided_reason: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Name and reason shown for an `operator` actor in an org's audit log.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperatorActActor {
    pub name: String,
    pub reason: String,
}

/// Input to start (or retrieve an existing waiting) account close act.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StartCloseInput {
    pub account_id: Uuid,
    pub expected_email_key: Option<String>,
    pub proof_one: String,
    pub proof_two: String,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

/// Outcome of `start_account_close`.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StartedClose {
    pub act: OperatorAct,
    pub created: bool,
    pub email: String,
    pub language: AccountLanguage,
}

/// Input to cancel a waiting operator act.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CancelActInput {
    pub act_id: Uuid,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

/// Verified account identity pinned when an export starts and rechecked in B and C.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountExportBinding {
    pub account_id: Uuid,
    pub email: String,
    pub email_key: String,
}

/// Input to record an export attempt before reading or writing the file.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordExportInput {
    pub account_id: Uuid,
    pub expected_email_key: Option<String>,
    pub proof_one: String,
    pub proof_two: String,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

/// Allowlisted auth records exported for one account.
#[derive(Clone, Debug)]
pub struct AccountExportCore {
    pub account: ExportedAccount,
    pub addresses: Vec<ExportedAddress>,
    pub linked_sign_ins: Vec<ExportedLinkedSignIn>,
    pub sessions: Vec<ExportedSession>,
    pub devices: Vec<ExportedDevice>,
    pub cli_sign_ins: Vec<ExportedCliSignIn>,
    pub agent_sign_ins: Vec<ExportedAgentSignIn>,
    pub appearance: Option<ExportedAppearance>,
    pub orgs: Vec<ExportedOrg>,
    pub language: AccountLanguage,
    pub time_zone: String,
    /// Live tenants that supplied fields in this snapshot; rechecked against tombstones on finish.
    pub live_tenants: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedAccount {
    pub id: Uuid,
    pub name: String,
    pub namespace_id: Uuid,
    pub username: Option<String>,
    pub created_at: DateTime<Utc>,
    pub username_confirmed_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedAddress {
    pub address: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedLinkedSignIn {
    pub id: Uuid,
    pub issuer: String,
    pub subject: String,
    pub provider: Option<String>,
    pub address: Option<String>,
    pub linked_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedSession {
    pub id: Uuid,
    pub method: String,
    pub signed_in_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub end_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedDevice {
    pub browser: Option<String>,
    pub system: Option<String>,
    pub first_signed_in_at: DateTime<Utc>,
    pub last_signed_in_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedCliSignIn {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub device_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedAgentSignIn {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub client_id: Option<Uuid>,
    pub client_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedAppearance {
    pub theme: String,
    pub motion: String,
    pub text: String,
    pub underline_links: bool,
    pub single_key_shortcuts: bool,
    pub time_zone_offered: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedOrg {
    pub tenant_id: Uuid,
    pub slug: Option<String>,
    pub person_id: Uuid,
    pub name: Option<String>,
    pub role: Option<String>,
    pub state: &'static str,
}

/// Resolves an account UUID or verified email address; refuses anything else.
pub async fn resolve_account_target(
    database: &Database,
    hash_key: &HashKey,
    target: &str,
) -> Result<(Uuid, Option<String>)> {
    let trimmed = target.trim();
    if let Ok(id) = Uuid::parse_str(trimmed) {
        return Ok((id, None));
    }
    if trimmed.contains('@') {
        let normalized = normalized_address(trimmed)
            .ok_or_else(|| anyhow!("account target is not a valid email address"))?;
        let key = address_key(hash_key, &normalized);
        let account = AccountRepository::builder()
            .connection(database.connection())
            .build()
            .by_verified_email_key(&key)
            .await?
            .ok_or_else(|| anyhow!("no verified account matches that email address"))?;
        return Ok((account.id, Some(key)));
    }
    Err(anyhow!(
        "account target must be a UUID or verified email address"
    ))
}

/// Write A: locks the account and changes, verifies eligibility, and records a `started` act.
pub async fn record_export(
    database: &Database,
    library: &LibraryState,
    input: RecordExportInput,
) -> Result<(Uuid, AccountExportBinding)> {
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    let tx = database.begin_write().await?;
    let outcome = async {
        let account = lock_account_for_operator(
            &tx,
            input.account_id,
            OperatorCommand::AccountExport,
            input.expected_email_key.as_deref(),
            None,
        )
        .await?;
        let (email, email_key) = verified_email(&account)?;
        let id = Uuid::now_v7();
        OperatorActRepository::builder()
            .connection(&tx)
            .build()
            .insert(operator_act::ActiveModel {
                field: Set(None),
                target_id: Set(None),
                target_kind: Set(None),
                id: Set(id),
                command: Set(OperatorCommand::AccountExport.to_value()),
                account_id: Set(Some(account.id)),
                proof_one: Set(Some(input.proof_one)),
                proof_two: Set(Some(input.proof_two)),
                message_hash: Set(None),
                lease_id: Set(None),
                lease_until: Set(None),
                tenant_id: Set(None),
                by_name: Set(input.by_name),
                reason: Set(input.reason),
                state: Set(OperatorActState::Started.to_value()),
                email_key: Set(None),
                wait_started_at: Set(None),
                used_at: Set(None),
                decided_by_name: Set(None),
                decided_reason: Set(None),
                decided_at: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .await?;
        let record = account_scoped_record(
            WriteOperation::AddAccountEvent,
            account.id,
            "operator_act",
            id,
        );
        let binding = AccountExportBinding {
            account_id: account.id,
            email,
            email_key,
        };
        Ok::<_, anyhow::Error>(PreparedWrite::records((id, binding), vec![record]))
    }
    .await;
    finish_write(library, tx, outcome, "operator export start").await
}

/// Read B: rechecks eligibility and binding, then collects allowlisted records in the snapshot.
pub async fn read_account_export_in(
    tx: &DatabaseTransaction,
    binding: &AccountExportBinding,
    now: SystemTime,
) -> Result<AccountExportCore> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    let account = AccountRepository::builder()
        .connection(tx)
        .build()
        .by_id(binding.account_id)
        .await?
        .ok_or_else(|| anyhow!("account no longer exists"))?;
    let deleting = AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .deletion_by_account(binding.account_id)
        .await?
        .is_some();
    ensure!(!deleting, "account is being deleted");
    check_eligibility(
        &account,
        OperatorCommand::AccountExport,
        None,
        Some(binding),
    )?;
    let language = AccountLanguage {
        language: account.language.as_deref().and_then(Locale::from_tag),
        language_detected: account
            .language_detected
            .as_deref()
            .and_then(Locale::from_tag),
    };
    let time_zone = account.time_zone.clone();
    let addresses = read_addresses(tx, &account, now).await?;
    let linked_sign_ins = read_linked_sign_ins(tx, account.id).await?;
    let sessions = read_sessions(tx, account.id).await?;
    let devices = read_devices(tx, account.id).await?;
    let appearance = read_appearance(tx, account.id).await?;
    let (username, orgs, cli_sign_ins, agent_sign_ins, live_tenants) =
        read_tenant_records(tx, account.id, account.namespace_tenant_id).await?;
    Ok(AccountExportCore {
        account: ExportedAccount {
            id: account.id,
            name: account.name,
            namespace_id: account.namespace_tenant_id,
            username,
            created_at: account.created_at.to_utc(),
            username_confirmed_at: account.username_confirmed_at.map(|t| t.to_utc()),
        },
        addresses,
        linked_sign_ins,
        sessions,
        devices,
        cli_sign_ins,
        agent_sign_ins,
        appearance,
        orgs,
        language,
        time_zone,
        live_tenants,
    })
}

/// Input for Write C (`finish_export`), including live tenant IDs that supplied fields in Read B.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FinishExportInput {
    pub act_id: Uuid,
    pub binding: AccountExportBinding,
    pub live_tenants: Vec<Uuid>,
    pub now: SystemTime,
}

/// Write C: rechecks eligibility, binding, and live tenants, marks the act `done`, and appends `account.exported`.
pub async fn finish_export(
    database: &Database,
    library: &LibraryState,
    input: FinishExportInput,
) -> Result<()> {
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    let tx = database.begin_write().await?;
    let outcome = async {
        lock_account_for_operator(
            &tx,
            input.binding.account_id,
            OperatorCommand::AccountExport,
            None,
            Some(&input.binding),
        )
        .await?;
        guard_live_tenants(&tx, &input.live_tenants).await?;
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let row = acts
            .lock_for_update(input.act_id)
            .await?
            .ok_or_else(|| anyhow!("operator act no longer exists"))?;
        ensure!(
            row.account_id == Some(input.binding.account_id),
            "operator act belongs to a different account"
        );
        let started = OperatorActState::Started.to_value();
        ensure!(row.state == started, "operator act is not in started state");
        let mut active = row.into_active_model();
        active.state = Set(OperatorActState::Done.to_value());
        active.updated_at = Set(now);
        acts.update(active).await?;

        let mut record = account_scoped_record(
            WriteOperation::AddAccountEvent,
            input.binding.account_id,
            "operator_act",
            input.act_id,
        );
        record.event_kind = Some(ACCOUNT_EXPORTED);
        record.refs = vec![
            Refs::builder()
                .record(Some(
                    RecordRef::builder()
                        .kind("operator_act")
                        .id(input.act_id)
                        .build(),
                ))
                .build(),
        ];
        record
            .metadata
            .insert("operator_act".into(), serde_json::json!(input.act_id));
        record.occurred_at = Some(now.to_utc());
        Ok::<_, anyhow::Error>(PreparedWrite::records((), vec![record]))
    }
    .await;
    finish_write(library, tx, outcome, "operator export").await
}

async fn guard_live_tenants(tx: &DatabaseTransaction, live_tenants: &[Uuid]) -> Result<()> {
    if live_tenants.is_empty() {
        return Ok(());
    }
    let scopes: Vec<_> = live_tenants
        .iter()
        .map(|&id| Scope::builder().kind(ScopeKind::Tenant).id(id).build())
        .collect();
    guard_tombstones(tx, scopes.iter().copied()).await?;
    let erased = covering_tombstones(tx, &scopes).await?;
    ensure!(
        erased.iter().all(|row| row.cause == ErasureCause::Removal),
        "an organization included in the export was deleted during export"
    );
    Ok(())
}

/// Starts a waiting `account_close` act, or returns the existing waiting act without creating a second one.
/// Stopped accounts are allowed; unverified or deleting accounts are refused.
pub async fn start_account_close(
    database: &Database,
    library: &LibraryState,
    input: StartCloseInput,
) -> Result<StartedClose> {
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    let tx = database.begin_write().await?;
    let outcome = async {
        let account = lock_account_for_operator(
            &tx,
            input.account_id,
            OperatorCommand::AccountClose,
            input.expected_email_key.as_deref(),
            None,
        )
        .await?;
        let (email, email_key) = verified_email(&account)?;
        let language = account_language(&account);
        let acts = OperatorActRepository::builder().connection(&tx).build();
        if let Some(existing) = acts
            .lock_waiting_for_account(account.id, OperatorCommand::AccountClose)
            .await?
        {
            return Ok::<_, anyhow::Error>(PreparedWrite::empty(StartedClose {
                act: map_act(existing),
                created: false,
                email,
                language,
            }));
        }
        let inserted = insert_waiting_close(&acts, account.id, email_key, input, now).await?;
        Ok(PreparedWrite::empty(StartedClose {
            act: map_act(inserted),
            created: true,
            email,
            language,
        }))
    }
    .await;
    finish_write(library, tx, outcome, "operator account close start").await
}

async fn insert_waiting_close(
    acts: &OperatorActRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
    email_key: String,
    input: StartCloseInput,
    now: DateTime<FixedOffset>,
) -> Result<operator_act::Model, DbErr> {
    acts.insert(operator_act::ActiveModel {
        field: Set(None),
        target_id: Set(None),
        target_kind: Set(None),
        id: Set(Uuid::now_v7()),
        command: Set(OperatorCommand::AccountClose.to_value()),
        account_id: Set(Some(account_id)),
        proof_one: Set(Some(input.proof_one)),
        proof_two: Set(Some(input.proof_two)),
        message_hash: Set(None),
        lease_id: Set(None),
        lease_until: Set(None),
        tenant_id: Set(None),
        by_name: Set(input.by_name),
        reason: Set(input.reason),
        state: Set(OperatorActState::Waiting.to_value()),
        email_key: Set(Some(email_key)),
        wait_started_at: Set(None),
        used_at: Set(None),
        decided_by_name: Set(None),
        decided_reason: Set(None),
        decided_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    })
    .await
}

/// Records the wait start once the close notice email is accepted by the notifier.
pub async fn mark_close_mailed(
    database: &Database,
    library: &LibraryState,
    act_id: Uuid,
    now: SystemTime,
) -> Result<OperatorAct> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    let tx = database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let row = acts
            .lock_for_update(act_id)
            .await?
            .ok_or_else(|| anyhow!("operator act no longer exists"))?;
        let updated =
            if row.state == OperatorActState::Waiting.to_value() && row.wait_started_at.is_none() {
                let mut active = row.into_active_model();
                active.wait_started_at = Set(Some(now));
                active.updated_at = Set(now);
                acts.update(active).await?
            } else {
                row
            };
        Ok::<_, anyhow::Error>(PreparedWrite::empty(map_act(updated)))
    }
    .await;
    finish_write(library, tx, outcome, "operator account close mailed").await
}

/// Cancels a waiting operator act, storing the cancelling operator's name, reason and time.
pub async fn cancel_operator_act(
    database: &Database,
    library: &LibraryState,
    input: CancelActInput,
) -> Result<OperatorAct> {
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    let tx = database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let row = acts
            .lock_for_update(input.act_id)
            .await?
            .ok_or_else(|| anyhow!("operator act does not exist"))?;
        ensure!(
            row.state == OperatorActState::Waiting.to_value(),
            "operator act is not waiting"
        );
        let mut active = row.into_active_model();
        active.state = Set(OperatorActState::Cancelled.to_value());
        active.decided_by_name = Set(Some(input.by_name));
        active.decided_reason = Set(Some(input.reason));
        active.decided_at = Set(Some(now));
        active.updated_at = Set(now);
        Ok::<_, anyhow::Error>(PreparedWrite::empty(map_act(acts.update(active).await?)))
    }
    .await;
    finish_write(library, tx, outcome, "operator act cancel").await
}

/// Reads an operator act without locking (used to learn `account_id` before locking in canonical order).
pub async fn find_operator_act(database: &Database, act_id: Uuid) -> Result<Option<OperatorAct>> {
    Ok(OperatorActRepository::builder()
        .connection(database.connection())
        .build()
        .by_id(act_id)
        .await?
        .map(map_act))
}

/// Cancels every waiting operator act inside a restore-release write transaction.
pub async fn cancel_waiting_operator_acts_in(
    tx: &DatabaseTransaction,
    now: SystemTime,
) -> Result<u64, DbErr> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    OperatorActRepository::builder()
        .connection(tx)
        .build()
        .cancel_waiting(now, RESTORE_RELEASE_ACTOR, RESTORE_RELEASE_REASON)
        .await
}

/// Cancels waiting account and org-owner acts after an email address change, preserving the original `email_key`.
/// Caller must hold an `account` row lock first.
pub(crate) async fn invalidate_waiting_acts_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    now: SystemTime,
) -> Result<(), DbErr> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    OperatorActRepository::builder()
        .connection(tx)
        .build()
        .cancel_waiting_for_account(account_id, now, EMAIL_CHANGE_ACTOR, EMAIL_CHANGE_REASON)
        .await?;
    Ok(())
}

/// Commits waiting-act use markers before accepting a session or CLI use.
/// Fails on lock timeout or write error so an unrecorded use cannot allow deletion.
pub(crate) async fn record_act_use(
    database: &Database,
    account_id: Uuid,
    now: SystemTime,
    org_objectors: Option<&OrgObjectorsHook>,
) -> Result<(), AccessError> {
    let tx = database.begin_write().await?;
    let outcome = async {
        let locked = AccountRepository::builder()
            .connection(&tx)
            .build()
            .lock_key_share(account_id)
            .await?;
        if locked.is_none() {
            return Err(AccessError::AccountDeleted);
        }
        refuse_deleted_account(&tx, account_id).await?;
        mark_waiting_acts_used_in(&tx, account_id, now, org_objectors).await?;
        Ok::<_, AccessError>(())
    }
    .await;
    match outcome {
        Ok(()) => {
            database.commit_write(tx).await?;
            Ok(())
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

/// Marks waiting acts objected to by `account_id` as used. Caller must hold an `account` row lock first.
pub(crate) async fn mark_waiting_acts_used_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    now: SystemTime,
    hook: Option<&OrgObjectorsHook>,
) -> Result<(), DbErr> {
    let now = DateTime::<Utc>::from(now).fixed_offset();
    let acts = OperatorActRepository::builder().connection(tx).build();
    acts.mark_waiting_close_used(account_id, now).await?;
    for act in acts.unmarked_org_acts(account_id).await? {
        let command = if act.command == OperatorCommand::OrgOwner.to_value() {
            OperatorCommand::OrgOwner
        } else if act.command == OperatorCommand::OrgDelete.to_value() {
            OperatorCommand::OrgDelete
        } else {
            continue;
        };
        if let Some(tenant) = act.tenant_id {
            // Host objectors depend on its own role rows, so each act needs its hook read.
            let objectors = org_objectors_in(hook, tx, command, tenant)
                .await
                .map_err(|error| DbErr::Custom(error.to_string()))?;
            if objectors.contains(&account_id) {
                acts.mark_org_act_used(act.id, now).await?;
            }
        }
    }
    Ok(())
}

/// Avoids a tracking write when no unmarked account or linked-org act exists.
pub(crate) async fn has_unmarked_waiting_act_in<C: ConnectionTrait>(
    connection: &C,
    account_id: Uuid,
) -> Result<bool, DbErr> {
    let acts = OperatorActRepository::builder()
        .connection(connection)
        .build();
    Ok(acts.has_unmarked_waiting_close(account_id).await?
        || !acts.unmarked_org_acts(account_id).await?.is_empty())
}

/// Lists all recorded operator acts in ID order.
pub async fn list_operator_acts(database: &Database) -> Result<Vec<OperatorAct>> {
    let rows = OperatorActRepository::builder()
        .connection(database.connection())
        .build()
        .list_all()
        .await?;
    Ok(rows.into_iter().map(map_act).collect())
}

pub(super) fn map_act(row: operator_act::Model) -> OperatorAct {
    OperatorAct {
        id: row.id,
        command: row.command,
        account_id: row.account_id,
        tenant_id: row.tenant_id,
        proof_one: row.proof_one,
        proof_two: row.proof_two,
        message_hash: row.message_hash,
        target_kind: row.target_kind,
        target_id: row.target_id,
        field: row.field,
        by_name: row.by_name,
        reason: row.reason,
        state: row.state,
        wait_started_at: row.wait_started_at.map(|t| t.to_utc()),
        used_at: row.used_at.map(|t| t.to_utc()),
        decided_by_name: row.decided_by_name,
        decided_reason: row.decided_reason,
        decided_at: row.decided_at.map(|t| t.to_utc()),
        created_at: row.created_at.to_utc(),
        updated_at: row.updated_at.to_utc(),
    }
}

pub(super) fn account_language(account: &account::Model) -> AccountLanguage {
    AccountLanguage {
        language: account.language.as_deref().and_then(Locale::from_tag),
        language_detected: account
            .language_detected
            .as_deref()
            .and_then(Locale::from_tag),
    }
}

/// Batch-loads audit actor name/reason pairs (using `decided_*` only for finished acts).
pub async fn operator_act_actors_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, OperatorActActor>, DbErr> {
    let rows = OperatorActRepository::builder()
        .connection(connection)
        .build()
        .actor_rows_by_ids(ids)
        .await?;
    let finished = OperatorActState::Finished.to_value();
    Ok(rows
        .into_iter()
        .map(|row| {
            let (name, reason) = if row.state == finished {
                (
                    row.decided_by_name.unwrap_or(row.by_name),
                    row.decided_reason.unwrap_or(row.reason),
                )
            } else {
                (row.by_name, row.reason)
            };
            (row.id, OperatorActActor { name, reason })
        })
        .collect())
}

/// Batch-loads operator act reasons scoped to `account_id` for rendering Inbox notices.
pub async fn operator_act_reasons_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>> {
    Ok(OperatorActRepository::builder()
        .connection(tx)
        .build()
        .reasons_for_account(account_id, ids)
        .await?)
}

const EMAIL_CHANGE_ACTOR: &str = "email_change";
const EMAIL_CHANGE_REASON: &str = "Verified email address changed.";
const RESTORE_RELEASE_ACTOR: &str = "restore_release";
const RESTORE_RELEASE_REASON: &str = "Cancelled when a restored database was released.";

async fn lock_account_for_operator(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    command: OperatorCommand,
    expected_email_key: Option<&str>,
    binding: Option<&AccountExportBinding>,
) -> Result<account::Model> {
    let account = AccountRepository::builder()
        .connection(tx)
        .build()
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or_else(|| anyhow!("account does not exist"))?;
    refuse_deleting_account_in(tx, account_id).await?;
    check_eligibility(&account, command, expected_email_key, binding)?;
    Ok(account)
}

pub(super) fn check_eligibility(
    account: &account::Model,
    command: OperatorCommand,
    expected_email_key: Option<&str>,
    binding: Option<&AccountExportBinding>,
) -> Result<()> {
    if command != OperatorCommand::AccountClose {
        ensure!(account.stopped_at.is_none(), "account is stopped");
    }
    let (email, email_key) = verified_email(account)?;
    if let Some(expected) = expected_email_key {
        ensure!(
            email_key == expected,
            "account verified address changed before operator act started"
        );
    }
    if let Some(binding) = binding {
        ensure!(
            account.id == binding.account_id
                && email == binding.email
                && email_key == binding.email_key,
            "account verified address changed during export"
        );
    }
    Ok(())
}

pub(super) fn verified_email(account: &account::Model) -> Result<(String, String)> {
    ensure!(
        account.email_verified_at.is_some(),
        "account has no verified email address"
    );
    let email = account
        .email
        .clone()
        .ok_or_else(|| anyhow!("account has no email address"))?;
    let email_key = account
        .email_key
        .clone()
        .ok_or_else(|| anyhow!("account has no email key"))?;
    Ok((email, email_key))
}

async fn read_addresses(
    tx: &DatabaseTransaction,
    account: &account::Model,
    now: DateTime<FixedOffset>,
) -> Result<Vec<ExportedAddress>> {
    let mut out = Vec::new();
    if let Some(address) = &account.email {
        out.push(ExportedAddress {
            address: address.clone(),
            kind: "current",
            started_at: None,
            expires_at: None,
            recorded_at: account.email_verified_at.map(|t| t.to_utc()),
        });
    }
    if let Some(pending) = AccountEmailChangeRepository::builder()
        .connection(tx)
        .build()
        .live_by_account(account.id, now)
        .await?
    {
        out.push(ExportedAddress {
            address: pending.new_address,
            kind: "pending",
            started_at: Some(pending.started_at.to_utc()),
            expires_at: Some(pending.expires_at.to_utc()),
            recorded_at: None,
        });
    }
    for prev in AccountPreviousEmailRepository::builder()
        .connection(tx)
        .build()
        .all_by_account(account.id)
        .await?
    {
        out.push(ExportedAddress {
            address: prev.address,
            kind: "previous",
            started_at: None,
            expires_at: None,
            recorded_at: Some(prev.created_at.to_utc()),
        });
    }
    Ok(out)
}

async fn read_linked_sign_ins(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Vec<ExportedLinkedSignIn>> {
    let rows = AccountIdentityRepository::builder()
        .connection(tx)
        .build()
        .by_account(account_id)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedLinkedSignIn {
            id: row.id,
            issuer: row.issuer,
            subject: row.subject,
            provider: row.provider,
            address: row.address,
            linked_at: row.linked_at.to_utc(),
        })
        .collect())
}

async fn read_sessions(tx: &DatabaseTransaction, account_id: Uuid) -> Result<Vec<ExportedSession>> {
    let rows = SessionRepository::builder()
        .connection(tx)
        .build()
        .all_by_account(account_id)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedSession {
            id: row.id,
            method: row.method,
            signed_in_at: row.signed_in_at.to_utc(),
            last_used_at: row.last_used_at.to_utc(),
            ended_at: row.ended_at.map(|t| t.to_utc()),
            end_reason: row.end_reason,
        })
        .collect())
}

async fn read_devices(tx: &DatabaseTransaction, account_id: Uuid) -> Result<Vec<ExportedDevice>> {
    let rows = DeviceRepository::builder()
        .connection(tx)
        .build()
        .all_by_account(account_id)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedDevice {
            browser: row.browser,
            system: row.system,
            first_signed_in_at: row.first_signed_in_at.to_utc(),
            last_signed_in_at: row.last_signed_in_at.to_utc(),
        })
        .collect())
}

async fn read_appearance(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Option<ExportedAppearance>> {
    let row = AppearanceRepository::builder()
        .connection(tx)
        .build()
        .by_account(account_id)
        .await?;
    Ok(row.map(|row| ExportedAppearance {
        theme: row.theme,
        motion: row.motion,
        text: row.text,
        underline_links: row.underline_links,
        single_key_shortcuts: row.single_key_shortcuts,
        time_zone_offered: row.time_zone_offered,
        created_at: row.created_at.to_utc(),
        updated_at: row.updated_at.to_utc(),
    }))
}

type TenantRecords = (
    Option<String>,
    Vec<ExportedOrg>,
    Vec<ExportedCliSignIn>,
    Vec<ExportedAgentSignIn>,
    Vec<Uuid>,
);

async fn read_tenant_records(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    namespace_id: Uuid,
) -> Result<TenantRecords> {
    let links = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .account_org_people(account_id)
        .await?;
    let cli_rows = PersonSignInRepository::builder()
        .connection(tx)
        .build()
        .all_by_account(account_id)
        .await?;
    let agent_rows = AgentSignInRepository::builder()
        .connection(tx)
        .build()
        .for_account_with_client(account_id)
        .await?;
    let mut ids = HashSet::from([namespace_id.to_string()]);
    ids.extend(links.iter().map(|l| l.tenant_id.to_string()));
    ids.extend(cli_rows.iter().map(|r| r.tenant_id.to_string()));
    ids.extend(agent_rows.iter().map(|(r, _)| r.tenant_id.to_string()));
    let id_list: Vec<_> = ids.into_iter().collect();
    let tenants = tenants_by_id(tx, &id_list).await?;
    let mut live_tenants: Vec<Uuid> = tenants.keys().filter_map(|id| id.parse().ok()).collect();
    live_tenants.sort_unstable();
    let username = tenants
        .get(&namespace_id.to_string())
        .map(|tenant| tenant.slug.clone());
    let orgs = map_orgs(links, namespace_id, &tenants);
    let cli_sign_ins = map_cli_sign_ins(cli_rows, &tenants);
    let agent_sign_ins = map_agent_sign_ins(agent_rows, &tenants);
    Ok((username, orgs, cli_sign_ins, agent_sign_ins, live_tenants))
}

fn map_cli_sign_ins(
    rows: Vec<person_sign_in::Model>,
    tenants: &HashMap<String, Tenant>,
) -> Vec<ExportedCliSignIn> {
    rows.into_iter()
        .map(|row| {
            let live = tenants.contains_key(&row.tenant_id.to_string());
            ExportedCliSignIn {
                id: row.id,
                tenant_id: row.tenant_id,
                person_id: row.person_id,
                device_name: live.then_some(row.device_name),
                created_at: row.created_at.to_utc(),
                last_used_at: row.last_used_at.to_utc(),
                expires_at: row.expires_at.to_utc(),
                ended_at: row.ended_at.map(|t| t.to_utc()),
            }
        })
        .collect()
}

fn map_agent_sign_ins(
    rows: Vec<(agent_sign_in::Model, Option<oauth_client::Model>)>,
    tenants: &HashMap<String, Tenant>,
) -> Vec<ExportedAgentSignIn> {
    rows.into_iter()
        .map(|(row, client)| {
            let live = tenants.contains_key(&row.tenant_id.to_string());
            ExportedAgentSignIn {
                id: row.id,
                tenant_id: row.tenant_id,
                client_id: live.then(|| client.as_ref().map(|c| c.client_id)).flatten(),
                client_name: live.then(|| client.map(|c| c.client_name)).flatten(),
                created_at: row.created_at.to_utc(),
                last_used_at: row.last_used_at.map(|t| t.to_utc()),
                ended_at: row.ended_at.map(|t| t.to_utc()),
            }
        })
        .collect()
}

fn map_orgs(
    links: Vec<AccountOrgPersonRow>,
    namespace_id: Uuid,
    tenants: &HashMap<String, Tenant>,
) -> Vec<ExportedOrg> {
    links
        .into_iter()
        .filter(|link| link.tenant_id != namespace_id)
        .map(|link| {
            let tenant = tenants.get(&link.tenant_id.to_string());
            let (state, active) = if tenant.is_none() {
                ("tenant_deleting", false)
            } else if link.removed_at.is_some() {
                ("removed", false)
            } else {
                ("active", true)
            };
            ExportedOrg {
                tenant_id: link.tenant_id,
                slug: tenant.map(|t| t.slug.clone()),
                person_id: link.person_id,
                name: tenant.and(link.name),
                role: active.then_some(link.role).flatten(),
                state,
            }
        })
        .collect()
}

pub(super) async fn refuse_deleting_account_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<()> {
    let changes = AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .lock_by_account(account_id)
        .await?;
    let deletion = AccountChangeKind::Deletion.to_value();
    ensure!(
        !changes.iter().any(|change| change.kind == deletion),
        "account is being deleted"
    );
    Ok(())
}
