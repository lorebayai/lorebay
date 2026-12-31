use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_types::TEXT_CEILING;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::knowledge::{check_version, readable_entries};
use super::knowledge_files::removes_only_published_files;
use super::person_request_apply::{keep_channel, told};
use super::person_request_events::request_event_metadata;
use super::request_decide::{HoldAction, settle_held_voids};
use super::stored::{stored_id, stored_time};
use super::stored_reason::StoredReason;
use super::time::now_millis;
use super::{DisplayNameChange, KnowledgeChanges, KnowledgeError, PersonRequestError};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal, space_person_request as request,
};
use crate::events::{
    EventKind, KNOWLEDGE_OUT_OF_DATE, KNOWLEDGE_PROPOSAL_ENDED, REQUEST_RESOLVED, REQUEST_STALE,
};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeVersionRepository, PersonRequestRepository,
    RequestHoldRepository,
};
use crate::{Caller, RecordRef, Refs, TextSanitizer, Write, WriteOperation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct EntrySnapshot {
    pub version: Option<i64>,
    pub path: String,
    pub display_name: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub file_ids: Option<Value>,
    pub rule: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Hunk<'a> {
    start: usize,
    end: usize,
    lines: Vec<&'a str>,
}

impl EntrySnapshot {
    pub async fn read(
        tx: &DatabaseTransaction,
        entry: &entry::Model,
    ) -> Result<Self, KnowledgeError> {
        let content = if entry.latest_version.is_some() {
            Some(
                KnowledgeVersionRepository::builder()
                    .connection(tx)
                    .build()
                    .last_content(&entry.id.to_string())
                    .await?,
            )
        } else {
            None
        };
        Ok(Self {
            version: entry.latest_version,
            path: entry.path.clone(),
            display_name: entry.display_name.clone(),
            summary: content.as_ref().and_then(|v| v.summary.clone()),
            file_ids: content.as_ref().and_then(|v| v.file_ids.clone()),
            content: content.and_then(|v| v.content),
            rule: entry.rule,
        })
    }
}

pub(super) async fn rebase_open_proposals(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (entry, before): (&entry::Model, &EntrySnapshot),
    exclude: Option<Uuid>,
) -> Result<(), KnowledgeError> {
    let after = EntrySnapshot::read(write.transaction(), entry).await?;
    let merge_words = write.state().settings().core.spaces.merge_words;
    let repository = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    let mut pending = repository.pending_for_entry_locked(entry.id).await?;
    pending.retain(|proposal| Some(proposal.id) != exclude);
    if pending.is_empty() {
        return Ok(());
    }
    let before = before.clone();
    // Merging long texts takes CPU for longer than an async worker may be held.
    let (fitting, stale_holds, lost) =
        spawn_blocking(move || rebase_all(pending, (&before, &after), merge_words))
            .await
            .map_err(anyhow::Error::from)?;
    for proposal in fitting {
        // Each proposal has its own merged body and base.
        repository
            .update(proposal.into_active_model().reset_all())
            .await?;
    }
    repository.clear_held_edits_for_ids(&stale_holds).await?;
    record_out_of_date(write, caller, operation, entry, &lost).await
}

/// The proposals the change still lets fit, merged onto it, those needing held-edit clearing,
/// and those it newly stops fitting.
fn rebase_all(
    pending: Vec<proposal::Model>,
    (before, after): (&EntrySnapshot, &EntrySnapshot),
    merge_words: usize,
) -> (Vec<proposal::Model>, Vec<Uuid>, Vec<LostProposal>) {
    let mut fitting = Vec::new();
    let mut stale_holds = Vec::new();
    let mut lost = Vec::new();
    for proposal in pending {
        // Only the write that stops a proposal fitting tells its writer.
        let stops_fitting =
            written_against(&proposal, before) && !written_against(&proposal, after);
        let id = proposal.id;
        let newly_lost = stops_fitting.then(|| LostProposal::from(&proposal));
        match rebased(proposal, (before, after), merge_words) {
            Some(proposal) => fitting.push(proposal),
            None => {
                stale_holds.push(id);
                lost.extend(newly_lost);
            }
        }
    }
    (fitting, stale_holds, lost)
}

struct LostProposal {
    id: Uuid,
    request_id: Uuid,
    writer_id: Uuid,
    agent_id: Option<Uuid>,
}

impl From<&proposal::Model> for LostProposal {
    fn from(proposal: &proposal::Model) -> Self {
        Self {
            id: proposal.id,
            request_id: proposal.request_id,
            writer_id: proposal.requested_by,
            agent_id: proposal.requester_agent_id,
        }
    }
}

async fn record_out_of_date(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    entry: &entry::Model,
    lost: &[LostProposal],
) -> Result<(), KnowledgeError> {
    if lost.is_empty() {
        return Ok(());
    }
    let ids = lost.iter().map(|item| item.request_id).collect::<Vec<_>>();
    // A reversal nobody proposed tells nobody.
    let numbers = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|parent| parent.reverses_decision.is_none())
        .filter_map(|parent| Some((parent.id, parent.number?)))
        .collect::<BTreeMap<_, _>>();
    for item in lost {
        let Some(&number) = numbers.get(&item.request_id) else {
            continue;
        };
        record_proposal_notice(
            write,
            caller,
            (operation, KNOWLEDGE_OUT_OF_DATE),
            entry,
            (item, number),
        );
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ProposalEnd<'a> {
    Stale,
    Withdrawn {
        cause: &'static str,
        version: Option<i64>,
        matched: &'a [Uuid],
    },
}

impl ProposalEnd<'_> {
    fn version(self) -> Option<i64> {
        match self {
            Self::Stale => None,
            Self::Withdrawn { version, .. } => version,
        }
    }

    fn includes_proposal(self, id: Uuid) -> bool {
        match self {
            Self::Stale => false,
            Self::Withdrawn { matched, .. } => matched.contains(&id),
        }
    }

    fn status(self) -> &'static str {
        match self {
            Self::Stale => "stale",
            Self::Withdrawn { .. } => "withdrawn",
        }
    }
}

fn record_proposal_notice(
    write: &mut Write<'_>,
    caller: &Caller,
    (operation, kind): (WriteOperation, EventKind),
    entry: &entry::Model,
    (item, number): (&LostProposal, i64),
) {
    let record = RecordRef::builder()
        .kind("knowledge")
        .id(entry.id)
        .key(format_key(KeyKind::Knowledge, entry.number))
        .build();
    let refs = Refs::builder()
        .space_id(Some(entry.space_id))
        .record(Some(record))
        .build();
    // `request` would file the event under the request's own history.
    let mut metadata = BTreeMap::from([
        (
            "proposal_key".into(),
            json!(format_key(KeyKind::Request, number)),
        ),
        ("proposal_request".into(), json!(item.request_id)),
        ("proposal".into(), json!(item.id)),
        ("recipients".into(), told(caller, item.writer_id)),
    ]);
    metadata.extend(item.agent_id.map(|agent| ("agent".into(), json!(agent))));
    write.record_kind_metadata(operation, kind, &caller.tenant_id, (vec![refs], metadata));
}

pub(super) async fn stale_open_proposals(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (entry, end): (&entry::Model, ProposalEnd<'_>),
    exclude: Option<(Uuid, Uuid)>,
) -> Result<(), KnowledgeError> {
    let parents = lock_entry_parents(write, entry.id, end.version()).await?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    let children = proposals
        .pending_for_entry_locked(entry.id)
        .await?
        .into_iter()
        .filter(|child| {
            end.version().is_none_or(|number| {
                child.base_version == Some(number) || end.includes_proposal(child.id)
            })
        })
        .filter(|child| !exclude.is_some_and(|(id, _)| child.id == id))
        .collect::<Vec<_>>();
    if children.is_empty() {
        return Ok(());
    }
    let actor = super::stored::require_stored_id(caller.person_id())?;
    super::knowledge_files::end_proposal_files(write, &children, Some(actor)).await?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    let affected = children
        .iter()
        .map(|child| child.request_id)
        .collect::<BTreeSet<_>>();
    let now_ms = now_millis()?;
    let now_at = stored_time(now_ms)?;
    proposals
        .stale_ids(
            &children.iter().map(|child| child.id).collect::<Vec<_>>(),
            now_ms,
            end.status(),
        )
        .await?;
    let history = proposals
        .children(&affected.iter().copied().collect::<Vec<_>>())
        .await?;
    if matches!(end, ProposalEnd::Stale) {
        record_removal_notices(write, caller, operation, entry, (&parents, &children));
        queue_stale_agent_arrivals(write, caller, entry, (&parents, &children), now_at);
    }
    // Parents keep distinct states, deciders and decision times after their children settle.
    for parent in parents {
        if !affected.contains(&parent.id) || exclude.is_some_and(|(_, id)| parent.id == id) {
            continue;
        }
        settle_stale_parent(write, caller, (operation, entry), (parent, end), &history).await?;
    }
    Ok(())
}

async fn lock_entry_parents(
    write: &mut Write<'_>,
    entry_id: Uuid,
    version: Option<i64>,
) -> Result<Vec<request::Model>, KnowledgeError> {
    let voided = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .held_void_parent_ids_for_entry(entry_id, version)
        .await?;
    let mut ids = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_parent_ids_for_entry(entry_id)
        .await?;
    ids.extend(&voided);
    let mut parents = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&ids)
        .await?;
    // A counting Not me cannot reopen a proposal on a new or deleted version.
    settle_held_voids(write, &mut parents, |row, _| {
        if voided.contains(&row.id) {
            HoldAction::TakeBack
        } else {
            HoldAction::Keep
        }
    })
    .await
    .map_err(settle_error)?;
    Ok(parents)
}

fn record_removal_notices(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    entry: &entry::Model,
    (parents, children): (&[request::Model], &[proposal::Model]),
) {
    let mut numbers = parents
        .iter()
        .filter(|parent| parent.reverses_decision.is_none())
        .filter_map(|parent| Some((parent.id, parent.number?)))
        .collect::<BTreeMap<_, _>>();
    for child in children {
        if child.requested_by.to_string() != caller.person_id()
            && let Some(number) = numbers.remove(&child.request_id)
        {
            record_proposal_notice(
                write,
                caller,
                (operation, KNOWLEDGE_PROPOSAL_ENDED),
                entry,
                (&LostProposal::from(child), number),
            );
        }
    }
}

fn queue_stale_agent_arrivals(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: &entry::Model,
    (parents, children): (&[request::Model], &[proposal::Model]),
    at: DateTimeWithTimeZone,
) {
    let tasks: HashMap<Uuid, Option<Uuid>> = parents
        .iter()
        .map(|parent| (parent.id, parent.from_task_id))
        .collect();
    let actor = stored_id(caller.person_id());
    let arrivals: Vec<_> = children
        .iter()
        .filter_map(|child| {
            let agent_id = child.requester_agent_id?;
            let task_id = tasks.get(&child.request_id).copied().flatten();
            Some(super::request_arrivals::NewArrival::answer(
                (Some(entry.space_id), agent_id),
                (child.request_id, task_id),
                Some(child.id),
                actor,
                (at, None),
            ))
        })
        .collect();
    if !arrivals.is_empty() {
        write.queue_arrivals(entry.tenant_id, arrivals);
    }
}

/// A failed settle keeps its access, database and Knowledge errors in a Knowledge write.
pub(super) fn settle_error(error: PersonRequestError) -> KnowledgeError {
    match error {
        PersonRequestError::Access(error) => error.into(),
        PersonRequestError::Database(error) => error.into(),
        PersonRequestError::Internal(error) => error.into(),
        PersonRequestError::Knowledge(error) => error,
        error => KnowledgeError::Internal(error.into()),
    }
}

fn entry_removed_reason(entry: &entry::Model) -> StoredReason {
    let entry_key = format_key(KeyKind::Knowledge, entry.number);
    StoredReason::coded(
        "request_stale.entry_removed",
        message!(
            messages,
            "request-stale-entry-removed",
            entry = MessageValue::Text(entry_key)
        ),
    )
}

fn settle_stale_parent<'a>(
    write: &'a mut Write<'_>,
    caller: &'a Caller,
    (operation, entry): (WriteOperation, &'a entry::Model),
    (parent, end): (request::Model, ProposalEnd<'a>),
    history: &'a [(proposal::Model, Option<entry::Model>)],
) -> BoxFuture<'a, Result<(), KnowledgeError>> {
    async move {
        let children = history
            .iter()
            .map(|(child, _)| child)
            .filter(|child| child.request_id == parent.id)
            .collect::<Vec<_>>();
        if children.iter().any(|child| child.status == "pending") {
            return Ok(());
        }
        let last = children
            .iter()
            .copied()
            .filter(|child| matches!(child.status.as_str(), "approved" | "rejected"))
            .max_by_key(|child| (child.decided_at, child.id));
        if last.is_none()
            && let ProposalEnd::Withdrawn { cause, .. } = end
        {
            return withdraw_erased_parent(write, caller, parent, cause).await;
        }
        let kind = if last.is_some() {
            REQUEST_RESOLVED
        } else {
            REQUEST_STALE
        };
        let mut metadata = request_event_metadata(&parent, kind, false);
        if let Some(decision) = last.and_then(|child| child.decision_id) {
            metadata.insert("decision".into(), json!(decision));
        }
        let refs = vec![object_refs("request", parent.id, parent.space_id)];
        let mut model = parent.into_active_model();
        model.decision_id = Set(last.and_then(|child| child.decision_id));
        keep_channel(&mut model, last);
        model.status = Set(if last.is_some() { "resolved" } else { "stale" }.into());
        if last.is_none() {
            let (words, code, values) = entry_removed_reason(entry).columns();
            model.reason = Set(words);
            model.reason_code = Set(code);
            model.reason_values = Set(values);
        }
        model.open_task_id = Set(None);
        model.waits_on = Set(None);
        model.decided_by = Set(last.and_then(|child| child.decided_by));
        model.decided_at = Set(Some(
            last.and_then(|child| child.decided_at)
                .unwrap_or(stored_time(now_millis()?)?),
        ));
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(model)
            .await?;
        write.record_kind_metadata(operation, kind, &caller.tenant_id, (refs, metadata));
        Ok(())
    }
    .boxed()
}

async fn withdraw_erased_parent(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: request::Model,
    cause: &str,
) -> Result<(), KnowledgeError> {
    super::person_request_withdraw::apply_withdrawal(
        write,
        &caller.tenant_id,
        parent,
        (
            cause,
            &super::knowledge_erase::erased_reason(),
            Some(super::stored::require_stored_id(caller.person_id())?),
        ),
        chrono::Utc::now(),
    )
    .await
    .map_err(settle_error)?;
    Ok(())
}

pub(super) async fn check_edit_version(
    write: &Write<'_>,
    entry: &entry::Model,
    version: i64,
    changes: &KnowledgeChanges,
) -> Result<(), KnowledgeError> {
    let (error, current_version) = match check_version(entry, version) {
        Err(error @ KnowledgeError::VersionChanged { current_version }) => (error, current_version),
        result => return result,
    };
    let Some(caller) = write.caller() else {
        return Err(error);
    };
    let tx = write.transaction();
    if entry.deleted_at.is_some()
        || readable_entries(write.state(), tx, Some(caller), vec![entry.clone()])
            .await?
            .is_empty()
    {
        return Err(error);
    }
    let repo = KnowledgeVersionRepository::builder().connection(tx).build();
    let id = entry.id.to_string();
    let Some(base) = repo.find_by_number(&id, version).await? else {
        return Err(error);
    };
    let current = repo.by_number(&id, current_version).await?;
    if (changes.path.is_some() && base.path != current.path)
        || (changes.display_name != DisplayNameChange::Keep
            && base.display_name != current.display_name)
        || (changes.summary.is_some() && base.summary != current.summary)
        || (changes.rule.is_some() && base.rule != current.rule)
    {
        return Err(error);
    }
    let (Some(base), Some(current)) = (base.content, current.content) else {
        return Err(error);
    };
    let merge_words = write.state().settings().core.spaces.merge_words;
    let merged = match changes.content {
        Some(ref draft) if base != current => {
            merge_body_passages(&base, &current, draft, merge_words)
        }
        Some(ref draft) => Some(draft.clone()),
        None => Some(current.clone()),
    };
    let Some(merged) = merged.filter(|text| {
        text == &current
            || text.chars().count() <= write.state().settings().core.texts.knowledge_entry
    }) else {
        return Err(error);
    };
    let mut cleaned = merged.clone();
    TextSanitizer::new().clean(&mut cleaned, &entry.path);
    if cleaned != merged {
        return Err(error);
    }
    Err(KnowledgeError::MergeAvailable(current_version, merged))
}

fn merge_body_passages(
    base: &str,
    current: &str,
    proposed: &str,
    most_edits: usize,
) -> Option<String> {
    let base: Vec<_> = base.split_inclusive('\n').collect();
    let current: Vec<_> = current.split_inclusive('\n').collect();
    let proposed: Vec<_> = proposed.split_inclusive('\n').collect();
    let left = line_hunks(&base, &current, most_edits)?;
    let right = line_hunks(&base, &proposed, most_edits)?;
    if left
        .iter()
        .any(|a| right.iter().any(|b| a.start <= b.end && b.start <= a.end))
    {
        return None;
    }
    let mut hunks = left;
    hunks.extend(right);
    hunks.sort_by_key(|h| h.start);
    let mut result = String::new();
    let mut position = 0;
    for hunk in hunks {
        result.extend(base[position..hunk.start].iter().copied());
        result.extend(hunk.lines);
        position = hunk.end;
    }
    result.extend(base[position..].iter().copied());
    Some(result)
}

fn line_hunks<'a>(base: &[&str], changed: &[&'a str], most_edits: usize) -> Option<Vec<Hunk<'a>>> {
    let prefix = base.iter().zip(changed).take_while(|(a, b)| a == b).count();
    let suffix = base[prefix..]
        .iter()
        .rev()
        .zip(changed[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = &base[prefix..base.len() - suffix];
    let new = &changed[prefix..changed.len() - suffix];
    let trace = myers_trace(old, new, most_edits)?;
    let matches = matching_lines(old.len(), new.len(), &trace);
    let mut hunks = Vec::new();
    let (mut x, mut y) = (0, 0);
    for (a, b) in matches.into_iter().chain([(old.len(), new.len())]) {
        if a != x || b != y {
            hunks.push(Hunk {
                start: prefix + x,
                end: prefix + a,
                lines: new[y..b].to_vec(),
            });
        }
        x = a + 1;
        y = b + 1;
    }
    Some(hunks)
}

/// `None` when the two differ by more than `most_edits`.
pub(super) fn myers_trace(
    old: &[&str],
    new: &[&str],
    most_edits: usize,
) -> Option<Vec<Vec<isize>>> {
    let limit = most_edits.min(old.len() + new.len());
    let offset = limit + 1;
    let mut frontier = vec![0_isize; 2 * limit + 3];
    let mut trace = Vec::new();
    for distance in 0..=limit {
        for diagonal in (0..=2 * distance).step_by(2) {
            let slot = offset + diagonal - distance;
            let mut x = if diagonal == 0
                || (diagonal != 2 * distance && frontier[slot - 1] < frontier[slot + 1])
            {
                frontier[slot + 1]
            } else {
                frontier[slot - 1] + 1
            };
            let mut y = x - diagonal as isize + distance as isize;
            while (x as usize) < old.len()
                && (y as usize) < new.len()
                && old[x as usize] == new[y as usize]
            {
                x += 1;
                y += 1;
            }
            frontier[slot] = x;
            if x as usize >= old.len() && y as usize >= new.len() {
                trace.push(frontier[offset - distance..=offset + distance].to_vec());
                return Some(trace);
            }
        }
        trace.push(frontier[offset - distance..=offset + distance].to_vec());
    }
    None
}

pub(super) fn matching_lines(
    mut x: usize,
    mut y: usize,
    trace: &[Vec<isize>],
) -> Vec<(usize, usize)> {
    let mut matches = Vec::new();
    for distance in (1..trace.len()).rev() {
        let diagonal = x as isize - y as isize;
        let previous = &trace[distance - 1];
        let slot = (diagonal + distance as isize) as usize;
        let insertion = slot == 0 || (slot != 2 * distance && previous[slot - 2] < previous[slot]);
        let prior_diagonal = if insertion {
            diagonal + 1
        } else {
            diagonal - 1
        };
        let prior_x = previous[(prior_diagonal + distance as isize - 1) as usize] as usize;
        let prior_y = (prior_x as isize - prior_diagonal) as usize;
        while x > prior_x && y > prior_y {
            x -= 1;
            y -= 1;
            matches.push((x, y));
        }
        x = prior_x;
        y = prior_y;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        matches.push((x, y));
    }
    matches.reverse();
    matches
}

pub(super) fn rebased(
    mut proposal: proposal::Model,
    (before, after): (&EntrySnapshot, &EntrySnapshot),
    merge_words: usize,
) -> Option<proposal::Model> {
    if proposal.action != "change" || !written_against(&proposal, before) {
        return None;
    }
    if (after.path != before.path && proposal.new_path.is_some())
        || (after.display_name != before.display_name
            && (proposal.clear_display_name || proposal.new_display_name.is_some()))
        || (after.summary != before.summary && proposal.new_summary.is_some())
        || (after.rule != before.rule && proposal.new_rule.is_some())
        || !removes_only_published_files(&proposal, after.file_ids.as_ref()).ok()?
    {
        return None;
    }
    if after.content != before.content
        && let Some(body) = &proposal.new_content
    {
        let ceiling = usize::try_from(TEXT_CEILING).unwrap_or(usize::MAX);
        let merged = merge_body_passages(
            before.content.as_deref().unwrap_or_default(),
            after.content.as_deref().unwrap_or_default(),
            body,
            merge_words,
        )
        .filter(|merged| merged.chars().count() <= ceiling)?;
        proposal.new_content = Some(merged);
    }
    proposal.base_version = after.version;
    proposal.base_path = Some(after.path.clone());
    proposal.base_display_name = after.display_name.clone();
    proposal.held_edit = None;
    proposal.held_edit_by = None;
    Some(proposal)
}

fn written_against(proposal: &proposal::Model, entry: &EntrySnapshot) -> bool {
    proposal.base_version == entry.version
        && proposal.base_path.as_ref() == Some(&entry.path)
        && proposal.base_display_name == entry.display_name
}
