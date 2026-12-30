use std::fmt::{self, Debug, Formatter};

use anyhow::{Context, Result, ensure};
use lorebay_auth::{
    EraseOperatorRecordInput, OperatorAct, erase_operator_record, finish_record_erase_notice,
    operator_act_recipients, previous_record_erase, record_erase_mail_recipients,
};
use lorebay_core::{
    LibraryState, OperatorRecord, pending_record_field_acts, preview_record_field,
    resolve_operator_record,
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

pub(crate) async fn erase_record(
    deps: RecordEraseDeps<'_>,
    cmd: RecordEraseCommand,
) -> Result<String> {
    let tx = begin_read(deps.database.connection()).await?;
    let record = resolve_operator_record(&tx, &cmd.record).await?;
    let previous = previous_act(&deps, &tx, &record, &cmd.field).await?;
    let mut preview = format!(
        "record={} key={} kind={} space={} field={}",
        record.public_id, record.key, record.kind, record.space_id, cmd.field
    );
    if let Some(act) = &previous {
        preview.push_str(&format!(" previous_act={}", act.id));
    }
    if deps.blobs.capabilities().erasure_journal.is_none() {
        preview.push_str("\nAn older backup brings this text back on restore.");
    }
    let Some(confirm) = &cmd.confirm else {
        preview_record_field(&tx, &record, &cmd.field).await?;
        tx.commit().await?;
        return Ok(preview);
    };
    ensure!(
        *confirm == record.public_id
            || (cmd.record == record.db_id.to_string() && *confirm == cmd.record),
        "--confirm must equal the preview's record ID"
    );
    tx.commit().await?;
    let resumed = resume(&deps, previous).await?;
    let is_resumed = resumed.is_some();
    let act = if let Some(act) = resumed {
        act
    } else {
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
        .await?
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
