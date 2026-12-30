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
use super::knowledge::{readable_entry, resolved_display_name};
use super::knowledge_erase::{
    EraseKnowledgePreview, confirm_name, erase_knowledge_locked, erase_preview, erased_reason,
    require_erase_owner,
};
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use crate::entity::{space_knowledge, space_knowledge_proposal};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, MemberRepository, PinLockRepository,
};
use crate::{
    ApprovalValue, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeTarget,
    PersonRequestEntry, PersonRequestError, TargetKind, TextSanitizer, Write, WriteOperation,
};

pub(super) struct EraseKnowledge;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct EraseArguments {
    entry: Option<String>,
    proposal: Option<String>,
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
            let args: EraseArguments = parse(ask.arguments.clone())?;
            let (arguments, preview) = resolve_target(write, &ask, &space, &args).await?;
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
                .arguments(arguments)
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
            let exists = if let Some(id) = args.proposal {
                read_proposal(tx, &row_space(row)?.to_string(), &id)
                    .await?
                    .is_some()
            } else {
                let target =
                    KnowledgeTarget::from_reference(args.entry.ok_or(KnowledgeError::NotFound)?)
                        .map_err(KnowledgeError::from)?;
                find_entry(tx, &row_space(row)?.to_string(), &target)
                    .await?
                    .is_some()
            };
            Ok(if exists {
                Verdict::Ready(None)
            } else {
                Verdict::Gone {
                    cause: "knowledge_erased",
                    words: erased_reason(),
                }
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
            let args = stored_arguments(row)?;
            let space = row_space(row)?.to_string();
            // The entry may be renamed after the ask; the reading holds the approver to today's name.
            let current = current_preview(write.transaction(), &space, &args).await?;
            let name = current.map_or(args.name, |(_, name, _)| name);
            erase_knowledge_locked(
                write,
                approver,
                &space,
                EraseKnowledgeInput {
                    target: args
                        .entry
                        .map(KnowledgeTarget::from_reference)
                        .transpose()
                        .map_err(KnowledgeError::from)?,
                    proposal: args.proposal,
                    confirm: true,
                    name: Some(name),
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
            let space = row_space(row)?.to_string();
            let current = current_preview(write.transaction(), &space, &args).await?;
            let Some((id, name, preview)) = current else {
                return Ok(None);
            };
            let reading = ChangeReading::builder()
                .action(erase_prompt(&name))
                .lines(erase_lines(id, &preview));
            Ok(Some(reading.build()))
        }
        .boxed()
    }
}

async fn current_preview(
    tx: &DatabaseTransaction,
    space: &str,
    args: &EraseArguments,
) -> Result<Option<(Uuid, String, EraseKnowledgePreview)>, PersonRequestError> {
    if let Some(id) = args.proposal.as_deref() {
        let Some((child, entry)) = read_proposal(tx, space, id).await? else {
            return Ok(None);
        };
        let preview = super::knowledge_proposal_erase::proposal_preview(tx, &child).await?;
        let name = super::knowledge_proposal_erase::proposal_name(&child, &entry);
        return Ok(Some((child.id, name, preview)));
    }
    let reference = args.entry.clone().ok_or(KnowledgeError::NotFound)?;
    let target = KnowledgeTarget::from_reference(reference).map_err(KnowledgeError::from)?;
    let Some(entry) = find_entry(tx, space, &target).await? else {
        return Ok(None);
    };
    let preview = erase_preview(tx, &entry).await?;
    Ok(Some((entry.id, resolved_display_name(&entry), preview)))
}

fn erase_prompt(name: &str) -> String {
    format!("Erase {name} for good")
}

// What an erasure takes may be less than read, never more.
fn erase_lines(id: Uuid, preview: &EraseKnowledgePreview) -> Vec<ReadingLine> {
    let mut counts = vec![
        ("proposals", preview.proposals),
        ("comments", preview.comments),
        ("pins", preview.pins),
    ];
    // A proposal's preview has no versions line.
    if preview.target != TargetKind::KnowledgeProposal {
        counts.insert(0, ("versions", preview.versions));
    }
    let mut words = preview.words().into_iter().map(|words| words.english());
    let counted = counts.into_iter().zip(words.by_ref());
    let mut lines: Vec<_> = counted
        .map(|((kind, amount), words)| {
            ReadingLine::counted("Erases", words, [(format!("{id} {kind}"), amount)])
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

async fn resolve_target(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    space: &str,
    args: &EraseArguments,
) -> Result<(Value, super::EraseKnowledgePreview), PersonRequestError> {
    if let Some(id) = args.proposal.as_deref() {
        if args.entry.is_some() {
            return Err(crate::KnowledgeInputError::InvalidTarget.into());
        }
        let (child, entry) = read_proposal(write.transaction(), space, id)
            .await?
            .ok_or(KnowledgeError::NotFound)?;
        if child.status == "pending" {
            return Err(KnowledgeError::ProposalOpen {
                proposal: child.id.to_string(),
            }
            .into());
        }
        if super::knowledge_proposal_erase::proposal_name(&child, &entry) != args.name {
            return Err(KnowledgeError::ConfirmMismatch.into());
        }
        return Ok((
            json!({"proposal":child.id,"name":args.name}),
            super::knowledge_proposal_erase::proposal_preview(write.transaction(), &child).await?,
        ));
    }
    let target = KnowledgeTarget::from_reference(
        args.entry
            .clone()
            .ok_or(crate::KnowledgeInputError::InvalidTarget)?,
    )
    .map_err(KnowledgeError::from)?;
    let entries = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let entry = readable_entry(
        &entries,
        &ask.approver.tenant_id,
        space,
        &target,
        ask.approver,
    )
    .await?
    .filter(|entry| entry.deleted_at.is_none() && entry.latest_version.is_some())
    .ok_or(KnowledgeError::NotFound)?;
    confirm_name(&entry, Some(&args.name))?;
    Ok((
        json!({"entry":entry.id,"name":args.name}),
        erase_preview(write.transaction(), &entry).await?,
    ))
}

async fn read_proposal(
    tx: &DatabaseTransaction,
    space: &str,
    id: &str,
) -> Result<Option<(space_knowledge_proposal::Model, space_knowledge::Model)>, PersonRequestError> {
    let child = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .by_id(id)
        .await?
        .filter(|child| child.space_id.to_string() == space && child.erased_at.is_none());
    let Some(child) = child else {
        return Ok(None);
    };
    let entry = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&[child.knowledge_id])
        .await?
        .pop();
    Ok(entry.map(|entry| (child, entry)))
}
