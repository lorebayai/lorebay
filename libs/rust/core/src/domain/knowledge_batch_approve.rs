use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use lorebay_messages::message;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, IntoActiveModel, TransactionTrait};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::primary_key;
use super::key::ItemRef;
use super::knowledge::SpaceWriteLock;
use super::knowledge_diff::find_content_version;
use super::knowledge_hash::proposal_hash;
use super::knowledge_held_edit as held_edit;
use super::knowledge_proposals::{proposal_allowed, proposal_viewable};
use super::knowledge_rebase::EntrySnapshot;
use super::knowledge_rules::is_rule_change;
use super::person_request_apply::{
    AppliedEntry, EntryFileEffects, apply_entry_files_in, apply_person_request, close_if_decided,
    entries_batches, finish_applied_side_effects, lock_delete_proposal_pins, persist_approval,
    prepare_bound_target, record_resolved_decision, reload_entry, reload_proposal,
};
use super::person_request_list::proposal_outdated;
use super::person_request_withdraw::withdrawn_error;
use super::person_requests::person_request_result;
use super::request_arrivals::NewArrival;
use super::request_decide::{HoldAction, named_request, settle_held_voids};
use super::request_relays::taken_back_for_click;
use super::request_routing::lock_request_space_with_lock;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceRole, WRITE_ROLES, check_space_membership,
};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::{
    KnowledgeError, KnowledgeMarkOutcome, PersonRequest, PersonRequestError, SpaceAccessError,
    SpaceEntry,
};
use crate::entity::{
    space_knowledge as entry, space_knowledge_approval_outcome as outcome,
    space_knowledge_proposal as proposal, space_knowledge_version as version,
    space_person_request as person_request,
};
use crate::operation::OperationAccess;
use crate::repository::{
    KnowledgeApprovalOutcomeRepository, KnowledgeProposalRepository,
    KnowledgeProposalViewRepository, KnowledgeRepository, KnowledgeVersionRepository,
    PersonRequestRepository, RequestHoldRepository, TaskRepository,
};
use crate::{
    CallTarget, Caller, LibraryState, OperationHandle, Write, WriteOperation, messages, open_space,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeBatchLeftOut {
    pub proposal_id: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeBatchApproval {
    pub outcome: KnowledgeMarkOutcome,
    pub approved: Vec<String>,
    pub left_out: Vec<KnowledgeBatchLeftOut>,
    pub request: Box<PersonRequest>,
    pub run_id: Uuid,
}

/// Approves every proposal in `proposal_id`'s batch the calling person may approve once viewed.
pub async fn approve_knowledge_batch(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
) -> Result<KnowledgeBatchApproval, PersonRequestError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::ApprovePersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    let (authorized, pre_parent, pre_children) =
        load_observed_batch(write, caller, space, proposal_id).await?;
    let (space, parent, children) =
        lock_batch_for_approval(write, caller, &authorized, (&pre_parent, &pre_children)).await?;
    check_batch_open_state(write, caller, &space, &parent).await?;
    let candidates = collect_batch_candidates(caller, &space, &parent, &children)?;
    if let Some(refusal) =
        taken_back_for_click((write.state(), write.transaction()), caller, &parent).await?
    {
        return Err(refusal);
    }
    let viewed_hashes =
        verify_batch_viewed(write.transaction(), caller, &space, &parent, &children).await?;
    let eval =
        evaluate_batch_candidates(write, caller, (&parent, &candidates), &viewed_hashes).await?;
    finish_batch_approval(write, caller, (&space, parent), eval).await
}

/// Reads a recorded batch approval run for an idempotent replay.
pub async fn read_knowledge_batch_approval_run(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    run_id: Uuid,
) -> Result<KnowledgeBatchApproval, PersonRequestError> {
    state
        .run_read(
            caller,
            WriteOperation::ApprovePersonRequest,
            CallTarget::Space(space),
            async |handle| {
                let authorized = check_space_membership(
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    WRITE_ROLES,
                    false,
                )
                .await?;
                caller.person()?;
                assemble_batch_replay(handle, state, caller, &authorized, run_id).await
            },
        )
        .await
}

struct BatchPlan {
    planned_proposal_ids: BTreeSet<Uuid>,
    open_delete_entries: BTreeSet<Uuid>,
    all_target_entries: BTreeSet<Uuid>,
    has_open_delete: bool,
}

type RecordedOutcomeRow = (Uuid, Option<(&'static str, String)>);

struct BatchEvaluation {
    approved: Vec<String>,
    left_out: Vec<KnowledgeBatchLeftOut>,
    outcomes: Vec<RecordedOutcomeRow>,
    first_refusal: Option<PersonRequestError>,
    last_decision: Option<(Uuid, DateTimeWithTimeZone)>,
}

async fn load_observed_batch(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
) -> Result<
    (
        AuthorizedSpace,
        person_request::Model,
        Vec<(proposal::Model, Option<entry::Model>)>,
    ),
    PersonRequestError,
> {
    let authorized =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let observed = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(proposal_id)
        .await?
        .filter(|proposal| proposal.space_id == authorized.space.id)
        .ok_or(PersonRequestError::NotFound)?;
    let pre_parent = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read(
            &authorized.space.id.to_string(),
            ItemRef::Id(&observed.request_id.to_string()),
        )
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let pre_children = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[pre_parent.id])
        .await?;
    Ok((authorized, pre_parent, pre_children))
}

async fn lock_batch_for_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    authorized: &AuthorizedSpace,
    (pre_parent, pre_children): (
        &person_request::Model,
        &[(proposal::Model, Option<entry::Model>)],
    ),
) -> Result<
    (
        AuthorizedSpace,
        person_request::Model,
        Vec<(proposal::Model, Option<entry::Model>)>,
    ),
    PersonRequestError,
> {
    let held_void_decision = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active(pre_parent.id)
        .await?
        .filter(|hold| hold.kind == "not_me")
        .and_then(|hold| hold.decision_id);
    let plan = build_batch_plan(pre_children, held_void_decision);
    let space_id = authorized.space.id.to_string();
    if plan.has_open_delete {
        lock_delete_proposal_pins(write.transaction(), caller, &space_id).await?;
    }
    let space =
        lock_request_space_with_lock(write, caller, &space_id, WRITE_ROLES, SpaceWriteLock::Share)
            .await?;
    let all_batches = lock_batch_tasks_and_collect_batches(write, pre_parent, &plan).await?;
    lock_batch_entries(write, &plan, &all_batches).await?;
    recheck_swept_batches(write, &plan.open_delete_entries, &all_batches).await?;
    let batch_ids: Vec<Uuid> = all_batches.into_iter().collect();
    let (mut parents, mut children) =
        lock_parents_and_pending_proposals(write, pre_parent.id, &batch_ids, &plan).await?;
    if settle_held_voids(write, &mut parents, |_, _| HoldAction::Keep).await? {
        children = KnowledgeProposalRepository::builder()
            .connection(write.transaction())
            .build()
            .children(&[pre_parent.id])
            .await?;
        verify_batch_plan(write, &children, &plan)?;
    }
    let parent = parents
        .into_iter()
        .find(|row| row.id == pre_parent.id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok((space, parent, children))
}

fn build_batch_plan(
    children: &[(proposal::Model, Option<entry::Model>)],
    held_void_decision: Option<Uuid>,
) -> BatchPlan {
    let planned_proposal_ids: BTreeSet<Uuid> = children.iter().map(|(child, _)| child.id).collect();
    let open_delete_entries: BTreeSet<Uuid> = children
        .iter()
        .filter(|(child, _)| {
            child.action == "delete"
                && (child.status == "pending"
                    || held_void_decision
                        .is_some_and(|decision| child.decision_id == Some(decision)))
        })
        .map(|(child, _)| child.knowledge_id)
        .collect();
    let all_target_entries: BTreeSet<Uuid> = children
        .iter()
        .map(|(child, _)| child.knowledge_id)
        .collect();
    let has_open_delete = !open_delete_entries.is_empty();
    BatchPlan {
        planned_proposal_ids,
        open_delete_entries,
        all_target_entries,
        has_open_delete,
    }
}

async fn lock_batch_tasks_and_collect_batches(
    write: &Write<'_>,
    pre_parent: &person_request::Model,
    plan: &BatchPlan,
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let mut all_batches = BTreeSet::from([pre_parent.id]);
    all_batches.extend(entries_batches(write, &plan.open_delete_entries).await?);
    let batch_ids: Vec<Uuid> = all_batches.iter().copied().collect();
    let mut task_ids: BTreeSet<Uuid> = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&batch_ids)
        .await?
        .into_iter()
        .filter_map(|batch| batch.from_task_id)
        .collect();
    task_ids.extend(pre_parent.from_task_id);
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_ids(&task_ids.into_iter().collect::<Vec<_>>())
        .await?;
    Ok(all_batches)
}

async fn lock_batch_entries(
    write: &Write<'_>,
    plan: &BatchPlan,
    all_batches: &BTreeSet<Uuid>,
) -> Result<(), PersonRequestError> {
    let batch_ids: Vec<Uuid> = all_batches.iter().copied().collect();
    let held_void = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .held_void_entries(&batch_ids)
        .await?;
    let entry_ids: BTreeSet<Uuid> = plan.all_target_entries.union(&held_void).copied().collect();
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_ids(&entry_ids)
        .await?;
    Ok(())
}

async fn recheck_swept_batches(
    write: &Write<'_>,
    open_delete_entries: &BTreeSet<Uuid>,
    all_batches: &BTreeSet<Uuid>,
) -> Result<(), PersonRequestError> {
    if entries_batches(write, open_delete_entries)
        .await?
        .iter()
        .any(|batch| !all_batches.contains(batch))
    {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    Ok(())
}

async fn lock_parents_and_pending_proposals(
    write: &Write<'_>,
    parent_id: Uuid,
    batch_ids: &[Uuid],
    plan: &BatchPlan,
) -> Result<
    (
        Vec<person_request::Model>,
        Vec<(proposal::Model, Option<entry::Model>)>,
    ),
    PersonRequestError,
> {
    let parents = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(batch_ids)
        .await?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    proposals
        .pending_for_entries_locked(&plan.all_target_entries)
        .await?;
    let children = proposals.children(&[parent_id]).await?;
    verify_batch_plan(write, &children, plan)?;
    Ok((parents, children))
}

fn verify_batch_plan(
    write: &Write<'_>,
    children: &[(proposal::Model, Option<entry::Model>)],
    plan: &BatchPlan,
) -> Result<(), PersonRequestError> {
    for (child, _) in children {
        if !plan.planned_proposal_ids.contains(&child.id) {
            write.mark_stale_plan();
            return Err(PersonRequestError::StalePlan);
        }
        if child.status == "pending"
            && child.action == "delete"
            && (!plan.has_open_delete || !plan.open_delete_entries.contains(&child.knowledge_id))
        {
            write.mark_stale_plan();
            return Err(PersonRequestError::StalePlan);
        }
    }
    Ok(())
}

async fn check_batch_open_state(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    parent: &person_request::Model,
) -> Result<(), PersonRequestError> {
    open_space(write, space.space.id, SpaceEntry::Target(space.role)).await?;
    if parent.status == "withdrawn" {
        return Err(withdrawn_error(write, caller, parent, parent.decided_at).await?);
    }
    if parent.status != "pending" {
        return Err(PersonRequestError::AlreadyDecided(message!(
            messages,
            "request-already-decided-closed",
            request = named_request(parent, "the")
        )));
    }
    Ok(())
}

fn collect_batch_candidates<'a>(
    caller: &Caller,
    space: &AuthorizedSpace,
    parent: &person_request::Model,
    children: &'a [(proposal::Model, Option<entry::Model>)],
) -> Result<Vec<(&'a proposal::Model, &'a entry::Model)>, PersonRequestError> {
    let person_id = require_stored_id(caller.person_id())?;
    let mut open = Vec::new();
    let mut candidates = Vec::new();
    for (child, entry) in children {
        let entry = entry
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
        if !matches!(child.status.as_str(), "pending" | "stale") {
            continue;
        }
        open.push((child, entry));
        if proposal_allowed(
            space.role,
            person_id,
            child,
            entry,
            parent.reverses_decision,
        ) {
            candidates.push((child, entry));
        }
    }
    if !candidates.is_empty() {
        return Ok(candidates);
    }
    if space.role == SpaceRole::Contributor
        && parent.reverses_decision.is_none()
        && !open.is_empty()
        && open
            .iter()
            .all(|(child, entry)| child.requested_by == person_id && !is_rule_change(entry, child))
    {
        return Err(PersonRequestError::OwnParty {
            agent_proposed: open
                .iter()
                .any(|(child, _)| child.requester_agent_id.is_some()),
        });
    }
    Err(SpaceAccessError::PermissionRequired.into())
}

async fn verify_batch_viewed(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    parent: &person_request::Model,
    children: &[(proposal::Model, Option<entry::Model>)],
) -> Result<HashMap<Uuid, String>, PersonRequestError> {
    let person_id = require_stored_id(caller.person_id())?;
    let mut viewable = Vec::new();
    for (child, entry) in children {
        let entry = entry
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
        if proposal_viewable(
            space.role,
            person_id,
            child,
            entry,
            parent.reverses_decision,
        ) {
            viewable.push((child, entry));
        }
    }
    if viewable.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = viewable.iter().map(|(child, _)| child.id).collect();
    let stored_views = KnowledgeProposalViewRepository::builder()
        .connection(tx)
        .build()
        .viewed_for(space.space.tenant_id, person_id, &ids)
        .await?;
    let versions = load_base_versions(tx, &viewable).await?;
    let mut viewed = 0_u64;
    let mut hashes = HashMap::new();
    for (child, entry) in &viewable {
        let base = if child.action == "create" {
            None
        } else {
            find_content_version(&versions, entry.id, child.base_version)
        };
        let seen = held_edit::seen(child, Some(caller), Some(entry));
        let hash = proposal_hash(&seen, entry, base)?;
        if stored_views.get(&child.id) == Some(&hash) {
            viewed += 1;
            hashes.insert(child.id, hash);
        }
    }
    let of = viewable.len() as u64;
    if viewed < of {
        return Err(PersonRequestError::BatchNotViewed { viewed, of });
    }
    Ok(hashes)
}

async fn load_base_versions(
    tx: &DatabaseTransaction,
    viewable: &[(&proposal::Model, &entry::Model)],
) -> Result<Vec<version::Model>, PersonRequestError> {
    let pairs: Vec<(Uuid, i64)> = viewable
        .iter()
        .filter(|(child, _)| child.action != "create")
        .filter_map(|(child, _)| Some((child.knowledge_id, child.base_version?)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .by_pairs(&pairs)
        .await?)
}

async fn evaluate_batch_candidates(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, candidates): (&person_request::Model, &[(&proposal::Model, &entry::Model)]),
    viewed_hashes: &HashMap<Uuid, String>,
) -> Result<BatchEvaluation, PersonRequestError> {
    let mut state = BatchEvaluationState::default();
    // Each approval can change entries and proposals read by later candidates, so no bulk query fits.
    for &(child, entry) in candidates {
        let (child, entry) = if state.touched_entries.contains(&child.knowledge_id) {
            (
                reload_proposal(write, child.id).await?,
                reload_entry(write, entry.id).await?,
            )
        } else {
            (child.clone(), entry.clone())
        };
        evaluate_one_candidate(
            write,
            caller,
            (parent, child, entry),
            viewed_hashes,
            &mut state,
        )
        .await?;
    }
    Ok(state.into_evaluation())
}

#[derive(Default)]
struct BatchEvaluationState {
    touched_entries: HashSet<Uuid>,
    approved: Vec<String>,
    left_out: Vec<KnowledgeBatchLeftOut>,
    outcomes: Vec<RecordedOutcomeRow>,
    first_refusal: Option<PersonRequestError>,
    last_decision: Option<(Uuid, DateTimeWithTimeZone)>,
}

impl BatchEvaluationState {
    fn record_refusal(&mut self, proposal_id: Uuid, error: PersonRequestError) {
        let code = public_approval_refusal_code(&error);
        let message = error.message().english();
        self.left_out.push(KnowledgeBatchLeftOut {
            proposal_id: proposal_id.to_string(),
            code: code.to_owned(),
            message: message.clone(),
        });
        self.outcomes.push((proposal_id, Some((code, message))));
        if self.first_refusal.is_none() {
            self.first_refusal = Some(error);
        }
    }

    fn into_evaluation(self) -> BatchEvaluation {
        BatchEvaluation {
            approved: self.approved,
            left_out: self.left_out,
            outcomes: self.outcomes,
            first_refusal: self.first_refusal,
            last_decision: self.last_decision,
        }
    }
}

async fn evaluate_one_candidate(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, child, entry): (&person_request::Model, proposal::Model, entry::Model),
    viewed_hashes: &HashMap<Uuid, String>,
    state: &mut BatchEvaluationState,
) -> Result<(), PersonRequestError> {
    let child_id = child.id;
    if let Some(refusal) = precheck_candidate(&child, &entry) {
        state.record_refusal(child_id, refusal);
        return Ok(());
    }
    let Some(viewed_hash) = viewed_hashes.get(&child_id) else {
        return Err(anyhow::anyhow!("Viewed proposal hash is missing").into());
    };
    let target =
        match prepare_bound_target(write, caller, (parent, &child, &entry), (viewed_hash, None))
            .await
        {
            Ok((target, _, _, _)) => target,
            Err(error) if !is_system_error(&error) => {
                state.record_refusal(child_id, error);
                return Ok(());
            }
            Err(error) => return Err(error),
        };
    apply_candidate_savepoint(write, caller, (parent, target, entry), state).await
}

fn precheck_candidate(child: &proposal::Model, entry: &entry::Model) -> Option<PersonRequestError> {
    if child.status == "stale" {
        return Some(PersonRequestError::ProposalStale);
    }
    if is_rule_change(entry, child) {
        return Some(PersonRequestError::StepUpRequired);
    }
    if proposal_outdated(child, entry) {
        return Some(PersonRequestError::Outdated {
            written_for: child.base_version,
        });
    }
    None
}

async fn apply_candidate_savepoint(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, target, entry): (&person_request::Model, proposal::Model, entry::Model),
    state: &mut BatchEvaluationState,
) -> Result<(), PersonRequestError> {
    let child_id = target.id;
    let before_rule = entry.rule;
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    let rules_limit = write.state().settings().core.texts.rules as u64;
    let savepoint = write.transaction().begin().await?;
    let applied = apply_candidate_in(
        (&savepoint, write),
        caller,
        &target,
        entry,
        (&before, rules_limit),
    )
    .await;
    let (file_effects, applied_entry) = match applied {
        Ok(result) => {
            savepoint.commit().await?;
            result
        }
        Err(error) => {
            savepoint.rollback().await?;
            if is_system_error(&error) {
                return Err(error);
            }
            state.record_refusal(child_id, error);
            return Ok(());
        }
    };
    let published = file_effects.published;
    file_effects.record(write, &caller.tenant_id);
    finish_applied_side_effects(
        write,
        caller,
        (parent, &target),
        (&applied_entry, &before),
        before_rule,
    )
    .await?;
    let entry_id = applied_entry.id;
    let applied = AppliedEntry::builder()
        .entry(applied_entry)
        .before_rule(before_rule)
        .published_attachment(published)
        .build();
    let (decision, _, _) =
        persist_approval(write, caller, (parent, target), &applied, (None, false)).await?;
    state.touched_entries.insert(entry_id);
    state.approved.push(child_id.to_string());
    state.outcomes.push((child_id, None));
    state.last_decision = Some(decision);
    Ok(())
}

async fn apply_candidate_in(
    (tx, write): (&DatabaseTransaction, &Write<'_>),
    caller: &Caller,
    target: &proposal::Model,
    entry: entry::Model,
    (before, rules_limit): (&EntrySnapshot, u64),
) -> Result<(EntryFileEffects, entry::Model), PersonRequestError> {
    let file_effects = apply_entry_files_in(tx, write, caller, target, &entry).await?;
    let applied_entry =
        apply_person_request(tx, caller, target, entry, (before, rules_limit)).await?;
    Ok((file_effects, applied_entry))
}

fn is_system_error(error: &PersonRequestError) -> bool {
    matches!(error, PersonRequestError::StalePlan) || error.code() == "server.internal"
}

fn public_approval_refusal_code(error: &PersonRequestError) -> &'static str {
    match error {
        PersonRequestError::NameTaken
        | PersonRequestError::Knowledge(
            KnowledgeError::NameTaken { .. } | KnowledgeError::NameTakenByProposal { .. },
        ) => "knowledge.path_taken",
        PersonRequestError::NotFound | PersonRequestError::Knowledge(KnowledgeError::NotFound) => {
            "not_found.generic"
        }
        _ => error.code(),
    }
}

async fn finish_batch_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, parent): (&AuthorizedSpace, person_request::Model),
    eval: BatchEvaluation,
) -> Result<KnowledgeBatchApproval, PersonRequestError> {
    if eval.approved.is_empty() {
        return Err(eval
            .first_refusal
            .ok_or_else(|| anyhow::anyhow!("Batch approval evaluated no candidates"))?);
    }
    let (decision, decision_at) = eval
        .last_decision
        .ok_or_else(|| anyhow::anyhow!("Approved batch is missing decision"))?;
    let resolved = close_if_decided(write.transaction(), parent.clone(), decision).await?;
    let run_id = primary_key();
    let created_at = stored_time(write.now_millis()?)?;
    persist_approval_outcomes(
        write.transaction(),
        (space.space.tenant_id, space.space.id, run_id),
        &eval.outcomes,
        created_at,
    )
    .await?;
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        Some(&space.space.id.to_string()),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    record_batch_close_effects(write, caller, &parent, resolved, (decision, decision_at));
    let outcome = if eval.left_out.is_empty() {
        KnowledgeMarkOutcome::Done
    } else {
        KnowledgeMarkOutcome::PartlyDone
    };
    Ok(KnowledgeBatchApproval {
        outcome,
        approved: eval.approved,
        left_out: eval.left_out,
        request: Box::new(request),
        run_id,
    })
}

fn record_batch_close_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    resolved: bool,
    (decision, decision_at): (Uuid, DateTimeWithTimeZone),
) {
    if resolved {
        record_resolved_decision(
            write,
            caller,
            parent,
            BTreeMap::from([("decision".into(), json!(decision))]),
            (WriteOperation::ApprovePersonRequest, false),
        );
    }
    if let Some(agent_id) = parent.requester_agent_id {
        write.queue_arrival(
            parent.tenant_id,
            NewArrival::answer(
                (parent.space_id, agent_id),
                (parent.id, parent.from_task_id),
                Some(decision),
                stored_id(caller.person_id()),
                (decision_at, None),
            ),
        );
    }
}

async fn persist_approval_outcomes(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, run_id): (Uuid, Uuid, Uuid),
    outcomes: &[RecordedOutcomeRow],
    created_at: DateTimeWithTimeZone,
) -> Result<(), PersonRequestError> {
    let models = outcomes
        .iter()
        .enumerate()
        .map(|(index, (proposal_id, refusal))| {
            outcome::Model {
                id: primary_key(),
                tenant_id,
                space_id,
                run_id,
                position: i32::try_from(index).unwrap_or(i32::MAX),
                proposal_id: *proposal_id,
                refusal_code: refusal.as_ref().map(|(code, _)| (*code).to_owned()),
                refusal_message: refusal.as_ref().map(|(_, message)| message.clone()),
                created_at,
            }
            .into_active_model()
        })
        .collect();
    KnowledgeApprovalOutcomeRepository::builder()
        .connection(tx)
        .build()
        .insert_many(models)
        .await?;
    Ok(())
}

async fn assemble_batch_replay(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    authorized: &AuthorizedSpace,
    run_id: Uuid,
) -> Result<KnowledgeBatchApproval, PersonRequestError> {
    let tx = handle.transaction();
    let rows = KnowledgeApprovalOutcomeRepository::builder()
        .connection(tx)
        .build()
        .outcomes_for_run(authorized.space.tenant_id, authorized.space.id, run_id)
        .await?;
    let first_proposal_id = rows
        .first()
        .map(|row| row.proposal_id)
        .ok_or(PersonRequestError::NotFound)?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&[first_proposal_id])
        .await?;
    let request_id = proposals
        .first()
        .map(|proposal| proposal.request_id)
        .ok_or(PersonRequestError::NotFound)?;
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        Some(&authorized.space.id.to_string()),
        ItemRef::Id(&request_id.to_string()),
    )
    .await?;
    let mut approved = Vec::new();
    let mut left_out = Vec::new();
    for row in rows {
        match (row.refusal_code, row.refusal_message) {
            (None, _) => approved.push(row.proposal_id.to_string()),
            (Some(code), Some(message)) => {
                left_out.push(KnowledgeBatchLeftOut {
                    proposal_id: row.proposal_id.to_string(),
                    code,
                    message,
                });
            }
            (Some(_), None) => {
                return Err(anyhow::anyhow!("Left-out outcome is missing message").into());
            }
        }
    }
    let outcome = if left_out.is_empty() {
        KnowledgeMarkOutcome::Done
    } else {
        KnowledgeMarkOutcome::PartlyDone
    };
    Ok(KnowledgeBatchApproval {
        outcome,
        approved,
        left_out,
        request: Box::new(request),
        run_id,
    })
}
