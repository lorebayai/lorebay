use std::fmt::{self, Debug, Formatter};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountExportBinding, AccountExportCore, ExportedAccount, ExportedAddress, ExportedAgentSignIn,
    ExportedAppearance, ExportedCliSignIn, ExportedDevice, ExportedLinkedSignIn, ExportedOrg,
    ExportedSession, RecordExportInput, finish_export, list_operator_acts, read_account_export_in,
    record_export, resolve_account_target,
};
use lorebay_core::LibraryState;
use lorebay_database::{Database, begin_read};
use lorebay_messages::{AccountLanguage, Catalogs, Value as MessageValue, message};
use lorebay_notifications::{
    Action, Channel, Delivery, EmailClass, EmailSettings, ExportEmailSettings, HostFooter,
    HostMail, Link, Notifier, RenderedText, read_export_settings_in, render_host_mail,
};
use lorebay_types::{Clock, HashKey};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use serde_json::{Map, Value};
use url::Url;
use uuid::Uuid;

use crate::messages;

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
}

impl OperatorHooks {
    /// Supplies the Host's own allowlisted records for `account export`.
    /// Runs inside the read snapshot: do database-only work, and never return secrets, hashes,
    /// codes or content.
    pub fn account_records(mut self, hook: AccountExportRecordsHook) -> Self {
        self.account_records = Some(hook);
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
            .finish()
    }
}

pub(crate) struct ExportCommand {
    pub account: String,
    pub to: PathBuf,
    pub by: String,
    pub reason: String,
    pub proofs: Vec<String>,
}

pub(crate) struct ExportDeps<'a> {
    pub database: &'a Database,
    pub library: &'a LibraryState,
    pub hash_key: &'a HashKey,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub emails: &'a EmailSettings,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
    pub hooks: &'a OperatorHooks,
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

const MAX_TEXT: usize = 1024;
const MAX_REASON: usize = 2048;

pub(crate) async fn list_acts(database: &Database, by: &str, reason: &str) -> Result<String> {
    validate_text("--by", by, MAX_TEXT)?;
    validate_text("--reason", reason, MAX_REASON)?;
    let acts = list_operator_acts(database).await?;
    if acts.is_empty() {
        return Ok("No operator acts recorded.".to_owned());
    }
    let lines: Vec<_> = acts
        .into_iter()
        .map(|act| {
            format!(
                "{} {} {} account={} by={} reason={} proofs=[{}, {}] created={} updated={}",
                act.id,
                act.state,
                act.command,
                act.account_id,
                act.by_name,
                act.reason,
                act.proof_one,
                act.proof_two,
                act.created_at.to_rfc3339(),
                act.updated_at.to_rfc3339(),
            )
        })
        .collect();
    Ok(lines.join("\n"))
}

pub(crate) async fn export_account(deps: ExportDeps<'_>, cmd: ExportCommand) -> Result<String> {
    let by = validate_text("--by", &cmd.by, MAX_TEXT)?;
    let reason = validate_text("--reason", &cmd.reason, MAX_REASON)?;
    let (proof_one, proof_two) = validate_proofs(&cmd.proofs)?;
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
    let document = build_document(core, notifications, host);
    let bytes = serde_json::to_vec_pretty(&document)?;
    file.write_all(&bytes)
        .context("could not write export file")?;
    file.sync_all().context("could not sync export file")?;
    finish_export(
        deps.database,
        deps.library,
        act_id,
        &binding,
        deps.clock.now(),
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

fn validate_proofs(proofs: &[String]) -> Result<(String, String)> {
    ensure!(proofs.len() == 2, "--proof must be given exactly twice");
    let one = validate_text("--proof", &proofs[0], MAX_TEXT)?;
    let two = validate_text("--proof", &proofs[1], MAX_TEXT)?;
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
