use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Locale, TimeStyle, Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::change_reading::{ChangeReading, ReadingLine};
use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_in_space,
    lock_request_and_space, parse, row_space,
};
use super::file_deletion::{
    FileVersionDeletePreview, delete_file_version_locked, deletion_preview, deletion_reason,
    deletion_version,
};
use super::file_trim::TrimCandidates;
use super::key::{KeyKind, format_key};
use super::request_routing::lock_control_caller;
use super::stored::require_stored_id;
use crate::repository::{
    AgentFileRepository, MemberRepository, PersonRequestRepository, PinLockRepository,
    SpaceRepository, TrimRunRepository, lock_comments,
};
use crate::{
    AgentFileError, ApprovalValue, Caller, FileVersionDeletion, PersonRequestEntry,
    PersonRequestError, TextSanitizer, Write, WriteOperation, messages,
};

pub(super) struct DeleteFile;

#[derive(Clone, Debug, Deserialize, Serialize, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct VersionArguments {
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
        if arguments["superseded"] == true {
            return format!("trimming older file versions in {space}");
        }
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
            if ask.arguments.get("superseded").is_some() {
                return resolve_trim(write, ask).await;
            }
            let mut arguments: VersionArguments = parse(ask.arguments)?;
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
            if observed
                .arguments
                .as_ref()
                .is_some_and(|args| args["superseded"] == true)
            {
                return lock_in_space(write, caller, observed).await;
            }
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
            // A trim deletes at most the versions counted at the ask, so its card stays.
            if row
                .arguments
                .as_ref()
                .is_some_and(|args| args["superseded"] == true)
            {
                return Ok(None);
            }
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
            if row
                .arguments
                .as_ref()
                .is_some_and(|args| args["superseded"] == true)
            {
                let space = row.space_id.ok_or(PersonRequestError::NotFound)?;
                if TrimRunRepository::builder()
                    .connection(tx)
                    .build()
                    .running(space)
                    .await?
                {
                    return Ok(Verdict::Refused(
                        AgentFileError::TrimRunning {
                            space: trim_space_name(tx, space).await?,
                        }
                        .into(),
                    ));
                }
                return Ok(Verdict::Ready(None));
            }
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
            if row
                .arguments
                .as_ref()
                .is_some_and(|args| args["superseded"] == true)
            {
                return approve_trim(write, approver, row).await;
            }
            let arguments = stored(row)?;
            let input = FileVersionDeletion {
                version: arguments.version,
                reason: arguments.reason,
                confirm: true,
                confirmation: None,
            };
            delete_file_version_locked(write, approver, arguments.file, &input).await?;
            Ok(())
        }
        .boxed()
    }
}

fn stored(row: &ControlRequest) -> Result<VersionArguments, PersonRequestError> {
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
fn uses_line(name: &str, items: &[Value], fields: &[&str], claimed: &[&str]) -> ReadingLine {
    let claims = items.iter().map(|item| {
        let values = claimed.iter().map(|field| item[*field].to_string());
        (values.collect::<Vec<_>>().join(" "), 1)
    });
    ReadingLine::counted(name, deletion_references(items, fields), claims)
}

fn deletion_lines(
    arguments: &VersionArguments,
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
        uses_line("Checks", &preview.checks, &["goal", "check"], &["id"]),
        uses_line(
            "Results",
            &preview.results,
            &["task", "version"],
            &["task_id", "version"],
        ),
        uses_line("Pins", &preview.pins, &["place"], &["id"]),
        ReadingLine::stated("Reason", arguments.reason.clone()),
    ];
    let warning = AgentFileError::DeleteConfirm(Box::new(preview)).message();
    lines.push(ReadingLine::stated("Warning", warning.english()));
    lines
}

#[derive(Clone, Debug, Deserialize, Serialize, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct TrimArguments {
    superseded: bool,
    reason: String,
    #[serde(default)]
    counted: Option<TrimCandidates>,
}

async fn resolve_trim(
    write: &Write<'_>,
    ask: ResolveAsk<'_>,
) -> Result<ResolvedAsk, PersonRequestError> {
    use super::file_trim::{count_candidates, require_trim, trim_reason};
    let space = ask.space()?;
    require_trim(write)?;
    let mut args: TrimArguments = parse(ask.arguments)?;
    if !args.superseded || args.counted.is_some() {
        return Err(AgentFileError::InvalidFilter("superseded").into());
    }
    args.reason = trim_reason(write, args.reason)?;
    let counted =
        count_candidates(write, require_stored_id(&ask.approver.tenant_id)?, space).await?;
    let values = vec![
        ApprovalValue {
            name: "Versions".into(),
            value: counted.ids.len().to_string(),
        },
        ApprovalValue {
            name: "Size".into(),
            value: MessageValue::Size(counted.bytes.unsigned_abs())
                .render(&Locale::ENGLISH)
                .unwrap_or_default(),
        },
        ApprovalValue {
            name: "Reason".into(),
            value: args.reason.clone(),
        },
        ApprovalValue {
            name: "Warning".into(),
            value: message!(messages, "file-delete-confirm").english(),
        },
    ];
    args.counted = Some(counted);
    Ok(ResolvedAsk::builder()
        .arguments(json!(args))
        .prompt(
            message!(
                messages,
                "file-trim-approval",
                space = MessageValue::Text(ask.space_name.to_owned())
            )
            .english(),
        )
        .values(values)
        .subject(None)
        .removed(TextSanitizer::new())
        .build())
}

async fn approve_trim(
    write: &Write<'_>,
    caller: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    use super::file_trim::{insert_plan, insert_run, require_trim};
    require_trim(write)?;
    let arguments: TrimArguments =
        serde_json::from_value(row.arguments.clone().unwrap_or_default())
            .map_err(anyhow::Error::from)?;
    let request = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let plan = insert_plan(
        write,
        caller,
        row.space_id.ok_or(PersonRequestError::NotFound)?,
        arguments.counted.ok_or(PersonRequestError::NotFound)?,
        "started",
    )
    .await?;
    insert_run(
        write,
        caller,
        &plan,
        arguments.reason,
        (Some(row.id), request.requester_agent_id),
    )
    .await?;
    Ok(())
}

async fn trim_space_name(tx: &DatabaseTransaction, id: Uuid) -> Result<String, PersonRequestError> {
    Ok(SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_id(&id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?
        .name)
}
