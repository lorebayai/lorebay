use std::fmt::{self, Debug, Formatter};

use anyhow::{Context, Result, ensure};
use lorebay_auth::{
    EraseOperatorRecordInput, OperatorAct, erase_operator_record, finish_record_erase_notice,
    operator_act_recipients, previous_record_erase, record_erase_acts_for_target,
    record_erase_mail_recipients,
};
use lorebay_core::{
    LibraryState, OperatorRecord, pending_record_field_acts, preview_record_field,
    resolve_operator_record, resolve_operator_record_for_resume,
};
use lorebay_database::{Database, begin_read};
use lorebay_messages::{Catalogs, Value as MessageValue, message};
use lorebay_notifications::{
    Action, Delivery, EmailClass, HostFooter, HostMail, Link, Notifier, RenderedText,
    render_host_mail,
};
use lorebay_storage::{
    BlobStore, ErasureCause, Scope, ScopeKind, Settings as StorageSettings, journal_entry,
    unjournaled_entry_for_scope,
};
use lorebay_types::Clock;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::{OperatorLimits, validate_text};
use crate::messages;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RecordEraseCommand {
    pub record: String,
    pub field: String,
    pub by: String,
    pub reason: String,
    pub confirm: Option<String>,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RecordEraseDeps<'a> {
    pub database: &'a Database,
    pub library: &'a LibraryState,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
    pub blobs: &'a dyn BlobStore,
    pub storage: &'a StorageSettings,
    pub help_email: Option<&'a str>,
}

impl Debug for RecordEraseDeps<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordEraseDeps").finish_non_exhaustive()
    }
}

pub(crate) fn validate_record_args(limits: OperatorLimits, cmd: &RecordEraseCommand) -> Result<()> {
    validate_text("--by", &cmd.by, limits.text_limit)?;
    validate_text("--reason", &cmd.reason, limits.reason_limit)?;
    Ok(())
}

enum EraseTarget {
    Live {
        record: OperatorRecord,
        previous: Option<OperatorAct>,
    },
    ResumeDeleted {
        record: Option<OperatorRecord>,
        act: OperatorAct,
        target_id: Uuid,
    },
}

pub(crate) async fn erase_record(
    deps: RecordEraseDeps<'_>,
    cmd: RecordEraseCommand,
) -> Result<String> {
    let tx = begin_read(deps.database.connection()).await?;
    let target = resolve_target(&deps, &tx, &cmd).await?;
    let preview = preview_text(&deps, &target, &cmd.field);
    let Some(confirm) = &cmd.confirm else {
        if let EraseTarget::Live { record, .. } = &target {
            preview_record_field(&tx, record, &cmd.field).await?;
        }
        tx.commit().await?;
        return Ok(preview);
    };
    check_confirm(&target, &cmd.record, confirm)?;
    tx.commit().await?;
    let (act, is_resumed) = match target {
        EraseTarget::Live { record, previous } => match resume(&deps, previous).await? {
            Some(act) => (act, true),
            None => (run_erase(&deps, record, cmd).await?, false),
        },
        EraseTarget::ResumeDeleted { act, .. } => (
            resume(&deps, Some(act))
                .await?
                .context("erasure act has nothing left to resume")?,
            true,
        ),
    };
    let mut lines = vec![
        preview,
        format!(
            "act={}{}",
            act.id,
            if is_resumed { " resumed" } else { " done" }
        ),
    ];
    send_notices(&deps, &act, &mut lines).await?;
    Ok(lines.join("\n"))
}

async fn resolve_target(
    deps: &RecordEraseDeps<'_>,
    tx: &DatabaseTransaction,
    cmd: &RecordEraseCommand,
) -> Result<EraseTarget> {
    let err = match resolve_operator_record(tx, &cmd.record).await {
        Ok(record) => {
            let previous = previous_act(deps, tx, &record, &cmd.field).await?;
            return Ok(EraseTarget::Live { record, previous });
        }
        Err(err) => err,
    };
    if let Some(record) = resolve_operator_record_for_resume(tx, &cmd.record).await?
        && let Some(act) = find_unfinished_act(deps, tx, record.db_id, &cmd.field).await?
    {
        return Ok(EraseTarget::ResumeDeleted {
            target_id: record.db_id,
            record: Some(record),
            act,
        });
    }
    if let Ok(target_id) = Uuid::parse_str(&cmd.record)
        && target_id.to_string() == cmd.record
        && let Some(act) = find_unfinished_act(deps, tx, target_id, &cmd.field).await?
    {
        return Ok(EraseTarget::ResumeDeleted {
            record: None,
            act,
            target_id,
        });
    }
    Err(err)
}

async fn find_unfinished_act(
    deps: &RecordEraseDeps<'_>,
    tx: &DatabaseTransaction,
    target_id: Uuid,
    field: &str,
) -> Result<Option<OperatorAct>> {
    let journal = deps.blobs.capabilities().erasure_journal.is_some();
    for (act, has_pending) in record_erase_acts_for_target(tx, target_id, field).await? {
        if has_pending {
            return Ok(Some(act));
        }
        if journal && let Some(tenant_id) = act.tenant_id {
            let entry = unjournaled_entry_for_scope(
                tx,
                tenant_id,
                Scope {
                    kind: ScopeKind::Record,
                    id: act.id,
                },
                ErasureCause::Removal,
            )
            .await?;
            if entry.is_some() {
                return Ok(Some(act));
            }
        }
    }
    Ok(None)
}

fn preview_text(deps: &RecordEraseDeps<'_>, target: &EraseTarget, field: &str) -> String {
    let (mut preview, previous) = match target {
        EraseTarget::Live { record, previous } => (
            format!(
                "record={} key={} kind={} space={} field={}",
                record.public_id,
                record.key,
                record.kind,
                record
                    .space_id
                    .map_or_else(|| "-".into(), |id| id.to_string()),
                field
            ),
            previous.as_ref(),
        ),
        EraseTarget::ResumeDeleted {
            record: Some(record),
            act,
            ..
        } => (
            format!(
                "record={} key={} kind={} space={} field={}",
                record.public_id,
                record.key,
                record.kind,
                record
                    .space_id
                    .map_or_else(|| "-".into(), |id| id.to_string()),
                field
            ),
            Some(act),
        ),
        EraseTarget::ResumeDeleted {
            record: None,
            act,
            target_id,
        } => {
            let kind = act.target_kind.as_deref().unwrap_or("record");
            (
                format!("record={target_id} key=- kind={kind} space=- field={field}"),
                Some(act),
            )
        }
    };
    if let Some(act) = previous {
        preview.push_str(&format!(" previous_act={}", act.id));
    }
    if deps.blobs.capabilities().erasure_journal.is_none() {
        preview.push_str("\nAn older backup brings this text back on restore.");
    }
    preview
}

fn check_confirm(target: &EraseTarget, raw: &str, confirm: &str) -> Result<()> {
    let valid = match target {
        EraseTarget::Live { record, .. }
        | EraseTarget::ResumeDeleted {
            record: Some(record),
            ..
        } => confirm == record.public_id || (raw == record.db_id.to_string() && confirm == raw),
        EraseTarget::ResumeDeleted {
            record: None,
            target_id,
            ..
        } => confirm == target_id.to_string(),
    };
    ensure!(valid, "--confirm must equal the preview's record ID");
    Ok(())
}

async fn run_erase(
    deps: &RecordEraseDeps<'_>,
    record: OperatorRecord,
    cmd: RecordEraseCommand,
) -> Result<OperatorAct> {
    erase_operator_record(
        deps.database,
        deps.library,
        EraseOperatorRecordInput {
            record,
            field: cmd.field,
            by_name: cmd.by.trim().into(),
            reason: cmd.reason.trim().into(),
            now: deps.clock.now(),
        },
    )
    .await
}

async fn previous_act(
    deps: &RecordEraseDeps<'_>,
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<Option<OperatorAct>> {
    let pending = if deps.blobs.capabilities().erasure_journal.is_some() {
        pending_record_field_acts(tx, record, field).await?
    } else {
        Vec::new()
    };
    previous_record_erase(tx, record, field, &pending).await
}

async fn resume(
    deps: &RecordEraseDeps<'_>,
    act: Option<OperatorAct>,
) -> Result<Option<OperatorAct>> {
    let Some(act) = act else {
        return Ok(None);
    };
    let entry = if deps.blobs.capabilities().erasure_journal.is_some() {
        unjournaled_entry_for_scope(
            deps.database.connection(),
            act.tenant_id.context("erase act has no tenant")?,
            Scope {
                kind: ScopeKind::Record,
                id: act.id,
            },
            ErasureCause::Removal,
        )
        .await?
    } else {
        None
    };
    let pending = operator_act_recipients(deps.database, &[act.id])
        .await?
        .iter()
        .any(|(_, _, state)| state == "pending");
    let has_entry = entry.is_some();
    if let Some(entry) = entry {
        journal_entry(
            deps.database,
            deps.blobs,
            deps.storage.storage_timeout,
            &entry,
        )
        .await?;
    }
    Ok((has_entry || pending).then_some(act))
}

async fn send_notices(
    deps: &RecordEraseDeps<'_>,
    act: &OperatorAct,
    lines: &mut Vec<String>,
) -> Result<()> {
    let recipients = record_erase_mail_recipients(deps.database, act.id).await?;
    for (_, id, state) in operator_act_recipients(deps.database, &[act.id]).await? {
        if state != "pending" {
            continue;
        }
        if deps
            .notifier
            .capabilities()
            .offers_email(EmailClass::Transactional)
            && let Some(recipient) = recipients.iter().find(|r| r.account_id == id)
        {
            let sentence = message!(
                messages,
                "server-operator-content-erased",
                reason = MessageValue::Text(act.reason.clone())
            );
            let words = RenderedText::builder()
                .subject(message!(messages, "server-operator-content-erased-subject"))
                .lines(vec![sentence])
                .action(Some(Action {
                    sentence: None,
                    link: Some(Link {
                        label: message!(messages, "server-operator-home"),
                        url: deps.web_base.clone(),
                    }),
                }))
                .build();
            let mail = HostMail::builder()
                .class(EmailClass::Transactional)
                .to(&recipient.address)
                .text(words)
                .footer(HostFooter::OperatorErasure)
                .reply_to(deps.help_email.map(str::to_owned))
                .build();
            let rendered = render_host_mail(
                &mail,
                deps.notifier,
                deps.web_base,
                &deps.catalogs.pick(&recipient.language),
            )?;
            if !matches!(
                deps.notifier.deliver(&rendered).await,
                Delivery::Sent { .. }
            ) {
                lines.push(format!("unmailed={}", recipient.address));
                continue;
            }
        }
        finish_record_erase_notice(deps.database, deps.library, (act.id, id), deps.clock.now())
            .await?;
    }
    Ok(())
}
