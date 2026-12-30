use std::collections::{BTreeMap, BTreeSet};

use lorebay_messages::{Message, Value, message};
use sea_orm::{Set, TryIntoModel};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{named_entry, readable_entries, redact_removed_for_agent, restore_version};
use super::knowledge_flags::KnowledgeFlagCode;
use super::knowledge_marks::{group_marks_by_entry, has_second_party_mark, overdue_review_date};
use super::knowledge_provenance::{ProvenanceSource, version_parties};
use super::knowledge_rebase::{
    EntrySnapshot, rebase_open_proposals, rebased, stale_open_proposals,
};
use super::person_request_apply::{LockedProposalChild, lock_proposal_rows};
use super::person_request_events::request_event_metadata;
use super::person_requests::{PreparedBatch, new_parent, persist_batches, person_request_result};
use super::request_arrivals::queue_taken_back;
use super::request_ask::invalid;
use super::request_not_me::{
    check_reopened_waiter, decision_noun, not_me_space, preview_matches, reopen_parent,
    reopened_proposal,
};
use super::request_relays::{RelayAct, RelayTarget, relay_gate, relay_words};
use super::short_links::{LinkKind, reserve_link_token};
use super::space_access::{READ_ROLES, check_space};
use super::stored::{require_stored_id, stored_time};
use super::time::now_millis;
use super::{
    DisplayNameChange, KnowledgeChanges, KnowledgeEntry, KnowledgeTarget, PersonRequest,
    PersonRequestError, SpaceAccessError, SpaceRole,
};
use crate::entity::{
    space, space_knowledge as entry, space_knowledge_mark as mark,
    space_knowledge_proposal as proposal, space_knowledge_version as version,
    space_person_request as request, space_request_relay as relay,
};
use crate::events::{KNOWLEDGE_TAKEN_BACK, REQUEST_CREATED};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeMarkRepository, KnowledgeProposalRepository, KnowledgeRepository,
    KnowledgeVersionRepository, PersonRepository, RequestRelayRepository, SpaceRepository,
};
use crate::{CallTarget, Caller, LibraryState, OperationAccess, Write, WriteOperation};

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NotMeKnowledgeInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub mark: Option<String>,
    #[serde(default)]
    #[builder(default = false)]
    pub confirm: bool,
    #[serde(default)]
    #[builder(default = None)]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub preview: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeTakenBack {
    pub entry: KnowledgeEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<crate::RequestRead<PersonRequest>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TakeBackPath {
    InForce,
    Removed,
    Reversing,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TakeBackContext {
    locked: LockedProposalChild,
    relay: relay::Model,
    path: TakeBackPath,
    version: version::Model,
    previous: Option<version::Model>,
    old_path_free: bool,
}

impl TakeBackContext {
    fn removes_entry(&self) -> bool {
        self.locked.proposal.action == "create"
            || self
                .previous
                .as_ref()
                .is_some_and(|row| row.kind == "deletion")
    }
}

pub async fn not_me_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
    input: NotMeKnowledgeInput,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::NotMeKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    let (version, mark) = match (input.version, input.mark.clone()) {
        (Some(version), None) => (Some(version), None),
        (None, Some(mark)) => (None, Some(mark)),
        _ => {
            return Err(invalid(
                "version",
                message!(messages, "core-validation-failed-knowledge-not-me-target"),
            ));
        }
    };
    if let Some(mark_id) = mark {
        return take_back_mark(write, caller, space, &target, (&mark_id, input)).await;
    }
    let version = version.ok_or(PersonRequestError::NotFound)?;
    if version < 1 {
        return Err(invalid(
            "version",
            message!(messages, "core-validation-failed-positive-version"),
        ));
    }
    let context = take_back_context(write, caller, space, &target, version).await?;
    let sign_in = relay_gate(
        write,
        caller,
        RelayTarget::Entry(&context.locked.parent, &context.locked.entry),
        (input.quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    let preview = vec![take_back_preview(write, caller, &context).await?];
    let noun = decision_noun(("knowledge", None), Some("approve_request"));
    if !input.confirm {
        return Err(PersonRequestError::ConfirmRequired { noun, preview });
    }
    if let Some(sent) = input.preview.as_deref()
        && !preview_matches(write.handle().catalogs().offered(), &preview, sent)
    {
        return Err(PersonRequestError::PreviewChanged { noun, preview });
    }
    let words = relay_words(
        write,
        caller,
        RelayTarget::Entry(&context.locked.parent, &context.locked.entry),
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    let removed = words.map_or_else(Vec::new, |words| words.removed);
    apply_take_back(write, caller, context, removed).await
}

/// Reads a taken-back approval (with `request_id`) or taken-back mark (with `is_mark = true`).
pub async fn read_knowledge_taken_back(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
    target_id: &str,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    read_knowledge_taken_back_kind(state, caller, entry_id, target_id, false).await
}

/// Reads a taken-back relayed mark after verifying current entry readability.
pub async fn read_knowledge_mark_taken_back(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
    mark_id: &str,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    read_knowledge_taken_back_kind(state, caller, entry_id, mark_id, true).await
}

async fn read_knowledge_taken_back_kind(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
    target_id: &str,
    is_mark: bool,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    state
        .run_read(
            caller,
            WriteOperation::NotMeKnowledge,
            CallTarget::None,
            async |handle| {
                let repository = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let space = repository
                    .space_of(&caller.tenant_id, entry_id, false)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &space.to_string(),
                    READ_ROLES,
                )
                .await?;
                let raw_entry = repository
                    .by_ids(&[require_stored_id(entry_id)?])
                    .await?
                    .into_iter()
                    .find(|row| row.latest_version.is_some())
                    .ok_or(PersonRequestError::NotFound)?;
                let entry =
                    readable_entries(state, handle.transaction(), Some(caller), vec![raw_entry])
                        .await?
                        .into_iter()
                        .next()
                        .ok_or(PersonRequestError::NotFound)?;
                let version = super::knowledge::latest(handle.transaction(), &entry).await?;
                let mut entry = named_entry((state, caller), handle, entry, version).await?;
                redact_removed_for_agent(caller, &mut entry);
                let request = if is_mark {
                    None
                } else {
                    Some(taken_back_request((state, handle), caller, space, target_id).await?)
                };
                Ok(KnowledgeTakenBack {
                    entry,
                    request,
                    removed: Vec::new(),
                })
            },
        )
        .await
}

async fn taken_back_request(
    (state, handle): (&LibraryState, crate::OperationHandle<'_>),
    caller: &Caller,
    space: Uuid,
    request_id: &str,
) -> Result<crate::RequestRead<PersonRequest>, PersonRequestError> {
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        Some(&space.to_string()),
        ItemRef::Id(request_id),
    )
    .await?;
    let words = super::request_reads::task_request_words((state, handle.transaction()), caller)
        .await
        .map_err(super::agent_waiting_list::audience_refusal)?;
    Ok(match &words {
        Some(words) => super::request_reads::waiting_read(&request.details, words),
        None => request.into(),
    })
}

async fn take_back_mark(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
    (raw_mark, input): (&str, NotMeKnowledgeInput),
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    let space_auth = not_me_space(write, caller, space).await?;
    let tenant_id = space_auth.space.tenant_id;
    let space_id = space_auth.space.id;
    let mark_id = Uuid::parse_str(raw_mark).map_err(|_| PersonRequestError::NotFound)?;
    let person_id = require_stored_id(caller.person_id())?;
    let entry_row = lock_readable_mark_entry(write, caller, space_id, target).await?;
    let (mark_row, relay_row) = load_mark_for_take_back(
        write,
        (tenant_id, space_id, person_id),
        (&entry_row, mark_id),
    )
    .await?;
    let sign_in = relay_gate(
        write,
        caller,
        RelayTarget::Mark(&entry_row),
        (input.quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    let preview = mark_take_back_preview(write, space_auth.role, &entry_row, &mark_row).await?;
    let noun = decision_noun(("knowledge", None), Some("up_to_date_knowledge"));
    if !input.confirm {
        return Err(PersonRequestError::ConfirmRequired { noun, preview });
    }
    if let Some(sent) = input.preview.as_deref()
        && !preview_matches(write.handle().catalogs().offered(), &preview, sent)
    {
        return Err(PersonRequestError::PreviewChanged { noun, preview });
    }
    let words = relay_words(
        write,
        caller,
        RelayTarget::Mark(&entry_row),
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    let removed = words.map_or_else(Vec::new, |words| words.removed);
    apply_mark_take_back(write, caller, (&entry_row, &mark_row, relay_row), removed).await
}

async fn lock_readable_mark_entry(
    write: &Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    target: &KnowledgeTarget,
) -> Result<entry::Model, PersonRequestError> {
    let entries = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let raw_entry = entries
        .target(&space_id.to_string(), target, false)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let locked_entry = entries
        .lock_space_ids(
            raw_entry.tenant_id,
            raw_entry.space_id,
            &BTreeSet::from([raw_entry.id]),
        )
        .await?
        .into_iter()
        .find(|row| row.id == raw_entry.id)
        .ok_or(PersonRequestError::NotFound)?;
    readable_entries(
        write.state(),
        write.transaction(),
        Some(caller),
        vec![locked_entry],
    )
    .await?
    .into_iter()
    .next()
    .ok_or(PersonRequestError::NotFound)
}

async fn load_mark_for_take_back(
    write: &Write<'_>,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    (entry_row, mark_id): (&entry::Model, Uuid),
) -> Result<(mark::Model, relay::Model), PersonRequestError> {
    let mark_row = KnowledgeMarkRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(tenant_id, &[mark_id])
        .await?
        .into_iter()
        .find(|row| row.space_id == space_id && row.knowledge_id == entry_row.id)
        .ok_or(PersonRequestError::NotFound)?;
    let relay_row = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_by_id(tenant_id, mark_id)
        .await?;
    let relay_row = match relay_row {
        Some(relay)
            if relay.operation == "up_to_date_knowledge" && relay.person_id == person_id =>
        {
            if relay.voided_at.is_some() {
                return Err(PersonRequestError::AlreadyVoided);
            }
            relay
        }
        None if mark_row.marked_by == person_id => {
            let noun = Value::Message(decision_noun(
                ("knowledge", None),
                Some("up_to_date_knowledge"),
            ));
            return Err(invalid(
                "mark",
                message!(messages, "core-validation-failed-own-decision", noun = noun),
            ));
        }
        _ => return Err(PersonRequestError::NotFound),
    };
    Ok((mark_row, relay_row))
}

async fn mark_take_back_preview(
    write: &Write<'_>,
    role: SpaceRole,
    entry_row: &entry::Model,
    mark_row: &mark::Model,
) -> Result<Vec<Message>, PersonRequestError> {
    let name = entry_row.display_name.as_deref().unwrap_or(&entry_row.path);
    let mut lines = vec![message!(
        messages,
        "knowledge-take-back-mark",
        name = Value::Text(name.to_owned())
    )];
    let raised = flags_raised_without_mark(write.transaction(), entry_row, mark_row, role).await?;
    for flag in raised {
        let line = match flag {
            KnowledgeFlagCode::ReviewDatePassed => {
                message!(messages, "knowledge-take-back-mark-raises-review-date")
            }
            KnowledgeFlagCode::ChangedSinceMarkedUpToDate => {
                message!(messages, "knowledge-take-back-mark-raises-changed")
            }
            _ => continue,
        };
        lines.push(line);
    }
    Ok(lines)
}

async fn flags_raised_without_mark(
    tx: &sea_orm::DatabaseTransaction,
    entry_row: &entry::Model,
    mark_row: &mark::Model,
    role: SpaceRole,
) -> Result<Vec<KnowledgeFlagCode>, PersonRequestError> {
    let Some(latest_ver) = entry_row.latest_version else {
        return Ok(Vec::new());
    };
    let version_row = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .find_by_number(&entry_row.id.to_string(), latest_ver)
        .await?;
    let Some(version_row) = version_row else {
        return Ok(Vec::new());
    };
    let all_marks = KnowledgeMarkRepository::builder()
        .connection(tx)
        .build()
        .for_entries(entry_row.tenant_id, &[entry_row.id])
        .await?;
    let without: Vec<mark::Model> = all_marks
        .iter()
        .filter(|item| item.id != mark_row.id)
        .cloned()
        .collect();
    let grouped_with = group_marks_by_entry(&all_marks);
    let grouped_without = group_marks_by_entry(&without);
    let with_marks = grouped_with
        .get(&entry_row.id)
        .map_or(&[][..], Vec::as_slice);
    let without_marks = grouped_without
        .get(&entry_row.id)
        .map_or(&[][..], Vec::as_slice);
    let today = super::request_decide::live_database_now(tx)
        .await?
        .date_naive();
    let party = version_parties(tx, &[ProvenanceSource::from(&version_row)])
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();
    let mut raised = Vec::new();
    let review_before = overdue_review_date(entry_row, &version_row, with_marks, today).is_some();
    let review_after = overdue_review_date(entry_row, &version_row, without_marks, today).is_some();
    if !review_before && review_after && KnowledgeFlagCode::ReviewDatePassed.visible_to(role) {
        raised.push(KnowledgeFlagCode::ReviewDatePassed);
    }
    let changed_before = party.second_party || has_second_party_mark(with_marks, latest_ver);
    let changed_after = party.second_party || has_second_party_mark(without_marks, latest_ver);
    if changed_before
        && !changed_after
        && KnowledgeFlagCode::ChangedSinceMarkedUpToDate.visible_to(role)
    {
        raised.push(KnowledgeFlagCode::ChangedSinceMarkedUpToDate);
    }
    Ok(raised)
}

async fn apply_mark_take_back(
    write: &mut Write<'_>,
    caller: &Caller,
    (entry_row, mark_row, locked_relay): (&entry::Model, &mark::Model, relay::Model),
    removed: Vec<String>,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    let relays = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build();
    if locked_relay.voided_at.is_some() {
        return Err(PersonRequestError::NotFound);
    }
    let actor = require_stored_id(caller.person_id())?;
    let now = write.now_millis()?;
    relays.void(locked_relay, actor, now).await?;
    let mut knowledge_ref = object_refs("knowledge", entry_row.id, Some(entry_row.space_id));
    knowledge_ref.version = Some(mark_row.version);
    let metadata = BTreeMap::from([
        ("decision".into(), json!(mark_row.id.to_string())),
        ("mark_id".into(), json!(mark_row.id.to_string())),
        ("version".into(), json!(mark_row.version)),
        ("taken_back_by".into(), json!(actor.to_string())),
    ]);
    write.record_kind_metadata(
        WriteOperation::NotMeKnowledge,
        KNOWLEDGE_TAKEN_BACK,
        &caller.tenant_id,
        (vec![knowledge_ref], metadata),
    );
    let version = super::knowledge::latest(write.transaction(), entry_row).await?;
    let mut entry = named_entry(
        (write.state(), caller),
        write.handle(),
        entry_row.clone(),
        version,
    )
    .await?;
    redact_removed_for_agent(caller, &mut entry);
    Ok(KnowledgeTakenBack {
        entry,
        request: None,
        removed,
    })
}

async fn take_back_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
    number: i64,
) -> Result<TakeBackContext, PersonRequestError> {
    let space = not_me_space(write, caller, space).await?;
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .target(&space.space.id.to_string(), target, false)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let (version, relay) = observed_approval(write, caller, &entry, number).await?;
    let (locked, relay) = lock_approval_target(write, caller, relay).await?;
    let versions = KnowledgeVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let latest = versions
        .by_number(
            &entry.id.to_string(),
            locked
                .entry
                .latest_version
                .ok_or(PersonRequestError::NotFound)?,
        )
        .await?;
    let path = if latest.version == number
        && matches!(locked.parent.status.as_str(), "pending" | "resolved")
    {
        TakeBackPath::InForce
    } else if latest.kind == "deletion" && latest.version != number {
        TakeBackPath::Removed
    } else {
        TakeBackPath::Reversing
    };
    check_take_back_waiter(write, caller, &locked, path).await?;
    let previous = if number > 1 {
        Some(
            versions
                .before(entry.id, number)
                .await?
                .ok_or(PersonRequestError::NotFound)?,
        )
    } else {
        None
    };
    let old_path_free = restore_path_available(write, &locked, path).await?;
    Ok(TakeBackContext {
        locked,
        relay,
        path,
        version,
        previous,
        old_path_free,
    })
}

async fn check_take_back_waiter(
    write: &Write<'_>,
    caller: &Caller,
    locked: &LockedProposalChild,
    path: TakeBackPath,
) -> Result<(), PersonRequestError> {
    if path == TakeBackPath::InForce {
        return check_reopened_waiter(write, caller, locked).await;
    }
    if path == TakeBackPath::Removed {
        return Ok(());
    }
    let role = crate::read_role(
        write.transaction(),
        caller.person_id(),
        &locked.entry.space_id.to_string(),
    )
    .await?;
    if matches!(role, Some(SpaceRole::Owner | SpaceRole::Admin))
        || (role == Some(SpaceRole::Contributor) && !locked.entry.rule)
    {
        return Ok(());
    }
    Err(SpaceAccessError::PermissionRequired.into())
}

async fn restore_path_available(
    write: &Write<'_>,
    locked: &LockedProposalChild,
    path: TakeBackPath,
) -> Result<bool, PersonRequestError> {
    if path != TakeBackPath::InForce || locked.proposal.action == "create" {
        return Ok(true);
    }
    let Some(path) = locked.proposal.base_path.as_ref() else {
        return Ok(true);
    };
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&locked.entry.space_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .path_conflicts(&locked.entry.space_id.to_string(), &path.to_lowercase())
        .await?
        .iter()
        .all(|other| other.id == locked.entry.id))
}

async fn preview_asker(
    write: &Write<'_>,
    caller: &Caller,
    locked: &LockedProposalChild,
) -> Result<String, PersonRequestError> {
    if locked.parent.reverses_decision.is_some() {
        return Ok("Lorebay".to_owned());
    }
    if let Some(id) = locked.parent.requester_agent_id {
        let agents = super::agent_names::agent_names_for_caller(
            write.transaction(),
            &[locked.entry.space_id],
            caller,
        )
        .await?;
        return Ok(super::agent_names::agent_name(&agents, id)?);
    }
    person_name(write, locked.parent.tenant_id, locked.parent.requested_by).await
}

async fn take_back_preview(
    write: &Write<'_>,
    caller: &Caller,
    context: &TakeBackContext,
) -> Result<Message, PersonRequestError> {
    let asker = preview_asker(write, caller, &context.locked).await?;
    let mut preview = take_back_line(context, asker)?;
    if context.path == TakeBackPath::Reversing && context.removes_entry() {
        preview = message!(
            messages,
            "request-take-back-and-removes",
            preview = Value::Message(preview)
        );
    }
    if !context.old_path_free {
        let path = context
            .locked
            .proposal
            .base_path
            .clone()
            .unwrap_or_default();
        preview = message!(
            messages,
            "request-take-back-keeps-path",
            preview = Value::Message(preview),
            path = Value::Text(path)
        );
    }
    Ok(preview)
}

fn take_back_line(context: &TakeBackContext, asker: String) -> Result<Message, PersonRequestError> {
    let name = super::knowledge::resolved_display_name(&context.locked.entry);
    let name = Value::Text(name);
    let asker = Value::Text(asker);
    Ok(match context.path {
        TakeBackPath::InForce if context.removes_entry() => message!(
            messages,
            "request-take-back-removes",
            name = name,
            asker = asker
        ),
        TakeBackPath::InForce => {
            let previous = context
                .previous
                .as_ref()
                .ok_or(PersonRequestError::NotFound)?;
            message!(
                messages,
                "request-take-back-restores",
                version = Value::Count(previous.version),
                name = name,
                asker = asker
            )
        }
        TakeBackPath::Removed => message!(
            messages,
            "request-take-back-removed",
            name = name,
            version = Value::Count(context.version.version)
        ),
        TakeBackPath::Reversing => reversing_line(context, name)?,
    })
}

fn reversing_line(context: &TakeBackContext, name: Value) -> Result<Message, PersonRequestError> {
    let TakeBackContext {
        locked, version, ..
    } = context;
    let latest = locked
        .entry
        .latest_version
        .ok_or(PersonRequestError::NotFound)?;
    let latest = Value::Count(latest);
    if locked.parent.status != "withdrawn" {
        return Ok(message!(
            messages,
            "request-take-back-reverses",
            latest = latest,
            name = name,
            version = Value::Count(version.version)
        ));
    }
    let number = locked.parent.number.ok_or(PersonRequestError::NotFound)?;
    Ok(message!(
        messages,
        "request-take-back-reverses-withdrawn",
        latest = latest,
        name = name,
        request = Value::Text(format_key(KeyKind::Request, number))
    ))
}

async fn apply_take_back(
    write: &mut Write<'_>,
    caller: &Caller,
    context: TakeBackContext,
    removed: Vec<String>,
) -> Result<KnowledgeTakenBack, PersonRequestError> {
    let original = context.locked.parent.clone();
    let relay = context.relay.clone();
    let (entry, request) = match context.path {
        TakeBackPath::InForce => restore_in_force(write, caller, &context).await?,
        TakeBackPath::Reversing => (
            context.locked.entry.clone(),
            open_reversal(write, caller, &context).await?,
        ),
        TakeBackPath::Removed => (context.locked.entry.clone(), original.clone()),
    };
    let actor = require_stored_id(caller.person_id())?;
    let now = write.now_millis()?;
    RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .void(relay.clone(), actor, now)
        .await?;
    record_take_back(write, caller, &context, &entry, &request);
    queue_taken_back(
        write,
        &original,
        (relay.id, relay.agent_id),
        actor,
        stored_time(now)?,
    );
    let version = super::knowledge::latest(write.transaction(), &entry).await?;
    let mut entry = named_entry((write.state(), caller), write.handle(), entry, version).await?;
    redact_removed_for_agent(caller, &mut entry);
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        Some(&entry.space.as_ref().ok_or(PersonRequestError::NotFound)?.id),
        ItemRef::Id(&request.id.to_string()),
    )
    .await?;
    Ok(KnowledgeTakenBack {
        entry,
        request: Some(request.into()),
        removed,
    })
}

async fn restore_in_force(
    write: &mut Write<'_>,
    caller: &Caller,
    context: &TakeBackContext,
) -> Result<(entry::Model, request::Model), PersonRequestError> {
    let locked = &context.locked;
    let before = EntrySnapshot::read(write.transaction(), &locked.entry).await?;
    super::knowledge_files::unpublish_proposal_files(write.transaction(), &locked.proposal).await?;
    let changes = if context.removes_entry() {
        None
    } else {
        Some(restore_changes(context)?)
    };
    let entry = restore_version(
        write,
        caller,
        locked.entry.clone(),
        changes,
        (
            context.version.version,
            context.previous.as_ref().map(|version| version.version),
            before.content.as_deref(),
        ),
    )
    .await?;
    if context.removes_entry() {
        super::pins::remove_entry_pins(write.transaction(), &entry).await?;
        stale_open_proposals(
            write,
            caller,
            WriteOperation::NotMeKnowledge,
            (&entry, super::knowledge_rebase::ProposalEnd::Stale),
            Some((locked.proposal.id, locked.parent.id)),
        )
        .await?;
    } else {
        rebase_open_proposals(
            write,
            caller,
            WriteOperation::NotMeKnowledge,
            (&entry, &before),
            Some(locked.proposal.id),
        )
        .await?;
    }
    let mut proposal = reopened_proposal(locked.proposal.clone());
    if locked.proposal.action != "create" {
        proposal.base_version = Set(entry.latest_version);
        proposal.base_path = Set(Some(entry.path.clone()));
        proposal.base_display_name = Set(entry.display_name.clone());
    }
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(proposal)
        .await?;
    let parent = reopen_parent(write, locked.parent.clone(), context.relay.person_id).await?;
    Ok((entry, parent))
}

fn restore_changes(context: &TakeBackContext) -> Result<KnowledgeChanges, PersonRequestError> {
    let previous = context
        .previous
        .as_ref()
        .ok_or(PersonRequestError::NotFound)?;
    let proposal = &context.locked.proposal;
    let path = context
        .old_path_free
        .then(|| proposal.base_path.clone())
        .flatten();
    let name = if context.old_path_free {
        proposal
            .base_display_name
            .clone()
            .map_or(DisplayNameChange::Clear, DisplayNameChange::Set)
    } else {
        DisplayNameChange::Keep
    };
    let mut changes = KnowledgeChanges::new(
        None,
        name,
        previous.summary.clone(),
        previous.content.clone(),
        None,
    )?;
    // The server's own stored path, which may predate a rule that a new path meets.
    changes.path = path;
    Ok(changes)
}

async fn open_reversal(
    write: &mut Write<'_>,
    caller: &Caller,
    context: &TakeBackContext,
) -> Result<request::Model, PersonRequestError> {
    let relay = &context.relay;
    let tries = write.state().settings().core.short_link_tries;
    let link_token = reserve_link_token(write.transaction(), LinkKind::Request, tries).await?;
    let mut parent = new_parent(
        (&caller.tenant_id, &relay.person_id.to_string(), None),
        (&relay.space_id.to_string(), link_token),
        None,
        Some(relay.person_id),
        write.now_millis()?,
    )?;
    parent.number = Some(
        SpaceRepository::builder()
            .connection(write.transaction())
            .build()
            .take_number(
                &relay.space_id.to_string(),
                space::Column::NextPersonRequestNumber,
            )
            .await?,
    );
    parent.reverses_decision = Some(relay.id);
    parent.prompt = Some(format!(
        "v{}'s change was taken back by {} (Not me); review it.",
        context.version.version,
        person_name(write, relay.tenant_id, relay.person_id).await?
    ));
    let (proposal, before) = reversal_proposal(context, parent.id)?;
    let after = EntrySnapshot::read(write.transaction(), &context.locked.entry).await?;
    let merge_words = write.state().settings().core.spaces.merge_words;
    // Merging long texts takes CPU for longer than an async worker may be held.
    let proposal = spawn_blocking(move || {
        rebased(proposal.clone(), (&before, &after), merge_words).unwrap_or(proposal)
    })
    .await
    .map_err(anyhow::Error::from)?;
    persist_batches(
        write,
        &[PreparedBatch {
            parent: parent.clone(),
            proposals: vec![proposal],
            replaced: Vec::new(),
            revisions: Vec::new(),
            removed: Vec::new(),
            opened: true,
            rule_change: false,
        }],
    )
    .await?;
    let metadata = request_event_metadata(&parent, REQUEST_CREATED, false);
    write.record_kind_metadata(
        WriteOperation::NotMeKnowledge,
        REQUEST_CREATED,
        &caller.tenant_id,
        (
            vec![object_refs("request", parent.id, parent.space_id)],
            metadata,
        ),
    );
    Ok(parent)
}

fn reversal_proposal(
    context: &TakeBackContext,
    parent: Uuid,
) -> Result<(proposal::Model, EntrySnapshot), PersonRequestError> {
    let original = &context.locked.proposal;
    let before = reversal_snapshot(context);
    let mut proposal = original.clone();
    proposal.id = Uuid::now_v7();
    proposal.request_id = parent;
    proposal.requested_by = context.relay.person_id;
    proposal.requester_agent_id = None;
    proposal.action = if context.removes_entry() {
        "delete"
    } else {
        "change"
    }
    .into();
    proposal.base_version = before.version;
    proposal.base_path = Some(before.path.clone());
    proposal.base_display_name = before.display_name.clone();
    proposal.new_path = None;
    proposal.new_display_name = None;
    proposal.clear_display_name = false;
    proposal.new_rule = None;
    proposal.new_summary = None;
    proposal.new_content = None;
    proposal.attached_file_ids = None;
    proposal.removed_file_ids = None;
    proposal.rationale = None;
    proposal.revision = 1;
    proposal.revised_at = None;
    proposal.revised_by = None;
    proposal.reviser_agent_id = None;
    proposal.created_at = stored_time(now_millis()?)?;
    if !context.removes_entry() {
        fill_reversal_content(&mut proposal, context)?;
    }
    let proposal = reopened_proposal(proposal)
        .try_into_model()
        .map_err(anyhow::Error::from)?;
    Ok((proposal, before))
}

fn fill_reversal_content(
    proposal: &mut proposal::Model,
    context: &TakeBackContext,
) -> Result<(), PersonRequestError> {
    let original = &context.locked.proposal;
    proposal.removed_file_ids = original.attached_file_ids.clone();
    let previous = context
        .previous
        .as_ref()
        .ok_or(PersonRequestError::NotFound)?;
    proposal.new_summary = (original.action == "delete"
        || previous.summary != context.version.summary)
        .then(|| previous.summary.clone())
        .flatten();
    proposal.new_content = (original.action == "delete"
        || previous.content != context.version.content)
        .then(|| previous.content.clone())
        .flatten();
    if original.new_path.is_some() {
        proposal.new_path = original.base_path.clone();
    }
    if original.new_display_name.is_some() || original.clear_display_name {
        proposal.new_display_name = original.base_display_name.clone();
        proposal.clear_display_name = original.base_display_name.is_none();
    }
    if proposal.new_summary.is_none()
        && proposal.new_content.is_none()
        && proposal.new_path.is_none()
        && proposal.new_display_name.is_none()
        && !proposal.clear_display_name
        && proposal.removed_file_ids.is_none()
    {
        proposal.new_summary = previous.summary.clone();
    }
    Ok(())
}

async fn person_name(
    write: &Write<'_>,
    tenant: Uuid,
    person: Uuid,
) -> Result<String, PersonRequestError> {
    PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&tenant.to_string(), &[person.to_string()])
        .await?
        .into_iter()
        .next()
        .map(|person| person.name)
        .ok_or_else(|| anyhow::anyhow!("Missing Not me person").into())
}

async fn observed_approval(
    write: &Write<'_>,
    caller: &Caller,
    entry: &entry::Model,
    number: i64,
) -> Result<(version::Model, relay::Model), PersonRequestError> {
    let versions = KnowledgeVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let version = versions
        .find_by_number(&entry.id.to_string(), number)
        .await?
        .filter(|version| version.erased_at.is_none())
        .ok_or(PersonRequestError::NotFound)?;
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .by_knowledge_pairs(&[(entry.id, number)])
        .await?
        .into_iter()
        .next();
    let relay = match relay {
        Some(relay) if Some(relay.person_id) == super::stored::stored_id(caller.person_id()) => {
            if relay.voided_at.is_some() {
                return Err(PersonRequestError::AlreadyVoided);
            }
            relay
        }
        None if Some(version.applied_by) == super::stored::stored_id(caller.person_id()) => {
            let noun = Value::Message(decision_noun(("knowledge", None), Some("approve_request")));
            return Err(invalid(
                "version",
                message!(messages, "core-validation-failed-own-decision", noun = noun),
            ));
        }
        _ => return Err(PersonRequestError::NotFound),
    };
    Ok((version, relay))
}

async fn lock_approval_target(
    write: &mut Write<'_>,
    caller: &Caller,
    relay: relay::Model,
) -> Result<(LockedProposalChild, relay::Model), PersonRequestError> {
    let request_id = relay.request_id.ok_or(PersonRequestError::NotFound)?;
    let (locked, _) = lock_proposal_rows(
        write,
        caller,
        &relay.space_id.to_string(),
        ItemRef::Id(&request_id.to_string()),
        (
            &relay
                .proposal_id
                .ok_or(PersonRequestError::NotFound)?
                .to_string(),
            WriteOperation::NotMeKnowledge,
            None,
            false,
        ),
    )
    .await?;
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(request_id, relay.id)
        .await?
        .filter(|row| row.person_id == relay.person_id)
        .ok_or(PersonRequestError::NotFound)?;
    if relay.voided_at.is_some() {
        return Err(PersonRequestError::AlreadyVoided);
    }
    if locked.proposal.erased_at.is_some()
        || locked.proposal.status != "approved"
        || locked.proposal.decision_id != Some(relay.id)
    {
        return Err(PersonRequestError::NotFound);
    }
    Ok((locked, relay))
}

fn record_take_back(
    write: &mut Write<'_>,
    caller: &Caller,
    context: &TakeBackContext,
    entry: &entry::Model,
    request: &request::Model,
) {
    let mut knowledge_ref = object_refs("knowledge", entry.id, Some(entry.space_id));
    knowledge_ref.version = entry.latest_version;
    let mut metadata = BTreeMap::from([
        ("decision".into(), json!(context.relay.id)),
        ("request".into(), json!(context.locked.parent.id)),
        ("version".into(), json!(context.relay.version)),
    ]);
    match context.path {
        TakeBackPath::InForce => {
            metadata.insert("restored_version".into(), json!(entry.latest_version));
            metadata.insert("waits_on_after".into(), json!(request.waits_on));
        }
        TakeBackPath::Reversing => {
            metadata.insert("reversing_request".into(), json!(request.id));
            metadata.insert("waits_on_after".into(), json!(request.waits_on));
        }
        TakeBackPath::Removed => {}
    }
    write.record_kind_metadata(
        WriteOperation::NotMeKnowledge,
        KNOWLEDGE_TAKEN_BACK,
        &caller.tenant_id,
        (
            vec![
                knowledge_ref,
                object_refs(
                    "request",
                    context.locked.parent.id,
                    context.locked.parent.space_id,
                ),
            ],
            metadata,
        ),
    );
}

fn reversal_snapshot(context: &TakeBackContext) -> EntrySnapshot {
    let original = &context.locked.proposal;
    EntrySnapshot {
        version: Some(context.version.version),
        path: original
            .new_path
            .clone()
            .or_else(|| original.base_path.clone())
            .unwrap_or_else(|| context.locked.entry.path.clone()),
        display_name: if original.clear_display_name {
            None
        } else {
            original
                .new_display_name
                .clone()
                .or_else(|| original.base_display_name.clone())
        },
        summary: context.version.summary.clone().or_else(|| {
            context
                .previous
                .as_ref()
                .and_then(|row| row.summary.clone())
        }),
        content: context.version.content.clone().or_else(|| {
            context
                .previous
                .as_ref()
                .and_then(|row| row.content.clone())
        }),
        file_ids: context.version.file_ids.clone(),
        rule: context.version.rule,
    }
}
