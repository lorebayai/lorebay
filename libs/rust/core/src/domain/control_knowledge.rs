use futures_util::{FutureExt, future::BoxFuture};
use sea_orm::DatabaseTransaction;
use serde::Deserialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change_reading::{ChangeReading, ReadingLine};
use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse, row_space,
};
use super::knowledge::readable_entry;
use super::knowledge_erase::{
    EraseKnowledgePreview, confirm_name, erase_knowledge_locked, erase_preview, erased_reason,
    require_erase_owner,
};
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use crate::entity::space_knowledge;
use crate::repository::{KnowledgeRepository, MemberRepository, PinLockRepository};
use crate::{
    ApprovalValue, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeTarget,
    PersonRequestEntry, PersonRequestError, TextSanitizer, Write, WriteOperation,
};

pub(super) struct EraseKnowledge;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct EraseArguments {
    entry: String,
    name: String,
}

impl ControlOperation for EraseKnowledge {
    fn name(&self) -> &'static str {
        "erase_knowledge"
    }
    fn operation(&self) -> WriteOperation {
        WriteOperation::EraseKnowledge
    }
    fn asks(
        &self,
        _place: &str,
        _target: Option<&PersonRequestEntry>,
        arguments: &Value,
    ) -> String {
        format!(
            "erasing {} for good",
            arguments["name"].as_str().unwrap_or_default()
        )
    }
    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
            let found =
                check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            require_erase_owner(&found.space, found.role)?;
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }
    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let space = ask.space()?.to_string();
            let args: EraseArguments = parse(ask.arguments)?;
            let target = KnowledgeTarget::from_reference(args.entry.clone())
                .map_err(KnowledgeError::from)?;
            let entries = KnowledgeRepository::builder()
                .connection(write.transaction())
                .build();
            let entry = readable_entry(
                &entries,
                &ask.approver.tenant_id,
                &space,
                &target,
                ask.approver,
            )
            .await?
            .filter(|entry| entry.deleted_at.is_none() && entry.latest_version.is_some())
            .ok_or(KnowledgeError::NotFound)?;
            confirm_name(&entry, Some(&args.name))?;
            let preview = erase_preview(write.transaction(), &entry).await?;
            let values: Vec<_> = preview
                .words()
                .into_iter()
                .map(|words| {
                    ApprovalValue::builder()
                        .name("Erases")
                        .value(words.english())
                        .build()
                })
                .collect();
            Ok(ResolvedAsk::builder()
                .arguments(json!({"entry":entry.id,"name":args.name}))
                .prompt(erase_prompt(&args.name))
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
            let space = row_space(observed)?;
            lock_control_caller(write, caller).await?;
            PinLockRepository(write.transaction())
                .lock(observed.tenant_id, space)
                .await?;
            MemberRepository::builder()
                .connection(write.transaction())
                .build()
                .lock_space(&space.to_string())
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
            let args = stored_arguments(row)?;
            let target =
                KnowledgeTarget::from_reference(args.entry).map_err(KnowledgeError::from)?;
            Ok(
                if find_entry(tx, &row_space(row)?.to_string(), &target)
                    .await?
                    .is_some()
                {
                    Verdict::Ready(None)
                } else {
                    Verdict::Gone {
                        cause: "knowledge_erased",
                        words: erased_reason(),
                    }
                },
            )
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
            let args = stored_arguments(row)?;
            erase_knowledge_locked(
                write,
                approver,
                &row_space(row)?.to_string(),
                EraseKnowledgeInput {
                    target: KnowledgeTarget::from_reference(args.entry)
                        .map_err(KnowledgeError::from)?,
                    confirm: true,
                    name: Some(args.name),
                },
            )
            .await?;
            Ok(())
        }
        .boxed()
    }
    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        _approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let args = stored_arguments(row)?;
            let target =
                KnowledgeTarget::from_reference(args.entry).map_err(KnowledgeError::from)?;
            let tx = write.transaction();
            let space = row_space(row)?.to_string();
            let Some(entry) = find_entry(tx, &space, &target).await? else {
                return Ok(None);
            };
            let preview = erase_preview(tx, &entry).await?;
            let reading = ChangeReading::builder()
                .action(erase_prompt(&args.name))
                .lines(erase_lines(entry.id, &preview));
            Ok(Some(reading.build()))
        }
        .boxed()
    }
}

fn erase_prompt(name: &str) -> String {
    format!("Erase {name} for good")
}

// What an erasure takes may be less than read, never more.
fn erase_lines(entry: Uuid, preview: &EraseKnowledgePreview) -> Vec<ReadingLine> {
    let counts = [
        ("versions", preview.versions),
        ("proposals", preview.proposals),
        ("comments", preview.comments),
        ("pins", preview.pins),
    ];
    let mut words = preview.words().into_iter().map(|words| words.english());
    let counted = counts.into_iter().zip(words.by_ref());
    let mut lines: Vec<_> = counted
        .map(|((kind, amount), words)| {
            ReadingLine::counted("Erases", words, [(format!("{entry} {kind}"), amount)])
        })
        .collect();
    lines.extend(words.map(|words| ReadingLine::stated("Erases", words)));
    lines
}

fn stored_arguments(row: &ControlRequest) -> Result<EraseArguments, PersonRequestError> {
    serde_json::from_value(row.arguments.clone().unwrap_or_default())
        .map_err(anyhow::Error::from)
        .map_err(Into::into)
}

async fn find_entry(
    tx: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<Option<space_knowledge::Model>, PersonRequestError> {
    Ok(KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(space, target, false)
        .await?
        .filter(|entry| entry.latest_version.is_some()))
}
