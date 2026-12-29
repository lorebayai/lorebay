use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Locale, TimeStyle, Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::change_reading::{ChangeReading, ReadingLine};
use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse, row_space,
};
use super::file_deletion::{
    FileVersionDeletePreview, delete_file_version_locked, deletion_preview, deletion_reason,
    deletion_version,
};
use super::key::{KeyKind, format_key};
use super::request_routing::lock_control_caller;
use crate::repository::{
    AgentFileRepository, MemberRepository, PinLockRepository, SpaceRepository, lock_comments,
};
use crate::{
    AgentFileError, Caller, FileVersionDeletion, PersonRequestEntry, PersonRequestError,
    TextSanitizer, Write, WriteOperation, messages,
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
            let file_name = file.file_name.as_deref().ok_or(AgentFileError::NotFound)?;
            let lines = deletion_lines(&arguments, file_name, preview);
            let values: Vec<_> = lines.into_iter().map(|line| line.value).collect();
            let prompt = deletion_prompt(file.number, arguments.version, ask.space_name);
            Ok(ResolvedAsk::builder()
                .arguments(json!(arguments))
                .prompt(prompt)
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

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        _viewer: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let arguments = stored(row)?;
            let tx = write.transaction();
            let file = AgentFileRepository::builder()
                .connection(tx)
                .build()
                .by_id(arguments.file)
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            let version = deletion_version(tx, &file, arguments.version).await?;
            let preview = deletion_preview(write, &version).await?;
            let space = SpaceRepository::builder()
                .connection(tx)
                .build()
                .live_by_id(&row_space(row)?.to_string())
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            let file_name = file.file_name.as_deref().ok_or(AgentFileError::NotFound)?;
            let reading = ChangeReading::builder()
                .action(deletion_prompt(file.number, arguments.version, &space.name))
                .lines(deletion_lines(&arguments, file_name, preview));
            Ok(Some(reading.build()))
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

fn deletion_prompt(file: i64, version: i64, space: &str) -> String {
    message!(
        messages,
        "file-delete-approval",
        file = MessageValue::Text(format_key(KeyKind::File, file)),
        version = MessageValue::Count(version),
        space = MessageValue::Text(space.to_owned())
    )
    .english()
}

// What uses the version may be less than read, never more or something else.
fn uses_line(name: &str, items: &[Value], fields: &[&str]) -> ReadingLine {
    // A pin moves when others are reordered, so it is claimed by ID.
    let claims = items
        .iter()
        .map(|item| (item.get("id").unwrap_or(item).to_string(), 1));
    ReadingLine::counted(name, deletion_references(items, fields), claims)
}

fn deletion_lines(
    arguments: &Arguments,
    file_name: &str,
    preview: FileVersionDeletePreview,
) -> Vec<ReadingLine> {
    let size = MessageValue::Size(preview.size.unsigned_abs())
        .render(&Locale::ENGLISH)
        .unwrap_or_default();
    let created = MessageValue::Time {
        at: preview.created_at.0,
        zone: None,
        style: TimeStyle::DateClock,
    }
    .render(&Locale::ENGLISH)
    .unwrap_or_default();
    let mut lines = vec![
        ReadingLine::stated("File", file_name),
        ReadingLine::stated("Version", preview.number.to_string()),
        ReadingLine::stated("Size", size),
        ReadingLine::stated("Created", created),
        uses_line("Checks", &preview.checks, &["goal", "check"]),
        uses_line("Results", &preview.results, &["task", "version"]),
        uses_line("Pins", &preview.pins, &["place"]),
        ReadingLine::stated("Reason", arguments.reason.clone()),
    ];
    let warning = AgentFileError::DeleteConfirm(Box::new(preview)).message();
    lines.push(ReadingLine::stated("Warning", warning.english()));
    lines
}
