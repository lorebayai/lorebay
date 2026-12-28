use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Locale, TimeStyle, Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse,
};
use super::file_deletion::{
    FileVersionDeletePreview, delete_file_version_locked, deletion_preview, deletion_reason,
    deletion_version,
};
use super::key::{KeyKind, format_key};
use super::request_routing::lock_control_caller;
use crate::repository::{AgentFileRepository, MemberRepository, PinLockRepository, lock_comments};
use crate::{
    AgentFileError, ApprovalValue, Caller, FileVersionDeletion, PersonRequestEntry,
    PersonRequestError, TextSanitizer, Write, WriteOperation, messages,
};

pub(super) struct DeleteFile;

#[derive(Clone, Debug, Deserialize, Serialize, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct Arguments {
    file: Uuid,
    version: i64,
    reason: String,
}

impl ControlOperation for DeleteFile {
    fn name(&self) -> &'static str {
        "delete_file"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::DeleteFile
    }

    fn asks(&self, space: &str, _target: Option<&PersonRequestEntry>, arguments: &Value) -> String {
        format!(
            "deleting a file's version {} in {space}",
            arguments["version"]
        )
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let space = ask.space()?;
            let mut arguments: Arguments = parse(ask.arguments)?;
            arguments.reason =
                deletion_reason(arguments.reason, write.state().settings().core.texts.reason)?;
            let file = AgentFileRepository::builder()
                .connection(write.transaction())
                .build()
                .by_id(arguments.file)
                .await?
                .filter(|file| file.space_id == space && file.task_id.is_some())
                .ok_or(PersonRequestError::NotFound)?;
            let row = deletion_version(write.transaction(), &file, arguments.version).await?;
            let preview = deletion_preview(write, &row).await?;
            let values = deletion_approval_values(
                &arguments,
                file.file_name.as_deref().ok_or(AgentFileError::NotFound)?,
                preview,
            );
            Ok(ResolvedAsk::builder()
                .arguments(json!(arguments))
                .prompt(
                    message!(
                        messages,
                        "file-delete-approval",
                        file = MessageValue::Text(format_key(KeyKind::File, file.number)),
                        version = MessageValue::Count(arguments.version),
                        space = MessageValue::Text(ask.space_name.to_owned())
                    )
                    .english(),
                )
                .values(values)
                .subject(None)
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            lock_control_caller(write, caller).await?;
            let space = observed.space_id.ok_or(PersonRequestError::NotFound)?;
            let arguments = stored(observed)?;
            let file = AgentFileRepository::builder()
                .connection(write.transaction())
                .build()
                .by_id(arguments.file)
                .await?
                .filter(|file| file.space_id == space);
            if let Some(file) = file {
                PinLockRepository(write.transaction())
                    .lock(file.tenant_id, space)
                    .await?;
                if let Some(task_id) = file.task_id {
                    lock_comments(write.transaction(), file.tenant_id, task_id).await?;
                }
            }
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .share_space(&space.to_string())
                .await?;
            lock_request_and_space(write, space, observed.id).await?;
            Ok(())
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let arguments = stored(row)?;
            let file = AgentFileRepository::builder()
                .connection(tx)
                .build()
                .by_id(arguments.file)
                .await?;
            let result = match file {
                Some(file) => deletion_version(tx, &file, arguments.version).await,
                None => Err(AgentFileError::NotFound),
            };
            Ok(match result {
                Ok(_) => Verdict::Ready(None),
                Err(AgentFileError::VersionDeleted { .. } | AgentFileError::NotFound) => {
                    Verdict::Gone {
                        cause: "file.version_deleted",
                        words: crate::StoredReason::coded(
                            "work_end.control_target_gone",
                            message!(messages, "work-end-control-target-gone"),
                        ),
                    }
                }
                Err(error) => return Err(error.into()),
            })
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let arguments = stored(row)?;
            let input = FileVersionDeletion {
                version: arguments.version,
                reason: arguments.reason,
                confirm: true,
            };
            delete_file_version_locked(write, approver, arguments.file, &input).await?;
            Ok(())
        }
        .boxed()
    }
}

fn stored(row: &ControlRequest) -> Result<Arguments, PersonRequestError> {
    serde_json::from_value(row.arguments.clone().unwrap_or_default())
        .map_err(|error| anyhow::anyhow!(error).into())
}

fn deletion_references(items: &[Value], fields: &[&str]) -> String {
    if items.is_empty() {
        return "None".into();
    }
    items
        .iter()
        .map(|item| {
            fields
                .iter()
                .map(|field| {
                    if *field == "place" {
                        return format!("pin {}", item[*field]);
                    }
                    item[*field]
                        .as_str()
                        .map_or_else(|| item[*field].to_string(), str::to_owned)
                })
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn deletion_approval_values(
    arguments: &Arguments,
    file_name: &str,
    preview: FileVersionDeletePreview,
) -> Vec<ApprovalValue> {
    vec![
        ("File", file_name.to_owned()),
        ("Version", preview.number.to_string()),
        (
            "Size",
            MessageValue::Size(preview.size.unsigned_abs())
                .render(&Locale::ENGLISH)
                .unwrap_or_default(),
        ),
        (
            "Created",
            MessageValue::Time {
                at: preview.created_at.0,
                zone: None,
                style: TimeStyle::DateClock,
            }
            .render(&Locale::ENGLISH)
            .unwrap_or_default(),
        ),
        (
            "Checks",
            deletion_references(&preview.checks, &["goal", "check"]),
        ),
        (
            "Results",
            deletion_references(&preview.results, &["task", "version"]),
        ),
        ("Pins", deletion_references(&preview.pins, &["place"])),
        ("Reason", arguments.reason.clone()),
        (
            "Warning",
            AgentFileError::DeleteConfirm(Box::new(preview))
                .message()
                .english(),
        ),
    ]
    .into_iter()
    .map(|(name, value)| ApprovalValue {
        name: name.into(),
        value,
    })
    .collect()
}
