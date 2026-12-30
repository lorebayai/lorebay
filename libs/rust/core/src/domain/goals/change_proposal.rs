use std::collections::BTreeSet;

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{IntoActiveModel, Set};
use serde_json::json;

use super::change::{Draft, draft, goal_key};
use super::finish::LockedGoal;
use super::propose_change::ProposedGoalChange;
use super::{GoalError, confirmation};
use crate::domain::person_request_events::request_event_metadata;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_decide::{HoldAction, queue_answer_arrival, settle_held_voids};
use crate::domain::space_access::{AuthorizedSpace, SpaceAccessError};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_goal, space_goal_proposal_version, space_person_request, space_task};
use crate::operation::object_refs;
use crate::repository::{GoalProposalVersionRepository, PersonRequestRepository, TaskRepository};
use crate::{
    Caller, GOAL_CHANGE_PROPOSED, REQUEST_CREATED, StoredReason, Write, WriteOperation, messages,
};

pub(super) enum TaskScope {
    None,
    Open,
    WithDescendants,
}

pub(super) async fn version(
    tx: &sea_orm::DatabaseTransaction,
    request: &space_person_request::Model,
) -> Result<space_goal_proposal_version::Model, GoalError> {
    GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .at_version(request.id, request.target_version)
        .await?
        .ok_or(GoalError::NotFound)
}

pub(super) async fn open(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    (input, proposed, reversal): (&ProposedGoalChange, Draft, Option<uuid::Uuid>),
) -> Result<(), GoalError> {
    let mut row = confirmation::new_request(write, caller, goal, (&[], 1)).await?;
    row.kind = "goal_change".into();
    row.reverses_decision = reversal;
    if reversal.is_some() {
        row.requester_agent_id = None;
    }
    row.prompt = Some(format!("Proposed change: {}", goal.title));
    let base = draft(write, goal).await?;
    row.values = Some(json!({
        "lines":input.drop.as_deref().map_or_else(|| super::difference::lines(&base, &proposed), |reason| vec![drop_line(goal, reason)]),
        "requires_step_up":input.drop.is_none() && super::difference::reworded(&base, &proposed),
        "base_version":goal.terms_version, "rationale":input.rationale,
        "drop_reason":input.drop,
    }));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    store_version(write, caller, (goal, &row), (input, proposed)).await?;
    write.queue_arrival(
        row.tenant_id,
        NewArrival::request(
            row.space_id,
            goal.owner_person_id,
            row.id,
            None,
            row.created_at,
        ),
    );
    write.record_kind_metadata(
        write.current_operation().ok_or(GoalError::NotFound)?,
        REQUEST_CREATED,
        &caller.tenant_id,
        (
            vec![object_refs("request", row.id, row.space_id)],
            request_event_metadata(&row, REQUEST_CREATED, false),
        ),
    );
    if reversal.is_none() {
        write.record_kind_metadata(
            WriteOperation::ProposeGoalChange,
            GOAL_CHANGE_PROPOSED,
            &caller.tenant_id,
            (
                vec![
                    object_refs("goal", goal.id, Some(space.space.id)),
                    object_refs("request", row.id, row.space_id),
                ],
                Default::default(),
            ),
        );
    }
    Ok(())
}

pub(super) fn stale_reason(goal: &space_goal::Model) -> StoredReason {
    let key = MessageValue::Text(goal_key(goal));
    match goal.state.as_str() {
        "proposed" => confirmation::returned_to_proposed_reason(goal),
        "dropped" | "achieved" => StoredReason::coded(
            "request_stale.goal_ended",
            message!(
                messages,
                "request-stale-goal-ended",
                goal = key,
                state = MessageValue::Text(goal.state.clone())
            ),
        ),
        _ => StoredReason::coded(
            "request_stale.goal_terms_changed",
            message!(
                messages,
                "request-stale-goal-terms-changed",
                goal = key,
                version = MessageValue::Count(goal.terms_version)
            ),
        ),
    }
}

pub(super) async fn stale_changes(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    except: Option<uuid::Uuid>,
) -> Result<(), GoalError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo
        .goal_changes_to_stale(goal.id)
        .await?
        .into_iter()
        .filter(|r| r.kind == "goal_change" && Some(r.id) != except)
        .map(|r| r.id)
        .collect::<Vec<_>>();
    let mut rows = repo.locked_ids(&ids).await?;
    settle_held_voids(write, &mut rows, |_, _| HoldAction::Keep)
        .await
        .map_err(anyhow::Error::from)?;
    for mut row in rows.into_iter().filter(|r| r.status == "pending") {
        row.waits_on = None;
        confirmation::stale(write, caller, row.clone(), stale_reason(goal)).await?;
        row.status = "stale".into();
        StoredReason::set_request(&stale_reason(goal), &mut row);
        queue_answer_arrival(write, &row, (super::health::now(write)?, None));
    }
    Ok(())
}

pub(super) async fn detail(
    (handle, state, caller): (crate::OperationHandle<'_>, &crate::LibraryState, &Caller),
    (goal, space): (&space_goal::Model, &AuthorizedSpace),
    (details, request): (
        &mut crate::PersonRequestListItem,
        &space_person_request::Model,
    ),
) -> Result<(), GoalError> {
    let version = version(handle.transaction(), request).await?;
    let Some(crate::RequestWords::Proposal(words)) = &mut details.words else {
        return Ok(());
    };
    let Some(proposal) = words.proposals.first_mut() else {
        return Ok(());
    };
    proposal.base_version = Some(version.base_terms_version);
    proposal.rationale = Some(version.rationale);
    if request.status != "pending" {
        return Ok(());
    }
    let context = (handle.transaction(), state, caller);
    if let Some(reason) = version.drop_reason {
        proposal.difference = vec![drop_line(goal, &reason)];
        let pursuit =
            super::pursuit::latest_pursuit((handle.transaction(), state), caller, goal.id)
                .await?
                .filter(|p| p.row.ended_at.is_none())
                .map(|p| (p.addressed_name, p.row));
        let tasks =
            super::finish::preview_open_with_descendants(handle.transaction(), goal.id).await?;
        proposal.effects = Some(
            super::finish::ending_preview_lines(
                goal,
                pursuit.as_ref(),
                &tasks,
                super::finish::PreviewCase::Joined,
            )
            .iter()
            .map(lorebay_messages::Message::english)
            .collect(),
        );
    } else {
        let draft: Draft = serde_json::from_value(version.draft.ok_or(GoalError::NotFound)?)
            .map_err(anyhow::Error::from)?;
        let before = Box::pin(super::read::render(context, goal.clone(), space, None)).await?;
        let preview = Box::pin(super::read::render_draft(context, goal, (space, &draft))).await?;
        proposal.effects = Some(check_effects(&before, &preview));
        proposal.preview = Some(Box::new(preview.health.clone()));
        proposal.goal = Some(Box::new(preview));
    }
    Ok(())
}

pub(super) async fn lock_tasks_and_requests(
    write: &Write<'_>,
    locked: &LockedGoal,
    scope: TaskScope,
    extra: Option<uuid::Uuid>,
) -> Result<Vec<space_task::Model>, GoalError> {
    let goal = locked.goal.id;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let gates = repo.gate_approvals_to_stale(goal).await?;
    let also = gates
        .iter()
        .filter_map(|row| row.from_task_id)
        .collect::<Vec<_>>();
    let tasks = lock_tasks(write, locked, scope, &also).await?;
    let mut ids = repo
        .goal_changes_to_stale(goal)
        .await?
        .into_iter()
        .map(|r| r.id)
        .collect::<Vec<_>>();
    ids.extend(gates.iter().map(|row| row.id));
    ids.extend(extra);
    ids.extend(
        repo.latest_achievements_for_goals(&[goal])
            .await?
            .values()
            .map(|r| r.id),
    );
    repo.locked_ids(&ids).await?;
    Ok(tasks)
}

async fn lock_tasks(
    write: &Write<'_>,
    locked: &LockedGoal,
    scope: TaskScope,
    also: &[uuid::Uuid],
) -> Result<Vec<space_task::Model>, GoalError> {
    let goal = locked.goal.id;
    if matches!(scope, TaskScope::WithDescendants) {
        return super::finish::lock_open_with_descendants(write, goal, also, &locked.goals).await;
    }
    let repo = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let open = if matches!(scope, TaskScope::Open) {
        repo.open_under_goal(goal).await?
    } else {
        Vec::new()
    };
    let ids = open
        .iter()
        .map(|task| task.id)
        .chain(also.iter().copied())
        .collect::<BTreeSet<_>>();
    let tasks = repo
        .lock_no_key_update(&ids.into_iter().collect::<Vec<_>>())
        .await?;
    if tasks
        .iter()
        .any(|task| task.goal_id.is_some_and(|id| !locked.goals.contains(&id)))
    {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok(tasks
        .into_iter()
        .filter(|task| {
            matches!(scope, TaskScope::Open)
                && task.goal_id == Some(goal)
                && matches!(task.state.as_str(), "planned" | "working" | "waiting")
        })
        .collect())
}

fn check_effects(before: &super::Goal, preview: &super::Goal) -> Vec<String> {
    before
        .terms
        .checks
        .iter()
        .filter_map(|old| {
            let new = preview.terms.checks.iter().find(|c| c.id == old.id)?;
            (old.state != new.state).then(|| match &new.reset {
                Some(reset) => format!("{}: {} → {} ({reset})", old.key, old.state, new.state),
                None => format!("{}: {} → {}", old.key, old.state_line, new.state_line),
            })
        })
        .collect()
}

async fn store_version(
    write: &Write<'_>,
    caller: &Caller,
    (goal, row): (&space_goal::Model, &space_person_request::Model),
    (input, mut proposed): (&ProposedGoalChange, Draft),
) -> Result<(), GoalError> {
    proposed.identities.retain(|id| {
        proposed
            .checks
            .iter()
            .any(|check| check.check_id == id.id && check.goal_id.is_nil())
    });
    GoalProposalVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_proposal_version::ActiveModel {
            request_id: Set(row.id),
            version: Set(1),
            tenant_id: Set(goal.tenant_id),
            base_terms_version: Set(goal.terms_version),
            draft: Set(input
                .drop
                .is_none()
                .then(|| serde_json::to_value(proposed))
                .transpose()
                .map_err(anyhow::Error::from)?),
            drop_reason: Set(input.drop.clone()),
            rationale: Set(input.rationale.clone()),
            author_person_id: Set(require_stored_id(caller.person_id())?),
            author_agent_id: Set(row
                .reverses_decision
                .is_none()
                .then(|| caller.agent_id())
                .flatten()),
            written_at: Set(stored_time(write.now_millis()?)?),
        })
        .await?;
    Ok(())
}

fn drop_line(goal: &space_goal::Model, reason: &str) -> String {
    message!(
        messages,
        "goal-change-drop",
        goal = MessageValue::Text(goal_key(goal)),
        reason = MessageValue::Text(reason.into())
    )
    .english()
}
