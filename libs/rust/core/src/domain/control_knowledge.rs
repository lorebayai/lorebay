use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse, row_space,
};
use super::key::{KeyKind, format_key};
use super::knowledge::{readable_entry, resolved_display_name};
use super::knowledge_erase::{
    confirm_name, erase_knowledge_locked, erase_preview, erased_reason, require_erase_owner,
};
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use crate::entity::{space_knowledge, space_knowledge_proposal, space_person_request};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, MemberRepository, PinLockRepository,
};
use crate::{
    ApprovalValue, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeTarget,
    PersonRequestEntry, PersonRequestError, TextSanitizer, Write, WriteOperation, messages,
};

pub(super) struct EraseKnowledge;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct EraseReceipt {
    pub entry_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proposal_id: Option<Uuid>,
    number: i64,
    name: String,
    folder: String,
}

fn folder_of(path: &str) -> String {
    path.rsplit_once('/')
        .map_or("", |(folder, _)| folder)
        .to_owned()
}

impl EraseReceipt {
    pub(super) fn from_entry(entry: &space_knowledge::Model) -> Self {
        Self {
            entry_id: entry.id,
            proposal_id: None,
            number: entry.number,
            name: resolved_display_name(entry),
            folder: folder_of(&entry.path),
        }
    }

    pub(super) fn from_proposal(
        child: &space_knowledge_proposal::Model,
        entry: &space_knowledge::Model,
    ) -> Self {
        let path = (child.action == "create")
            .then_some(child.new_path.as_deref())
            .flatten()
            .unwrap_or(&entry.path);
        Self {
            entry_id: entry.id,
            proposal_id: Some(child.id),
            number: entry.number,
            name: super::knowledge_proposal_erase::proposal_name(child, entry),
            folder: folder_of(path),
        }
    }

    pub(super) fn title(&self) -> String {
        let name = MessageValue::Text(self.name.clone());
        let key = MessageValue::Text(format_key(KeyKind::Knowledge, self.number));
        if self.folder.is_empty() {
            message!(
                messages,
                "knowledge-erase-entry-key",
                name = name,
                key = key
            )
        } else {
            message!(
                messages,
                "knowledge-erase-entry-folder",
                name = name,
                key = key,
                folder = MessageValue::Text(self.folder.clone())
            )
        }
        .english()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EraseTarget {
    Entry(Uuid),
    Proposal(Uuid),
}

pub(super) fn erase_target(row: &space_person_request::Model) -> Option<EraseTarget> {
    if row.operation.as_deref() != Some("erase_knowledge") {
        return None;
    }
    let args = row.arguments.as_ref()?;
    if let Some(entry) = args.get("entry").and_then(Value::as_str) {
        return Some(EraseTarget::Entry(entry.parse().ok()?));
    }
    let proposal = args.get("proposal").and_then(Value::as_str)?;
    Some(EraseTarget::Proposal(proposal.parse().ok()?))
}

pub(super) fn erase_entry_prompt() -> String {
    message!(messages, "knowledge-erase-entry-prompt").english()
}

pub(super) fn approved_erase_receipt(row: &space_person_request::Model) -> Option<EraseReceipt> {
    let target = erase_target(row)?;
    if row.status != "resolved" || row.resolution_decision.as_deref() != Some("approve_request") {
        return None;
    }
    let receipt: EraseReceipt = serde_json::from_value(row.details.clone()?).ok()?;
    let matches = match target {
        EraseTarget::Entry(entry) => receipt.proposal_id.is_none() && receipt.entry_id == entry,
        EraseTarget::Proposal(proposal) => receipt.proposal_id == Some(proposal),
    };
    matches.then_some(receipt)
}

pub(super) async fn keep_erase_receipt(
    write: &Write<'_>,
    row: &mut space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let Some((target, space)) = erase_target(row).zip(row.space_id) else {
        return Ok(());
    };
    let receipt = match target {
        EraseTarget::Entry(id) => {
            let target =
                KnowledgeTarget::from_reference(id.to_string()).map_err(KnowledgeError::from)?;
            let entry = find_entry(write.transaction(), &space.to_string(), &target)
                .await?
                .ok_or(KnowledgeError::NotFound)?;
            EraseReceipt::from_entry(&entry)
        }
        EraseTarget::Proposal(id) => {
            let (child, entry) =
                read_proposal(write.transaction(), &space.to_string(), &id.to_string())
                    .await?
                    .ok_or(KnowledgeError::NotFound)?;
            EraseReceipt::from_proposal(&child, &entry)
        }
    };
    row.details = Some(serde_json::to_value(receipt).map_err(anyhow::Error::from)?);
    Ok(())
}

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
                .prompt(erase_entry_prompt())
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
            erase_knowledge_locked(
                write,
                approver,
                &row_space(row)?.to_string(),
                EraseKnowledgeInput {
                    target: args
                        .entry
                        .map(KnowledgeTarget::from_reference)
                        .transpose()
                        .map_err(KnowledgeError::from)?,
                    proposal: args.proposal,
                    confirm: true,
                    name: Some(args.name),
                },
            )
            .await?;
            Ok(())
        }
        .boxed()
    }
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
