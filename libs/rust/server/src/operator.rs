use std::fmt::{self, Debug, Formatter};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountExportBinding, AccountExportCore, AuthState, CancelActInput, ExportedAccount,
    ExportedAddress, ExportedAgentSignIn, ExportedAppearance, ExportedCliSignIn, ExportedDevice,
    ExportedLinkedSignIn, ExportedOrg, ExportedSession, FinishCloseInput, FinishExportInput,
    FinishOrgInput, OperatorAct, OperatorActRecipientRow, OperatorActState, OperatorCommand,
    OperatorRecipient, OperatorRecipientState, OrgDeletionHook, OrgObjectorsHook, OrgOwnerHook,
    RecordExportInput, StartCloseInput, StartOrgDeleteInput, StartOrgOwnerInput,
    TenantDeletionPreview, cancel_operator_act, find_operator_act, finish_account_close,
    finish_export, finish_org_delete, finish_org_owner, list_operator_acts, mark_close_mailed,
    mark_recipient_mailed, operator_act_recipients, org_owner_done_recipients,
    read_account_export_in, record_export, resolve_account_target, start_account_close,
    start_org_delete, start_org_owner,
};
use lorebay_config::Group;
use lorebay_core::{LibraryState, resolve_tenant};
use lorebay_database::{Database, begin_read};
use lorebay_messages::{AccountLanguage, Catalogs, Value as MessageValue, message};
use lorebay_notifications::{
    Action, Channel, Delivery, EmailClass, EmailSettings, ExportEmailSettings, HostFooter,
    HostMail, Link, Notifier, RenderedText, read_export_settings_in, render_host_mail,
};
use lorebay_types::{Clock, HashKey};
use sea_orm::{ActiveEnum as _, DatabaseTransaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::messages;

mod message;
mod record;
pub(crate) use message::*;
pub(crate) use record::*;

/// Callback returning a Host's own export records for one account.
/// Runs inside the export's read snapshot: do database-only work, and never include secrets,
/// hashes, codes or content.
pub type AccountExportRecordsHook = Arc<
    dyn for<'a> Fn(&'a DatabaseTransaction, Uuid) -> BoxFuture<'a, Result<Map<String, Value>>>
        + Send
        + Sync,
>;

/// Optional Host hooks for operator commands.
#[derive(Clone, Default)]
pub struct OperatorHooks {
    account_records: Option<AccountExportRecordsHook>,
    pub(crate) org_objectors: Option<OrgObjectorsHook>,
    org_owner: Option<OrgOwnerHook>,
    org_deletion: Option<OrgDeletionHook>,
}

impl OperatorHooks {
    /// Supplies the Host's own allowlisted records for `account export`.
    /// Runs inside the read snapshot: do database-only work, and never return secrets, hashes,
    /// codes or content.
    pub fn account_records(mut self, hook: AccountExportRecordsHook) -> Self {
        self.account_records = Some(hook);
        self
    }

    /// Supplies the accounts whose use stops org acts; reads only and takes no locks.
    pub fn org_objectors(mut self, hook: OrgObjectorsHook) -> Self {
        self.org_objectors = Some(hook);
        self
    }

    /// Runs after the OSS admin change; finish the write and stamp any Host events with the act ID.
    pub fn org_owner(mut self, hook: OrgOwnerHook) -> Self {
        self.org_owner = Some(hook);
        self
    }

    /// Runs the Host's own org deletion with no caller, expected to call `delete_org_tenant_checked_in_write`.
    pub fn org_deletion(mut self, hook: OrgDeletionHook) -> Self {
        self.org_deletion = Some(hook);
        self
    }

    async fn read_account_records(
        &self,
        tx: &DatabaseTransaction,
        account_id: Uuid,
    ) -> Result<Map<String, Value>> {
        match &self.account_records {
            Some(hook) => hook(tx, account_id).await,
            None => Ok(Map::new()),
        }
    }
}

impl Debug for OperatorHooks {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OperatorHooks")
            .field("has_account_records", &self.account_records.is_some())
            .field("has_org_objectors", &self.org_objectors.is_some())
            .field("has_org_owner", &self.org_owner.is_some())
            .field("has_org_deletion", &self.org_deletion.is_some())
            .finish()
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ExportCommand {
    pub account: String,
    pub to: PathBuf,
    pub by: String,
    pub reason: String,
    pub proofs: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CloseCommand {
    pub by: String,
    pub reason: String,
    pub proofs: Vec<String>,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CloseDeps<'a> {
    pub database: &'a Database,
    pub library: &'a LibraryState,
    pub hash_key: &'a HashKey,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub help_email: &'a str,
    pub operator_wait: Duration,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
}

impl Debug for CloseDeps<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CloseDeps")
            .field("operator_wait", &self.operator_wait)
            .field("web_base", &self.web_base.as_str())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ActDecideCommand {
    pub act: String,
    pub by: String,
    pub reason: String,
}

pub(crate) fn validate_close_args(
    limits: OperatorLimits,
    cmd: &CloseCommand,
) -> Result<(String, String, String, String)> {
    let by = validate_text("--by", &cmd.by, limits.text_limit)?;
    let reason = validate_text("--reason", &cmd.reason, limits.reason_limit)?;
    let (proof_one, proof_two) = validate_proofs(&cmd.proofs, limits.text_limit)?;
    Ok((by, reason, proof_one, proof_two))
}

pub(crate) fn validate_org_delete_args(
    limits: OperatorLimits,
    by: &str,
    reason: &str,
) -> Result<(String, String)> {
    let by = validate_text("--by", by, limits.text_limit)?;
    let reason = validate_text("--reason", reason, limits.reason_limit)?;
    Ok((by, reason))
}

pub(crate) fn validate_decide_args(
    limits: OperatorLimits,
    cmd: &ActDecideCommand,
) -> Result<(Uuid, String, String)> {
    let act_id = Uuid::parse_str(cmd.act.trim()).context("act must be a UUID")?;
    let by = validate_text("--by", &cmd.by, limits.text_limit)?;
    let reason = validate_text("--reason", &cmd.reason, limits.reason_limit)?;
    Ok((act_id, by, reason))
}

pub(crate) async fn close_account(
    deps: CloseDeps<'_>,
    account_target: &str,
    (by, reason, proof_one, proof_two): (String, String, String, String),
) -> Result<String> {
    let (account_id, expected_email_key) =
        resolve_account_target(deps.database, deps.hash_key, account_target).await?;
    let started = start_account_close(
        deps.database,
        deps.library,
        StartCloseInput::builder()
            .account_id(account_id)
            .expected_email_key(expected_email_key)
            .proof_one(proof_one)
            .proof_two(proof_two)
            .by_name(by)
            .reason(reason.clone())
            .now(deps.clock.now())
            .build(),
    )
    .await?;
    if !started.created {
        let status = started.act.wait_started_at.map_or_else(
            || "not_mailed".to_owned(),
            |at| format!("wait_started={}", at.to_rfc3339()),
        );
        return Ok(format!(
            "act={} account={} {status}",
            started.act.id, account_id
        ));
    }
    if send_close_mail(&deps, &started.email, &started.language, &reason).await {
        let mailed = mark_close_mailed(
            deps.database,
            deps.library,
            started.act.id,
            deps.clock.now(),
        )
        .await?;
        let status = match mailed.wait_started_at {
            Some(at) => format!("wait_started={}", at.to_rfc3339()),
            None if mailed.state != OperatorActState::Waiting.to_value() => {
                format!("state={} mailed=true", mailed.state)
            }
            None => "not_mailed".to_owned(),
        };
        Ok(format!("act={} account={} {status}", mailed.id, account_id))
    } else {
        Ok(format!(
            "act={} account={} unmailed={}",
            started.act.id, account_id, started.email
        ))
    }
}

pub(crate) async fn cancel_act(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    (act_id, by, reason): (Uuid, String, String),
) -> Result<String> {
    let act = cancel_operator_act(
        database,
        library,
        CancelActInput::builder()
            .act_id(act_id)
            .by_name(by)
            .reason(reason)
            .now(clock.now())
            .build(),
    )
    .await?;
    Ok(format!("{} state={}", act_target(&act), act.state))
}

pub(crate) struct FinishDeps<'a> {
    pub database: &'a Database,
    pub auth: &'a AuthState,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub help_email: Option<&'a str>,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
    pub hooks: &'a OperatorHooks,
    pub bootstrap_org: bool,
}

pub(crate) async fn finish_act(
    deps: FinishDeps<'_>,
    (act_id, by, reason): (Uuid, String, String),
) -> Result<String> {
    let act = find_operator_act(deps.database, act_id)
        .await?
        .context("operator act does not exist")?;
    ensure!(
        act.state == OperatorActState::Waiting.to_value(),
        "operator act is not waiting"
    );
    if act.command == OperatorCommand::OrgOwner.to_value() {
        return finish_owner(deps, &act, (act_id, by, reason)).await;
    }
    if act.command == OperatorCommand::OrgDelete.to_value() {
        return finish_delete(deps, (act_id, by, reason)).await;
    }
    ensure!(
        act.command == OperatorCommand::AccountClose.to_value(),
        "operator act cannot be finished"
    );
    finish_account_close(
        deps.auth,
        FinishCloseInput::builder()
            .act_id(act.id)
            .account_id(act.account_id.context("account close has no account")?)
            .by_name(by)
            .reason(reason)
            .build(),
    )
    .await?;
    Ok(format!("{} state=finished", act_target(&act)))
}

pub(crate) async fn start_owner(
    deps: FinishDeps<'_>,
    (org, account): (&str, &str),
    hash_key: &HashKey,
    (by, reason, proof_one, proof_two): (String, String, String, String),
) -> Result<String> {
    let notice = checked_notice(&deps)?;
    let tx = begin_read(deps.database.connection()).await?;
    let tenant = resolve_tenant(&tx, org).await?;
    tx.commit().await?;
    let (account_id, expected_email_key) =
        resolve_account_target(deps.database, hash_key, account).await?;
    let started = start_org_owner(
        deps.auth,
        StartOrgOwnerInput {
            tenant_id: Uuid::parse_str(&tenant.id)?,
            account_id,
            expected_email_key,
            proof_one,
            proof_two,
            by_name: by,
            reason,
            now: deps.clock.now(),
        },
    )
    .await?;
    let (act, unmailed) = mail_org_recipients(
        &deps,
        &notice,
        OrgNoticeStart {
            created: started.created,
            recipients: &started.recipients,
            act: started.act.clone(),
            unmailed_ids: &started.unmailed,
        },
        |recipient| {
            let kind = if recipient.account_id == account_id {
                OwnerNotice::Target
            } else {
                OwnerNotice::Admin
            };
            owner_notice(
                &started.org_name,
                &started.act.reason,
                deps.auth.settings.operator_wait,
                kind,
                deps.web_base,
            )
        },
    )
    .await?;
    Ok(org_start_output(&act, &unmailed))
}

pub(crate) async fn start_delete(
    deps: FinishDeps<'_>,
    org: &str,
    (by, reason): (String, String),
) -> Result<String> {
    let notice = checked_notice(&deps)?;
    let tx = begin_read(deps.database.connection()).await?;
    let tenant = resolve_tenant(&tx, org).await?;
    tx.commit().await?;
    let started = start_org_delete(
        deps.auth,
        StartOrgDeleteInput {
            tenant_id: Uuid::parse_str(&tenant.id)?,
            bootstrap_org: deps.bootstrap_org,
            by_name: by,
            reason,
            now: deps.clock.now(),
        },
    )
    .await?;
    let (act, unmailed) = mail_org_recipients(
        &deps,
        &notice,
        OrgNoticeStart {
            created: started.created,
            recipients: &started.recipients,
            act: started.act.clone(),
            unmailed_ids: &started.unmailed,
        },
        |_| {
            delete_notice(
                &started.org_name,
                &started.act.reason,
                deps.auth.settings.operator_wait,
                deps.web_base,
            )
        },
    )
    .await?;
    Ok(format!(
        "{}\n{}",
        format_delete_preview(&started.preview),
        org_start_output(&act, &unmailed)
    ))
}

struct OrgNoticeStart<'a> {
    created: bool,
    recipients: &'a [OperatorRecipient],
    act: OperatorAct,
    unmailed_ids: &'a [Uuid],
}

async fn mail_org_recipients(
    deps: &FinishDeps<'_>,
    notice: &NoticeDeps<'_>,
    mut start: OrgNoticeStart<'_>,
    mut build_text: impl FnMut(&OperatorRecipient) -> RenderedText,
) -> Result<(OperatorAct, Vec<String>)> {
    let mut unmailed = start
        .unmailed_ids
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    if start.created {
        for recipient in start.recipients {
            let text = build_text(recipient);
            let delivery = if send_operator_notice(
                notice,
                &recipient.address,
                &recipient.language,
                text,
            )
            .await
            {
                OperatorRecipientState::Accepted
            } else {
                unmailed.push(recipient.address.clone());
                OperatorRecipientState::Refused
            };
            start.act =
                mark_recipient_mailed(deps.auth, start.act.id, recipient.account_id, delivery)
                    .await?;
        }
    }
    Ok((start.act, unmailed))
}

pub(crate) struct ExportDeps<'a> {
    pub database: &'a Database,
    pub library: &'a LibraryState,
    pub hash_key: &'a HashKey,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub emails: &'a EmailSettings,
    pub limits: OperatorLimits,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
    pub hooks: &'a OperatorHooks,
}

/// The server config's `operator` section, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct OperatorConfig {
    /// Maximum characters in a message body, at least `1`; `100000` by default.
    pub body_limit: Option<usize>,
    /// Maximum characters in `--by`, `--subject` and each `--proof`, `1` to `1024`; `1024` by default.
    pub text_limit: Option<usize>,
    /// Maximum characters in `--reason`, `1` to `2048`; `2048` by default.
    pub reason_limit: Option<usize>,
}

/// Validated operator command text limits.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OperatorLimits {
    pub body_limit: usize,
    pub text_limit: usize,
    pub reason_limit: usize,
}

impl OperatorConfig {
    pub(crate) fn check(&self, group: &mut Group<'_>) -> OperatorLimits {
        let body_limit = self.body_limit.unwrap_or(DEFAULT_BODY_LIMIT);
        if body_limit == 0 {
            group.refuse("body_limit", "at least 1");
        }
        let text_limit = check_limit(self.text_limit, MAX_TEXT, "text_limit", group);
        let reason_limit = check_limit(self.reason_limit, MAX_REASON, "reason_limit", group);
        OperatorLimits {
            body_limit,
            text_limit,
            reason_limit,
        }
    }
}

fn check_limit(value: Option<usize>, max: usize, key: &str, group: &mut Group<'_>) -> usize {
    match value {
        None => max,
        Some(limit) if (1..=max).contains(&limit) => limit,
        Some(_) => {
            group.refuse(key, format!("1 to {max}"));
            max
        }
    }
}

#[derive(Serialize)]
struct ExportDocument {
    account: ExportedAccount,
    addresses: Vec<ExportedAddress>,
    linked_sign_ins: Vec<ExportedLinkedSignIn>,
    sessions: Vec<ExportedSession>,
    devices: Vec<ExportedDevice>,
    cli_sign_ins: Vec<ExportedCliSignIn>,
    agent_sign_ins: Vec<ExportedAgentSignIn>,
    settings: ExportSettings,
    orgs: Vec<ExportedOrg>,
    host: Map<String, Value>,
}

#[derive(Serialize)]
struct ExportSettings {
    time_zone: String,
    language: Option<String>,
    appearance: Option<ExportedAppearance>,
    notifications: ExportEmailSettings,
}

const DEFAULT_BODY_LIMIT: usize = 100_000;
const MAX_TEXT: usize = 1024;
const MAX_REASON: usize = 2048;

pub(crate) async fn list_acts(
    database: &Database,
    limits: OperatorLimits,
    by: &str,
    reason: &str,
) -> Result<String> {
    validate_text("--by", by, limits.text_limit)?;
    validate_text("--reason", reason, limits.reason_limit)?;
    let acts = list_operator_acts(database).await?;
    let recipients =
        operator_act_recipients(database, &acts.iter().map(|act| act.id).collect::<Vec<_>>())
            .await?;
    if acts.is_empty() {
        return Ok("No operator acts recorded.".to_owned());
    }
    let lines: Vec<_> = acts
        .into_iter()
        .map(|act| {
            let mut line = format!(
                "{} {} {} account={} by={} reason={}",
                act.id,
                act.state,
                act.command,
                act.account_id
                    .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                act.by_name,
                act.reason,
            );
            if let (Some(one), Some(two)) = (act.proof_one, act.proof_two) {
                line.push_str(&format!(" proofs=[{one}, {two}]"));
            }
            if let (Some(kind), Some(id), Some(field)) = (act.target_kind, act.target_id, act.field)
            {
                line.push_str(&format!(" target={kind}:{id} field={field}"));
            }
            if let Some(hash) = act.message_hash {
                line.push_str(&message_audience(act.id, &hash, &recipients));
            }
            if let Some(org) = act.tenant_id {
                line.push_str(&format!(" org={org}"));
            }
            if let Some(at) = act.wait_started_at {
                line.push_str(&format!(" wait_started={}", at.to_rfc3339()));
            }
            if let Some(at) = act.used_at {
                line.push_str(&format!(" used_at={}", at.to_rfc3339()));
            }
            if let Some(by) = act.decided_by_name {
                line.push_str(&format!(" decided_by={by}"));
            }
            if let Some(reason) = act.decided_reason {
                line.push_str(&format!(" decided_reason={reason}"));
            }
            if let Some(at) = act.decided_at {
                line.push_str(&format!(" decided_at={}", at.to_rfc3339()));
            }
            line.push_str(&format!(
                " created={} updated={}",
                act.created_at.to_rfc3339(),
                act.updated_at.to_rfc3339(),
            ));
            line
        })
        .collect();
    Ok(lines.join("\n"))
}

pub(crate) async fn export_account(deps: ExportDeps<'_>, cmd: ExportCommand) -> Result<String> {
    let by = validate_text("--by", &cmd.by, deps.limits.text_limit)?;
    let reason = validate_text("--reason", &cmd.reason, deps.limits.reason_limit)?;
    let (proof_one, proof_two) = validate_proofs(&cmd.proofs, deps.limits.text_limit)?;
    let (account_id, expected_email_key) =
        resolve_account_target(deps.database, deps.hash_key, &cmd.account).await?;
    let mut file = create_owner_only_file(&cmd.to)?;
    let run = run_export_steps(
        &deps,
        account_id,
        expected_email_key,
        (by, &reason, proof_one, proof_two),
        &mut file,
    )
    .await;
    let (act_id, address, language) = match run {
        Ok(done) => done,
        Err(error) => {
            drop(file);
            if let Err(cleanup) = fs::remove_file(&cmd.to) {
                return Err(error.context(format!(
                    "could not remove incomplete export file {}: {cleanup}",
                    cmd.to.display()
                )));
            }
            return Err(error);
        }
    };
    let path = cmd.to.display();
    let mail_note = send_export_mail(&deps, &address, &language, &reason).await;
    Ok(match mail_note {
        Some(note) => format!("act={act_id} account={account_id} path={path} {note}"),
        None => format!("act={act_id} account={account_id} path={path}"),
    })
}

async fn run_export_steps(
    deps: &ExportDeps<'_>,
    account_id: Uuid,
    expected_email_key: Option<String>,
    (by, reason, proof_one, proof_two): (String, &str, String, String),
    file: &mut File,
) -> Result<(Uuid, String, AccountLanguage)> {
    let (act_id, binding) = record_export(
        deps.database,
        deps.library,
        RecordExportInput::builder()
            .account_id(account_id)
            .expected_email_key(expected_email_key)
            .proof_one(proof_one)
            .proof_two(proof_two)
            .by_name(by)
            .reason(reason.to_owned())
            .now(deps.clock.now())
            .build(),
    )
    .await?;
    let (core, notifications, host) = read_snapshot(deps, &binding).await?;
    let language = core.language;
    let live_tenants = core.live_tenants.clone();
    let document = build_document(core, notifications, host);
    let bytes = serde_json::to_vec_pretty(&document)?;
    file.write_all(&bytes)
        .context("could not write export file")?;
    file.sync_all().context("could not sync export file")?;
    finish_export(
        deps.database,
        deps.library,
        FinishExportInput::builder()
            .act_id(act_id)
            .binding(binding.clone())
            .live_tenants(live_tenants)
            .now(deps.clock.now())
            .build(),
    )
    .await?;
    Ok((act_id, binding.email, language))
}

async fn read_snapshot(
    deps: &ExportDeps<'_>,
    binding: &AccountExportBinding,
) -> Result<(AccountExportCore, ExportEmailSettings, Map<String, Value>)> {
    let tx = begin_read(deps.database.connection()).await?;
    let core = read_account_export_in(&tx, binding, deps.clock.now()).await?;
    let notifications =
        read_export_settings_in(&tx, binding.account_id, deps.emails.digest_hour).await?;
    let host = deps
        .hooks
        .read_account_records(&tx, binding.account_id)
        .await?;
    tx.commit().await?;
    Ok((core, notifications, host))
}

fn build_document(
    core: AccountExportCore,
    notifications: ExportEmailSettings,
    host: Map<String, Value>,
) -> ExportDocument {
    let language = core
        .language
        .language
        .or(core.language.language_detected)
        .map(|locale| locale.as_str().to_owned());
    ExportDocument {
        account: core.account,
        addresses: core.addresses,
        linked_sign_ins: core.linked_sign_ins,
        sessions: core.sessions,
        devices: core.devices,
        cli_sign_ins: core.cli_sign_ins,
        agent_sign_ins: core.agent_sign_ins,
        settings: ExportSettings {
            time_zone: core.time_zone,
            language,
            appearance: core.appearance,
            notifications,
        },
        orgs: core.orgs,
        host,
    }
}

async fn send_close_mail(
    deps: &CloseDeps<'_>,
    address: &str,
    language: &AccountLanguage,
    reason: &str,
) -> bool {
    let text = RenderedText::builder()
        .subject(message!(messages, "server-account-close-subject"))
        .lines(vec![message!(
            messages,
            "server-account-close-body",
            reason = MessageValue::Text(reason.to_owned()),
            wait = MessageValue::Duration(deps.operator_wait),
        )])
        .action(Some(
            Action::builder()
                .link(Some(
                    Link::builder()
                        .label(message!(messages, "server-account-close-action"))
                        .url(deps.web_base.clone())
                        .build(),
                ))
                .build(),
        ))
        .build();
    send_operator_notice(
        &NoticeDeps {
            notifier: deps.notifier,
            help_email: deps.help_email,
            web_base: deps.web_base,
            catalogs: deps.catalogs,
        },
        address,
        language,
        text,
    )
    .await
}

struct NoticeDeps<'a> {
    notifier: &'a dyn Notifier,
    help_email: &'a str,
    web_base: &'a Url,
    catalogs: &'a Catalogs,
}

fn checked_notice<'a>(deps: &FinishDeps<'a>) -> Result<NoticeDeps<'a>> {
    let help_email = deps
        .help_email
        .context("help_email must be configured for a waiting org act")?;
    ensure!(
        deps.notifier
            .capabilities()
            .offers_email(EmailClass::Security),
        "Security email notifier must be configured for a waiting org act"
    );
    Ok(NoticeDeps {
        notifier: deps.notifier,
        help_email,
        web_base: deps.web_base,
        catalogs: deps.catalogs,
    })
}

async fn send_operator_notice(
    deps: &NoticeDeps<'_>,
    address: &str,
    language: &AccountLanguage,
    text: RenderedText,
) -> bool {
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to(address.to_owned())
        .text(text)
        .footer(HostFooter::Security)
        .reply_to(Some(deps.help_email.to_owned()))
        .build();
    let Ok(rendered) = render_host_mail(
        &mail,
        deps.notifier,
        deps.web_base,
        &deps.catalogs.pick(language),
    ) else {
        return false;
    };
    matches!(
        deps.notifier.deliver(&rendered).await,
        Delivery::Sent { .. }
    )
}

async fn send_export_mail(
    deps: &ExportDeps<'_>,
    address: &str,
    language: &AccountLanguage,
    reason: &str,
) -> Option<String> {
    let capabilities = deps.notifier.capabilities();
    if !capabilities.channels.contains(&Channel::Email) {
        return None;
    }
    if !capabilities.offers_email(EmailClass::Security) {
        return Some(format!("unmailed={address}"));
    }
    let text = RenderedText::builder()
        .subject(message!(messages, "server-account-export-subject"))
        .lines(vec![message!(
            messages,
            "server-account-export-body",
            reason = MessageValue::Text(reason.to_owned()),
        )])
        .action(Some(
            Action::builder()
                .link(Some(
                    Link::builder()
                        .label(message!(messages, "server-account-export-action"))
                        .url(deps.web_base.clone())
                        .build(),
                ))
                .build(),
        ))
        .build();
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to(address.to_owned())
        .text(text)
        .footer(HostFooter::Security)
        .build();
    let Ok(rendered) = render_host_mail(
        &mail,
        deps.notifier,
        deps.web_base,
        &deps.catalogs.pick(language),
    ) else {
        return Some(format!("unmailed={address}"));
    };
    match deps.notifier.deliver(&rendered).await {
        Delivery::Sent { .. } => None,
        Delivery::Failed { .. } | Delivery::Retry { .. } => Some(format!("unmailed={address}")),
    }
}

fn validate_text(flag: &str, value: &str, max_chars: usize) -> Result<String> {
    let trimmed = value.trim();
    ensure!(!trimmed.is_empty(), "{flag} must not be empty");
    ensure!(
        trimmed.chars().count() <= max_chars,
        "{flag} must be at most {max_chars} characters"
    );
    Ok(trimmed.to_owned())
}

fn validate_proofs(proofs: &[String], max_chars: usize) -> Result<(String, String)> {
    ensure!(proofs.len() == 2, "--proof must be given exactly twice");
    let one = validate_text("--proof", &proofs[0], max_chars)?;
    let two = validate_text("--proof", &proofs[1], max_chars)?;
    ensure!(one != two, "the two --proof values must differ");
    Ok((one, two))
}

fn create_owner_only_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
        .open(path)
        .with_context(|| format!("could not create export file {}", path.display()))
}

fn message_audience(act_id: Uuid, hash: &str, recipients: &[OperatorActRecipientRow]) -> String {
    let audience: Vec<_> = recipients
        .iter()
        .filter(|(id, _, _)| *id == act_id)
        .map(|(_, account, state)| format!("{account}:{state}"))
        .collect();
    format!(
        " hash={hash} recipients={} recipient_ids=[{}]",
        audience.len(),
        audience.join(",")
    )
}

async fn finish_owner(
    deps: FinishDeps<'_>,
    act: &OperatorAct,
    (act_id, by, reason): (Uuid, String, String),
) -> Result<String> {
    let notice = checked_notice(&deps)?;
    let finished = finish_org_owner(
        deps.auth,
        deps.hooks.org_owner.as_ref(),
        FinishOrgInput {
            act_id,
            by_name: by,
            reason,
        },
    )
    .await?;
    let tenant = finished.tenant_id.context("org owner act has no org")?;
    let (org, recipients, missing) = org_owner_done_recipients(
        deps.auth,
        tenant,
        finished
            .account_id
            .context("org owner act has no account")?,
    )
    .await?;
    let mut output = format!("{} state=finished", act_target(&finished));
    for account in missing {
        output.push_str(&format!("\nunmailed={account}"));
    }
    for recipient in recipients {
        let text = owner_notice(
            &org,
            &act.reason,
            deps.auth.settings.operator_wait,
            OwnerNotice::Done,
            deps.web_base,
        );
        if !send_operator_notice(&notice, &recipient.address, &recipient.language, text).await {
            output.push_str(&format!("\nunmailed={}", recipient.address));
        }
    }
    Ok(output)
}

async fn finish_delete(
    deps: FinishDeps<'_>,
    (act_id, by, reason): (Uuid, String, String),
) -> Result<String> {
    let finished = finish_org_delete(
        deps.auth,
        deps.hooks.org_deletion.as_ref(),
        deps.bootstrap_org,
        FinishOrgInput {
            act_id,
            by_name: by,
            reason,
        },
    )
    .await?;
    Ok(format!("{} state=finished", act_target(&finished)))
}

fn act_target(act: &OperatorAct) -> String {
    let mut target = format!(
        "act={} account={}",
        act.id,
        act.account_id
            .map_or_else(|| "-".to_owned(), |id| id.to_string())
    );
    if let Some(org) = act.tenant_id {
        target.push_str(&format!(" org={org}"));
    }
    target
}

fn format_delete_preview(preview: &TenantDeletionPreview) -> String {
    let counts = preview.counts;
    let mut lines = vec![format!(
        "preview spaces={} goals={} tasks={} knowledge_entries={} files={} people={} agents={}",
        counts.spaces,
        counts.goals,
        counts.tasks,
        counts.knowledge_entries,
        counts.files,
        counts.people,
        counts.agents,
    )];
    for line in &preview.host.lines {
        lines.push(format!("preview_line={}", line.english()));
    }
    lines.join("\n")
}

fn org_start_output(act: &OperatorAct, unmailed: &[String]) -> String {
    let status = act.wait_started_at.map_or_else(
        || "not_mailed".to_owned(),
        |at| format!("wait_started={}", at.to_rfc3339()),
    );
    let mut output = format!("{} {status}", act_target(act));
    for recipient in unmailed {
        output.push_str(&format!("\nunmailed={recipient}"));
    }
    output
}

enum OwnerNotice {
    Admin,
    Done,
    Target,
}

fn owner_notice(
    org: &str,
    reason: &str,
    wait: Duration,
    kind: OwnerNotice,
    web_base: &Url,
) -> RenderedText {
    let body = match kind {
        OwnerNotice::Admin => message!(
            messages,
            "server-org-owner-admin-body",
            org = MessageValue::Text(org.to_owned()),
            reason = MessageValue::Text(reason.to_owned()),
            wait = MessageValue::Duration(wait)
        ),
        OwnerNotice::Done => message!(
            messages,
            "server-org-owner-done-body",
            org = MessageValue::Text(org.to_owned()),
            reason = MessageValue::Text(reason.to_owned())
        ),
        OwnerNotice::Target => message!(
            messages,
            "server-org-owner-target-body",
            org = MessageValue::Text(org.to_owned()),
            reason = MessageValue::Text(reason.to_owned()),
            wait = MessageValue::Duration(wait)
        ),
    };
    org_notice_mail(
        message!(
            messages,
            "server-org-owner-subject",
            org = MessageValue::Text(org.to_owned())
        ),
        body,
        web_base,
    )
}

fn delete_notice(org: &str, reason: &str, wait: Duration, web_base: &Url) -> RenderedText {
    org_notice_mail(
        message!(
            messages,
            "server-org-delete-subject",
            org = MessageValue::Text(org.to_owned())
        ),
        message!(
            messages,
            "server-org-delete-body",
            org = MessageValue::Text(org.to_owned()),
            reason = MessageValue::Text(reason.to_owned()),
            wait = MessageValue::Duration(wait)
        ),
        web_base,
    )
}

fn org_notice_mail(
    subject: lorebay_messages::Message,
    body: lorebay_messages::Message,
    web_base: &Url,
) -> RenderedText {
    RenderedText::builder()
        .subject(subject)
        .lines(vec![body])
        .action(Some(
            Action::builder()
                .link(Some(
                    Link::builder()
                        .label(message!(messages, "server-account-close-action"))
                        .url(web_base.clone())
                        .build(),
                ))
                .build(),
        ))
        .build()
}
