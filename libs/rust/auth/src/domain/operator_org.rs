use std::collections::HashSet;
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, FixedOffset, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{OrgRole, TenantKind, Write, lock_tenant_for_person_change, person_by_id};
use lorebay_messages::{AccountLanguage, Locale};
use sea_orm::{ActiveEnum, DatabaseTransaction, IntoActiveModel, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::tenant_kind;
use super::account::{join_org_in_write, promote_org_admin_in_write};
use super::account_change::stamp_operator_act;
use super::operator::{
    OperatorAct, OperatorActState, OperatorCommand, account_language, check_eligibility,
    find_operator_act, map_act, refuse_deleting_account_in, verified_email,
};
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::{account, account_person, operator_act, operator_act_recipient};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::{AccountPersonRepository, OrgAccountRow};
use crate::repository::operator_act::OperatorActRepository;
use crate::repository::operator_act_recipient::OperatorActRecipientRepository;
pub use crate::repository::operator_act_recipient::OperatorRecipientState;

/// Returns objecting accounts using reads only, without locks: also runs inside sign-in writes.
pub type OrgObjectorsHook = Arc<
    dyn for<'a> Fn(
            &'a DatabaseTransaction,
            OperatorCommand,
            Uuid,
        ) -> BoxFuture<'a, Result<Vec<Uuid>>>
        + Send
        + Sync,
>;

/// Must leave the write finished (use `finish_without_record` if needed) and stamp its own events with `metadata.operator_act`.
pub type OrgOwnerHook = Arc<
    dyn for<'a, 'w> Fn(&'a mut Write<'w>, OrgOwnerHookInput) -> BoxFuture<'a, Result<()>>
        + Send
        + Sync,
>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgOwnerHookInput {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub person_id: Uuid,
    pub act_id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StartOrgOwnerInput {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub expected_email_key: Option<String>,
    pub proof_one: String,
    pub proof_two: String,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StartedOrgOwner {
    pub act: OperatorAct,
    pub created: bool,
    pub org_name: String,
    pub recipients: Vec<OperatorRecipient>,
    pub unmailed: Vec<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperatorRecipient {
    pub account_id: Uuid,
    pub address: String,
    pub language: AccountLanguage,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FinishOrgInput {
    pub act_id: Uuid,
    pub by_name: String,
    pub reason: String,
}

/// Records the act and its distinct recipients under account, tenant and account-change locks.
pub async fn start_org_owner(
    state: &AuthState,
    input: StartOrgOwnerInput,
) -> Result<StartedOrgOwner> {
    let tx = state.database.begin_write().await?;
    let outcome = start_org_owner_in(state, &tx, input)
        .await
        .map(PreparedWrite::empty);
    finish_write(&state.library, tx, outcome, "operator org owner start").await
}

/// Settles each notifier answer; the wait begins only after all answers and at least one acceptance.
pub async fn mark_recipient_mailed(
    state: &AuthState,
    act: Uuid,
    account: Uuid,
    delivery: OperatorRecipientState,
) -> Result<OperatorAct> {
    ensure!(
        delivery != OperatorRecipientState::Pending,
        "mail delivery has no answer"
    );
    let tx = state.database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let mut row = acts
            .lock_for_update(act)
            .await?
            .context("operator act does not exist")?;
        let recipients = OperatorActRecipientRepository::builder()
            .connection(&tx)
            .build();
        let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
        recipients.mark_mailed(act, account, delivery, now).await?;
        let rows = recipients.for_act(act).await?;
        if row.state == OperatorActState::Waiting.to_value()
            && row.wait_started_at.is_none()
            && rows
                .iter()
                .all(|r| r.state != OperatorRecipientState::Pending.to_value())
            && rows
                .iter()
                .any(|r| r.state == OperatorRecipientState::Accepted.to_value())
        {
            let mut active = row.into_active_model();
            active.wait_started_at = Set(Some(now));
            active.updated_at = Set(now);
            row = acts.update(active).await?;
        }
        Ok::<_, anyhow::Error>(PreparedWrite::empty(map_act(row)))
    }
    .await;
    finish_write(&state.library, tx, outcome, "operator org notice mailed").await
}

/// Promotes or adds the person and runs the Host hook in the write that finishes the act.
pub async fn finish_org_owner(
    state: &AuthState,
    hook: Option<&OrgOwnerHook>,
    input: FinishOrgInput,
) -> Result<OperatorAct> {
    let act = find_operator_act(&state.database, input.act_id)
        .await?
        .context("operator act does not exist")?;
    ensure!(
        act.command == OperatorCommand::OrgOwner.to_value(),
        "operator act is not an org owner act"
    );
    let tx = state.database.begin_write().await?;
    let outcome = finish_org_owner_in(state, &tx, hook, &input, &act).await;
    finish_write(&state.library, tx, outcome, "operator org owner finish").await
}

/// Current admins other than the promoted account receive the done notice after commit.
pub async fn org_owner_done_recipients(
    state: &AuthState,
    tenant: Uuid,
    target: Uuid,
) -> Result<(String, Vec<OperatorRecipient>, Vec<Uuid>)> {
    let tx = lorebay_database::begin_read(state.database.connection()).await?;
    let org = lorebay_core::resolve_tenant(&tx, &tenant.to_string()).await?;
    let members = AccountPersonRepository::builder()
        .connection(&tx)
        .build()
        .active_org_accounts(tenant, Some("admin"))
        .await?;
    let (recipients, unmailed) =
        pick_recipients(members.into_iter().filter(|r| r.account_id != target));
    tx.commit().await?;
    Ok((org.name, recipients, unmailed))
}

pub(super) async fn org_objectors_in(
    hook: Option<&OrgObjectorsHook>,
    tx: &DatabaseTransaction,
    command: OperatorCommand,
    tenant: Uuid,
) -> Result<Vec<Uuid>> {
    if let Some(hook) = hook {
        return hook(tx, command, tenant).await;
    }
    Ok(AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .active_org_accounts(tenant, Some("admin"))
        .await?
        .into_iter()
        .filter(|row| !row.deleting)
        .map(|row| row.account_id)
        .collect())
}

async fn start_org_owner_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    input: StartOrgOwnerInput,
) -> Result<StartedOrgOwner> {
    let account = lock_target_account(tx, input.account_id).await?;
    let tenant_id = input.tenant_id.to_string();
    let tenant = lock_tenant_for_person_change(tx, &tenant_id).await?;
    ensure!(
        tenant_kind(tx, &tenant_id).await? == TenantKind::Org,
        "a Personal namespace cannot have an org owner"
    );
    refuse_deleting_account_in(tx, input.account_id).await?;
    check_eligibility(
        &account,
        OperatorCommand::OrgOwner,
        input.expected_email_key.as_deref(),
        None,
    )?;
    let acts = OperatorActRepository::builder().connection(tx).build();
    if let Some(existing) = acts
        .waiting_org_owner(input.tenant_id, input.account_id)
        .await?
    {
        return Ok(StartedOrgOwner {
            act: map_act(existing),
            created: false,
            org_name: tenant.name,
            recipients: vec![],
            unmailed: vec![],
        });
    }
    let (recipients, unmailed) =
        owner_start_recipients(state, tx, &account, input.tenant_id).await?;
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    let row = insert_owner_act(&acts, &account, input, now).await?;
    OperatorActRecipientRepository::builder()
        .connection(tx)
        .build()
        .insert_many(
            recipients
                .iter()
                .map(|recipient| operator_act_recipient::ActiveModel {
                    act_id: Set(row.id),
                    account_id: Set(recipient.account_id),
                    state: Set(OperatorRecipientState::Pending.to_value()),
                    created_at: Set(now),
                    updated_at: Set(now),
                })
                .collect(),
        )
        .await?;
    Ok(StartedOrgOwner {
        act: map_act(row),
        created: true,
        org_name: tenant.name,
        recipients,
        unmailed,
    })
}

fn pick_recipients(
    members: impl Iterator<Item = OrgAccountRow>,
) -> (Vec<OperatorRecipient>, Vec<Uuid>) {
    let mut recipients = Vec::new();
    let mut unmailed = Vec::new();
    let mut seen = HashSet::new();
    for member in members.filter(|r| !r.deleting) {
        if !seen.insert(member.account_id) {
            continue;
        }
        if let Some(address) = member.email.filter(|_| member.email_verified_at.is_some()) {
            recipients.push(OperatorRecipient {
                account_id: member.account_id,
                address,
                language: AccountLanguage {
                    language: member.language.as_deref().and_then(Locale::from_tag),
                    language_detected: member
                        .language_detected
                        .as_deref()
                        .and_then(Locale::from_tag),
                },
            });
        } else {
            unmailed.push(member.account_id);
        }
    }
    (recipients, unmailed)
}

async fn insert_owner_act(
    acts: &OperatorActRepository<'_, DatabaseTransaction>,
    account: &account::Model,
    input: StartOrgOwnerInput,
    now: DateTime<FixedOffset>,
) -> Result<operator_act::Model> {
    Ok(acts
        .insert(operator_act::ActiveModel {
            field: Set(None),
            target_id: Set(None),
            target_kind: Set(None),
            id: Set(Uuid::now_v7()),
            command: Set(OperatorCommand::OrgOwner.to_value()),
            tenant_id: Set(Some(input.tenant_id)),
            account_id: Set(Some(input.account_id)),
            email_key: Set(Some(verified_email(account)?.1)),
            proof_one: Set(Some(input.proof_one)),
            proof_two: Set(Some(input.proof_two)),
            by_name: Set(input.by_name),
            reason: Set(input.reason),
            state: Set(OperatorActState::Waiting.to_value()),
            wait_started_at: Set(None),
            used_at: Set(None),
            decided_by_name: Set(None),
            decided_reason: Set(None),
            decided_at: Set(None),
            message_hash: Set(None),
            lease_id: Set(None),
            lease_until: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .await?)
}

async fn lock_target_account(tx: &DatabaseTransaction, account: Uuid) -> Result<account::Model> {
    AccountRepository::builder()
        .connection(tx)
        .build()
        .lock_for_no_key_update(account)
        .await?
        .context("account does not exist")
}

async fn finish_org_owner_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    hook: Option<&OrgOwnerHook>,
    input: &FinishOrgInput,
    act: &OperatorAct,
) -> Result<PreparedWrite<OperatorAct>> {
    let (account, link, tenant_id) = lock_owner_target(tx, act).await?;
    let tenant = act.tenant_id.context("org owner act has no org")?;
    let acts = OperatorActRepository::builder().connection(tx).build();
    let row = acts
        .lock_for_update(act.id)
        .await?
        .context("operator act does not exist")?;
    check_owner_ready(state, tx, &row, &account).await?;
    let finished = mark_owner_finished(state, &acts, row, input).await?;
    let person = match &link {
        Some(link) => person_by_id(tx, &tenant_id, &link.person_id.to_string()).await?,
        None => None,
    };
    if person.as_ref().is_some_and(|p| p.removed_at.is_none())
        && link
            .as_ref()
            .is_some_and(|l| l.role.as_deref() == Some("admin"))
        && hook.is_none()
    {
        return Ok(PreparedWrite::empty(finished));
    }
    let mut outcome = state
        .library
        .run_write_in_transaction(tx, async |write| {
            let person_id = if person.as_ref().is_some_and(|p| p.removed_at.is_none()) {
                promote_org_admin_in_write(
                    write,
                    &tenant_id,
                    link.as_ref().context("missing account link")?,
                )
                .await?
            } else {
                join_org_in_write(write, &account, &tenant_id, link.as_ref(), OrgRole::Admin)
                    .await?
            };
            if let Some(hook) = hook {
                hook(
                    write,
                    OrgOwnerHookInput {
                        tenant_id: tenant,
                        account_id: account.id,
                        person_id,
                        act_id: act.id,
                    },
                )
                .await?;
            }
            Ok::<_, anyhow::Error>(finished)
        })
        .await?;
    stamp_operator_act(&mut outcome.records, act.id);
    Ok(PreparedWrite::from(outcome))
}

async fn check_owner_ready(
    state: &AuthState,
    tx: &DatabaseTransaction,
    row: &operator_act::Model,
    account: &account::Model,
) -> Result<()> {
    ensure!(
        row.state == OperatorActState::Waiting.to_value(),
        "operator act is not waiting"
    );
    let started: SystemTime = row
        .wait_started_at
        .context("operator act was not mailed")?
        .into();
    ensure!(
        state
            .clock
            .now()
            .duration_since(started)
            .is_ok_and(|wait| wait >= state.settings.operator_wait),
        "operator wait has not elapsed"
    );
    ensure!(
        row.used_at.is_none(),
        "an objector used their account since the act started"
    );
    check_eligibility(
        account,
        OperatorCommand::OrgOwner,
        row.email_key.as_deref(),
        None,
    )?;
    let tenant = row.tenant_id.context("org owner act has no org")?;
    let objectors = org_objectors_in(
        state.org_objectors.as_ref(),
        tx,
        OperatorCommand::OrgOwner,
        tenant,
    )
    .await?;
    require_objectors_mailed(tx, row.id, &objectors).await
}

pub(super) async fn require_objectors_mailed(
    tx: &DatabaseTransaction,
    act: Uuid,
    objectors: &[Uuid],
) -> Result<()> {
    let rows = OperatorActRecipientRepository::builder()
        .connection(tx)
        .build()
        .for_act(act)
        .await?;
    ensure!(
        objectors.iter().all(|id| {
            rows.iter().any(|r| {
                r.account_id == *id && r.state == OperatorRecipientState::Accepted.to_value()
            })
        }),
        "an active objector was not mailed"
    );
    Ok(())
}

async fn owner_start_recipients(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account: &account::Model,
    tenant: Uuid,
) -> Result<(Vec<OperatorRecipient>, Vec<Uuid>)> {
    let members = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .active_org_accounts(tenant, None)
        .await?;
    let objectors = org_objectors_in(
        state.org_objectors.as_ref(),
        tx,
        OperatorCommand::OrgOwner,
        tenant,
    )
    .await?;
    let missing: Vec<_> = objectors
        .iter()
        .filter(|id| !members.iter().any(|r| &r.account_id == *id && !r.deleting))
        .copied()
        .collect();
    let (mut recipients, mut unmailed) = pick_recipients(members.into_iter().filter(|r| {
        r.account_id != account.id
            && (r.role.as_deref() == Some("admin") || objectors.contains(&r.account_id))
    }));
    recipients.push(OperatorRecipient {
        account_id: account.id,
        address: verified_email(account)?.0,
        language: account_language(account),
    });
    unmailed.extend(missing);
    unmailed.sort_unstable();
    unmailed.dedup();
    Ok((recipients, unmailed))
}

async fn lock_owner_target(
    tx: &DatabaseTransaction,
    act: &OperatorAct,
) -> Result<(account::Model, Option<account_person::Model>, String)> {
    let account =
        lock_target_account(tx, act.account_id.context("org owner act has no account")?).await?;
    let tenant = act.tenant_id.context("org owner act has no org")?;
    let tenant_id = tenant.to_string();
    lock_tenant_for_person_change(tx, &tenant_id).await?;
    let link = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .lock_no_key_update(account.id, tenant)
        .await?;
    refuse_deleting_account_in(tx, account.id).await?;
    Ok((account, link, tenant_id))
}

async fn mark_owner_finished(
    state: &AuthState,
    acts: &OperatorActRepository<'_, DatabaseTransaction>,
    row: operator_act::Model,
    input: &FinishOrgInput,
) -> Result<OperatorAct> {
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let mut active = row.into_active_model();
    active.state = Set(OperatorActState::Finished.to_value());
    active.decided_by_name = Set(Some(input.by_name.clone()));
    active.decided_reason = Set(Some(input.reason.clone()));
    active.decided_at = Set(Some(now));
    active.updated_at = Set(now);
    Ok(map_act(acts.update(active).await?))
}
