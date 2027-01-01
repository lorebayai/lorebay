use lorebay_messages::{Message, Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{Draft, draft, next_version, save_version};
use super::change_proposal;
use super::not_me_proposal::{LockedProposal, lock_goal_for_not_me};
use crate::domain::person_request_events::request_event_metadata;
use crate::domain::request_decide::queue_answer_arrival;
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, check_preview_not_me, finish_preview_not_me, not_me_result,
    record_void,
};
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::domain::stored::stored_time;
use crate::entity::space_goal_proposal_version;
use crate::entity::{space_person_request, space_request_relay};
use crate::operation::object_refs;
use crate::repository::{
    GoalProposalVersionRepository, GoalRepository, GoalTermsRepository, PersonRequestRepository,
};
use crate::{
    Caller, DecidedRequest, GoalError, NotMeRequestInput, OperationAccess, PersonRequestError,
    StoredReason, Write, WriteOperation, messages,
};

#[derive(Clone, Copy)]
enum ChangeUndo {
    Current,
    Dropped,
    Later,
    Settled,
}

pub(in crate::domain) async fn not_me_goal_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (observed, relay, step, input): (
        &space_person_request::Model,
        &space_request_relay::Model,
        NotMeStep,
        NotMeRequestInput,
    ),
) -> Result<DecidedRequest, PersonRequestError> {
    let locked = lock_goal_for_not_me(write, caller, (observed, relay)).await?;
    let prep = check_preview_not_me(
        write,
        caller,
        (locked.request.clone(), locked.relay.clone()),
        (step, input.quote.as_deref(), "goal"),
    )
    .await?;
    let current = draft(write.transaction(), &locked.goal)
        .await
        .map_err(anyhow::Error::from)?;
    let mode = undo_mode(&locked, &current);
    let preview = preview(&locked, mode);
    let removed = finish_preview_not_me(
        write,
        caller,
        (&locked.request, &locked.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
    let after = apply_take_back(write, caller, &locked, (current, mode))
        .await
        .map_err(anyhow::Error::from)?;
    record_void(
        write,
        caller,
        (&locked.request, &after),
        (locked.relay, write.now_millis()?),
    )
    .await?;
    not_me_result(write, caller, &after, removed).await
}

fn undo_mode(locked: &LockedProposal, current: &Draft) -> ChangeUndo {
    if locked.request.status != "resolved" || locked.request.decision_id != Some(locked.relay.id) {
        return ChangeUndo::Settled;
    }
    let drop = locked
        .request
        .values
        .as_ref()
        .is_some_and(|v| v["drop_reason"].is_string());
    if drop
        && locked.goal.state == "dropped"
        && locked.goal.finished_at == Some(locked.relay.created_at)
    {
        return ChangeUndo::Dropped;
    }
    if drop || locked.goal.state != "active" {
        return ChangeUndo::Settled;
    }
    if current.terms.decision_id == Some(locked.relay.id) {
        ChangeUndo::Current
    } else {
        ChangeUndo::Later
    }
}

fn preview(locked: &LockedProposal, mode: ChangeUndo) -> Vec<Message> {
    let goal = Value::Text(super::change::goal_key(&locked.goal));
    vec![match mode {
        ChangeUndo::Current => message!(messages, "goal-take-back-change-current", goal = goal),
        ChangeUndo::Dropped => message!(messages, "goal-take-back-change-drop", goal = goal),
        ChangeUndo::Later => message!(messages, "goal-take-back-change-later", goal = goal),
        ChangeUndo::Settled => message!(
            messages,
            "request-take-back-keeps-goal",
            goal = goal,
            state = Value::Text(locked.goal.state.clone())
        ),
    }]
}

async fn apply_take_back(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: &LockedProposal,
    (current, mode): (Draft, ChangeUndo),
) -> Result<space_person_request::Model, GoalError> {
    let mut after = locked.request.clone();
    if matches!(mode, ChangeUndo::Settled) {
        return Ok(after);
    }
    let space = check_space(
        OperationAccess::Read(write.handle()),
        caller,
        &locked.goal.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    let version = change_proposal::version(write.transaction(), &after).await?;
    if matches!(mode, ChangeUndo::Later) {
        open_reversing(write, caller, (locked, &space), (current, version)).await?;
        return Ok(after);
    }
    let next = match mode {
        ChangeUndo::Dropped => {
            super::finish::reopen_locked(write, caller, (&space, locked.locked_goal()))
                .await?
                .terms
                .version
        }
        _ => restore_terms(write, caller, (locked, &space), version.base_terms_version).await?,
    };
    mark_taken_back(write, locked.goal.id, (next, locked.relay.id)).await?;
    reopen_version(write, &mut after, (next, locked.goal.owner_person_id)).await?;
    Ok(after)
}

async fn restore_terms(
    write: &mut Write<'_>,
    caller: &Caller,
    (locked, space): (&LockedProposal, &AuthorizedSpace),
    base: i64,
) -> Result<i64, GoalError> {
    let mut goal = locked.goal.clone();
    goal.terms_version = base;
    let mut restored = draft(write.transaction(), &goal).await?;
    next_version(write, caller, &locked.goal, &mut restored).await?;
    let saved = save_version(
        write,
        (caller, space),
        locked.locked_goal(),
        restored,
        WriteOperation::NotMeRequest,
    )
    .await?;
    Ok(saved.terms.version)
}

async fn mark_taken_back(
    write: &Write<'_>,
    goal: Uuid,
    (version, decision): (i64, Uuid),
) -> Result<(), GoalError> {
    let repo = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build();
    let mut terms = repo
        .at_version(goal, version)
        .await?
        .ok_or(GoalError::NotFound)?
        .into_active_model();
    terms.takes_back_decision_id = Set(Some(decision));
    repo.update(terms).await?;
    Ok(())
}

async fn open_reversing(
    write: &mut Write<'_>,
    caller: &Caller,
    (locked, space): (&LockedProposal, &AuthorizedSpace),
    (current, version): (Draft, space_goal_proposal_version::Model),
) -> Result<(), GoalError> {
    let mut goal = locked.goal.clone();
    goal.terms_version = version.base_terms_version;
    let before = draft(write.transaction(), &goal).await?;
    let approved: Draft = serde_json::from_value(version.draft.ok_or(GoalError::NotFound)?)
        .map_err(anyhow::Error::from)?;
    let mut reversing = current.clone();
    super::reversing::reverse(&mut reversing, &before, &approved)?;
    if super::difference::named_lines(write.transaction(), &caller.tenant_id, &current, &reversing)
        .await?
        .is_empty()
    {
        return Ok(());
    }
    let person = crate::people_names(
        write.transaction(),
        &caller.tenant_id,
        &[caller.person_id().into()],
    )
    .await?
    .remove(caller.person_id())
    .ok_or(GoalError::NotFound)?;
    let note = message!(
        messages,
        "goal-reversing-change",
        version = Value::Count(version.base_terms_version + 1),
        person = Value::Text(person)
    )
    .english();
    let input =
        serde_json::from_value(json!({"version":locked.goal.terms_version,"rationale":note}))
            .map_err(anyhow::Error::from)?;
    let _ = change_proposal::open(
        write,
        caller,
        (space, &locked.goal),
        (&input, reversing, Some(locked.relay.id)),
    )
    .await?;
    Ok(())
}

async fn reopen_version(
    write: &Write<'_>,
    row: &mut space_person_request::Model,
    (base, owner): (i64, Uuid),
) -> Result<(), GoalError> {
    let mut version = change_proposal::version(write.transaction(), row).await?;
    apply_due_void(row, owner);
    row.target_version += 1;
    version.version = row.target_version;
    version.base_terms_version = base;
    version.written_at = stored_time(write.now_millis()?)?;
    GoalProposalVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(version.into_active_model())
        .await?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.clone().into_active_model().reset_all())
        .await?;
    Ok(())
}

pub(in crate::domain) async fn reopen_goal_change(
    write: &mut Write<'_>,
    mut row: space_person_request::Model,
    _actor: Uuid,
) -> Result<space_person_request::Model, PersonRequestError> {
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.goal_id.ok_or(PersonRequestError::NotFound)?.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let version = change_proposal::version(write.transaction(), &row)
        .await
        .map_err(anyhow::Error::from)?;
    apply_due_void(&mut row, goal.owner_person_id);
    if goal.state != "active" || goal.terms_version != version.base_terms_version {
        row.status = "stale".into();
        row.waits_on = None;
        row.decided_at = Some(stored_time(write.now_millis()?)?);
        StoredReason::set_request(&change_proposal::stale_reason(&goal), &mut row);
    }
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?)
}

pub(in crate::domain) fn record_reopened_stale(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    actor: Uuid,
) -> Result<(), PersonRequestError> {
    if (row.kind == "goal_change" || row.gate.is_some()) && row.status == "stale" {
        write.record_holder_event(
            crate::REQUEST_STALE,
            (&row.tenant_id.to_string(), actor),
            (
                vec![object_refs("request", row.id, row.space_id)],
                request_event_metadata(row, crate::REQUEST_STALE, false),
            ),
        );
        queue_answer_arrival(
            write,
            row,
            (stored_time(write.now_millis()?)?.to_utc(), None),
        );
    }
    Ok(())
}
