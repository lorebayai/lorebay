use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change_reading::{ChangeReading, ReadingLine};
use super::control_operations::{
    ControlOperation, ControlRequest, ResolveAsk, ResolvedAsk, Verdict, lock_request_and_space,
    parse, row_space,
};
use super::key::{KeyKind, format_key};
use super::knowledge::{policy_readable_entries, readable_entry, resolved_display_name};
use super::knowledge_erase::{
    EraseKnowledgePreview, confirm_name, erase_knowledge_locked, erase_preview, erased_reason,
    require_erase_owner,
};
use super::knowledge_erase_version::remaining_content;
use super::person_request_list::approval_values;
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, check_space_membership};
use crate::entity::{space_knowledge, space_knowledge_proposal, space_person_request};
use crate::messages;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, MemberRepository, PersonRequestRepository,
    PinLockRepository,
};
use crate::{
    ApprovalValue, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, KnowledgeTarget,
    PersonRequestEntry, PersonRequestError, StoredReason, TargetKind, TextSanitizer, Write,
    WriteOperation,
};

pub(super) struct EraseKnowledge;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct EraseReceipt {
    pub entry_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proposal_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<i64>,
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
            version: None,
            number: entry.number,
            name: resolved_display_name(entry),
            folder: folder_of(&entry.path),
        }
    }

    pub(super) fn with_version(mut self, version: Option<i64>) -> Self {
        self.version = version;
        self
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
            version: None,
            number: entry.number,
            name: super::knowledge_proposal_erase::proposal_name(child, entry),
            folder: folder_of(path),
        }
    }

    pub(super) fn title(&self) -> String {
        let name = MessageValue::Text(erasure_subject(&self.name, self.version));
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

pub(super) fn erase_version(row: &space_person_request::Model) -> Option<i64> {
    if row.operation.as_deref() != Some("erase_knowledge") {
        return None;
    }
    row.arguments.as_ref()?.get("version")?.as_i64()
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
            let version = erase_version(row);
            let target =
                KnowledgeTarget::from_reference(id.to_string()).map_err(KnowledgeError::from)?;
            let entry = find_entry(write.transaction(), &space.to_string(), &target, version)
                .await?
                .ok_or(KnowledgeError::NotFound)?;
            EraseReceipt::from_entry(&entry).with_version(version)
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
    #[serde(default)]
    #[builder(default = None)]
    version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredEraseArguments {
    #[serde(default)]
    #[builder(default = None)]
    entry: Option<String>,
    #[serde(default)]
    #[builder(default = None)]
    proposal: Option<String>,
    name: String,
    #[serde(default)]
    #[builder(default = None)]
    version: Option<i64>,
    #[serde(default)]
    #[builder(default = false)]
    erases_entry: bool,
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
            erasure_subject(
                arguments["name"].as_str().unwrap_or_default(),
                arguments["version"].as_i64()
            )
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
            if let Some(id) = args.proposal {
                let exists = read_proposal(tx, &row_space(row)?.to_string(), &id)
                    .await?
                    .is_some();
                return Ok(if exists {
                    Verdict::Ready(None)
                } else {
                    Verdict::Gone {
                        cause: "knowledge_erased",
                        words: erased_reason(),
                    }
                });
            }
            let target =
                KnowledgeTarget::from_reference(args.entry.ok_or(KnowledgeError::NotFound)?)
                    .map_err(KnowledgeError::from)?;
            let Some(entry) =
                find_entry(tx, &row_space(row)?.to_string(), &target, args.version).await?
            else {
                return Ok(Verdict::Gone {
                    cause: "knowledge_erased",
                    words: erased_reason(),
                });
            };
            if let Some(number) = args.version.filter(|_| !args.erases_entry)
                && remaining_content(tx, entry.id, number).await?.is_none()
            {
                return Ok(Verdict::Gone {
                    cause: "knowledge.erasure_scope_expanded",
                    words: StoredReason::coded(
                        "knowledge.erasure_scope_expanded",
                        message!(messages, "knowledge-erasure-scope-expanded"),
                    ),
                });
            }
            Ok(Verdict::Ready(None))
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
            let name = current.map_or(args.name, |current| current.name);
            let result = erase_knowledge_locked(
                write,
                approver,
                &space,
                EraseKnowledgeInput {
                    version: args.version,
                    target: args
                        .entry
                        .map(KnowledgeTarget::from_reference)
                        .transpose()
                        .map_err(KnowledgeError::from)?,
                    proposal: args.proposal,
                    confirm: crate::RemovalConfirmation::Approved,
                    name: Some(name),
                },
            )
            .await?;
            if let Some(notice) = result.notice {
                save_erasure_notice(write, row, notice).await?;
            }
            Ok(())
        }
        .boxed()
    }
    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let args = stored_arguments(row)?;
            let space = row_space(row)?.to_string();
            let current = current_preview(write.transaction(), &space, &args).await?;
            let Some(current) = current else {
                return Ok(None);
            };
            let policy = write.state().caller_policy();
            let entry = vec![current.entry];
            let tx = write.transaction();
            let readable = policy_readable_entries(policy, tx, Some(approver), entry).await?;
            // A refusal, like the card's title, names the entry only to who may read it.
            let subject = erasure_subject(&current.name, args.version);
            let unseen = (!readable.is_empty()).then(|| ReadingLine::stated("Erases", subject));
            let reading = ChangeReading::builder()
                .lines(erase_lines(current.id, &current.preview))
                .unseen(unseen);
            Ok(Some(reading.build()))
        }
        .boxed()
    }
}

struct CurrentErasure {
    /// The entry's ID, or the proposal's when only that is erased.
    id: Uuid,
    name: String,
    preview: EraseKnowledgePreview,
    entry: space_knowledge::Model,
}

async fn current_preview(
    tx: &DatabaseTransaction,
    space: &str,
    args: &StoredEraseArguments,
) -> Result<Option<CurrentErasure>, PersonRequestError> {
    if let Some(id) = args.proposal.as_deref() {
        let Some((child, entry)) = read_proposal(tx, space, id).await? else {
            return Ok(None);
        };
        let preview = super::knowledge_proposal_erase::proposal_preview(tx, &child).await?;
        let name = super::knowledge_proposal_erase::proposal_name(&child, &entry);
        return Ok(Some(CurrentErasure {
            id: child.id,
            name,
            preview,
            entry,
        }));
    }
    let reference = args.entry.clone().ok_or(KnowledgeError::NotFound)?;
    let target = KnowledgeTarget::from_reference(reference).map_err(KnowledgeError::from)?;
    let Some(entry) = find_entry(tx, space, &target, args.version).await? else {
        return Ok(None);
    };
    let preview = erase_preview(tx, &entry, args.version).await?;
    Ok(Some(CurrentErasure {
        id: entry.id,
        name: resolved_display_name(&entry),
        preview,
        entry,
    }))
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

async fn save_erasure_notice(
    write: &Write<'_>,
    row: &ControlRequest,
    notice: Message,
) -> Result<(), PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let stored = requests
        .by_id(&row.id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let mut values = approval_values(stored.values.as_ref()).map_err(anyhow::Error::from)?;
    values.push(
        ApprovalValue::builder()
            .name(message!(messages, "knowledge-erase-outcome").english())
            .value(notice.english())
            .build(),
    );
    let mut active = stored.into_active_model();
    active.values = Set(Some(
        serde_json::to_value(values).map_err(anyhow::Error::from)?,
    ));
    requests.update(active).await?;
    Ok(())
}

fn stored_arguments(row: &ControlRequest) -> Result<StoredEraseArguments, PersonRequestError> {
    let mut args: StoredEraseArguments =
        serde_json::from_value(row.arguments.clone().unwrap_or_default())
            .map_err(anyhow::Error::from)?;
    args.erases_entry |= args.proposal.is_none() && args.version.is_none();
    Ok(args)
}

async fn find_entry(
    tx: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
    number: Option<i64>,
) -> Result<Option<space_knowledge::Model>, PersonRequestError> {
    let entry = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(space, target, false)
        .await?
        .filter(|entry| entry.latest_version.is_some());
    if let (Some(entry), Some(number)) = (&entry, number) {
        let version = crate::repository::KnowledgeVersionRepository::builder()
            .connection(tx)
            .build()
            .find_by_number(&entry.id.to_string(), number)
            .await?;
        if version.is_none_or(|version| version.erased_at.is_some()) {
            return Ok(None);
        }
    }
    Ok(entry)
}

fn erasure_subject(name: &str, version: Option<i64>) -> String {
    version.map_or_else(|| name.to_owned(), |number| format!("v{number} of {name}"))
}

async fn resolve_target(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    space: &str,
    args: &EraseArguments,
) -> Result<(Value, super::EraseKnowledgePreview), PersonRequestError> {
    if let Some(id) = args.proposal.as_deref() {
        if args.entry.is_some() || args.version.is_some() {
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
    .filter(|entry| {
        (entry.deleted_at.is_none() || args.version.is_some()) && entry.latest_version.is_some()
    })
    .ok_or(KnowledgeError::NotFound)?;
    confirm_name(&entry, Some(&args.name))?;
    let preview = erase_preview(write.transaction(), &entry, args.version).await?;
    Ok((
        json!({
            "entry": entry.id,
            "name": args.name,
            "version": args.version,
            "erases_entry": preview.erases_entry
        }),
        preview,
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
