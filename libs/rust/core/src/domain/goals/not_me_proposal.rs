use std::collections::BTreeSet;
use std::iter::once;

use lorebay_messages::{Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::GoalError;
use super::change::goal_key;
use super::finish::{Ending, LockedGoal, end_goal};
use super::{confirmation, health, pursuit};
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, check_preview_not_me, finish_preview_not_me, locked_relay,
    not_me_result, record_void,
};
use crate::domain::request_routing::lock_request_space;
use crate::domain::space_access::{SpaceAccessError, WRITE_ROLES};
use crate::domain::stored::stored_time;
use crate::domain::task_leases::cascade_walk;
use crate::entity::{space_goal, space_person_request, space_request_relay, space_task};
use crate::repository::{GoalRepository, PersonRequestRepository};
use crate::{Caller, DecidedRequest, NotMeRequestInput, PersonRequestError, Write, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LockedProposal {
    pub(super) achievement: Option<space_person_request::Model>,
    pub(super) goal: space_goal::Model,
    pub(super) goals: BTreeSet<Uuid>,
    pub(super) request: space_person_request::Model,
    pub(super) relay: space_request_relay::Model,
    pub(super) tasks: Vec<space_task::Model>,
}

impl LockedProposal {
    pub(super) fn locked_goal(&self) -> LockedGoal {
        LockedGoal {
            goal: self.goal.clone(),
            goals: self.goals.clone(),
            open_tasks: Vec::new(),
        }
    }
}

/// Returns a relayed goal decision to its owner after the owner confirms the effects.
pub(in crate::domain) async fn not_me_goal_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    (observed, recorded, step, input): (
        &space_person_request::Model,
        &space_request_relay::Model,
        NotMeStep,
        NotMeRequestInput,
    ),
) -> Result<DecidedRequest, PersonRequestError> {
    let locked = lock_goal_for_not_me(write, caller, (observed, recorded)).await?;
    let prep = check_preview_not_me(
        write,
        caller,
        (locked.request.clone(), locked.relay.clone()),
        (step, input.quote.as_deref(), "goal"),
    )
    .await?;
    let stands = locked.request.status == "resolved"
        && locked.request.decision_id == Some(locked.relay.id)
        && locked.goal.state
            == if locked.relay.operation == "approve_goal" {
                "active"
            } else {
                "declined"
            };
    let key = goal_key(&locked.goal);
    let direct_planned: Vec<_> = locked
        .tasks
        .iter()
        .filter(|task| task.goal_id == Some(locked.goal.id) && task.state == "planned")
        .cloned()
        .collect();
    let (mut canceled, _) = cascade_walk(&direct_planned, &locked.tasks);
    canceled.extend(direct_planned.iter().map(|task| task.id));
    let planned = canceled.len();
    let preview = if stands {
        vec![if planned == 0 {
            message!(
                messages,
                "goal-take-back-proposal-only",
                goal = Value::Text(key)
            )
        } else {
            message!(
                messages,
                "goal-take-back-proposal",
                goal = Value::Text(key),
                count = Value::Count(i64::try_from(planned).unwrap_or(i64::MAX))
            )
        }]
    } else {
        vec![message!(
            messages,
            "request-take-back-keeps-goal",
            goal = Value::Text(key),
            state = Value::Text(locked.goal.state.clone())
        )]
    };
    let removed = finish_preview_not_me(
        write,
        caller,
        (&locked.request, &locked.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
    apply(write, caller, locked, (stands, removed)).await
}

pub(super) async fn lock_goal_for_not_me(
    write: &Write<'_>,
    caller: &Caller,
    (observed, recorded): (&space_person_request::Model, &space_request_relay::Model),
) -> Result<LockedProposal, PersonRequestError> {
    let space_id = observed.space_id.ok_or(PersonRequestError::NotFound)?;
    lock_request_space(write, caller, &space_id.to_string(), WRITE_ROLES).await?;
    let goal_id = observed.goal_id.ok_or(PersonRequestError::NotFound)?;
    let locked = super::finish::lock_ending_goal(write, space_id, &goal_id.to_string())
        .await
        .map_err(|error| match error {
            GoalError::Access(SpaceAccessError::StalePlan) => PersonRequestError::StalePlan,
            other => anyhow::Error::from(other).into(),
        })?;
    super::periods::hold_after_close(write, &locked.goal_ids()).await?;
    let scope = if recorded.operation == "approve_goal" {
        super::change_proposal::TaskScope::WithDescendants
    } else {
        super::change_proposal::TaskScope::None
    };
    let tasks =
        super::change_proposal::lock_tasks_and_requests(write, &locked, scope, Some(observed.id))
            .await
            .map_err(|error| match error {
                GoalError::Access(SpaceAccessError::StalePlan) => PersonRequestError::StalePlan,
                other => anyhow::Error::from(other).into(),
            })?;
    let goal = locked.goal;
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let achievement = if recorded.operation == "approve_goal" {
        repo.latest_achievements_for_goals(&[goal_id])
            .await?
            .remove(&goal_id)
    } else {
        None
    };
    let ids: Vec<_> = once(observed.id)
        .chain(achievement.as_ref().map(|row| row.id))
        .collect();
    // Lock every affected request by ID before locking any relay.
    let mut requests = repo.locked_ids(&ids).await?;
    let index = requests
        .iter()
        .position(|row| row.id == observed.id)
        .ok_or(PersonRequestError::NotFound)?;
    let request = requests.remove(index);
    if request.space_id != Some(space_id)
        || !matches!(request.kind.as_str(), "goal_proposal" | "goal_change")
        || request.goal_id != Some(goal_id)
    {
        return Err(PersonRequestError::NotFound);
    }
    let achievement = requests.into_iter().next();
    let relay = locked_relay(write, caller, request.id, recorded).await?;
    Ok(LockedProposal {
        achievement,
        goal,
        goals: locked.goals,
        request,
        relay,
        tasks,
    })
}

async fn apply(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedProposal,
    (stands, removed): (bool, Vec<String>),
) -> Result<DecidedRequest, PersonRequestError> {
    let before = locked.request;
    let mut after = before.clone();
    if stands {
        let goal = if locked.relay.operation == "approve_goal" {
            return_approved_goal(write, caller, &locked.goal, locked.tasks).await?
        } else {
            let mut active = locked.goal.clone().into_active_model();
            active.state = Set("proposed".into());
            active.revision = Set(locked.goal.revision + 1);
            active.updated_at = Set(stored_time(write.now_millis()?)?);
            GoalRepository::builder()
                .connection(write.transaction())
                .build()
                .update(active)
                .await?
        };
        if let Some(achievement) = locked.achievement.filter(|row| row.status == "pending") {
            confirmation::stale(
                write,
                caller,
                achievement,
                confirmation::returned_to_proposed_reason(&goal),
            )
            .await
            .map_err(anyhow::Error::from)?;
        }
        apply_due_void(&mut after, goal.owner_person_id);
        after.target_version += 1;
        let draft = super::change::draft(write.transaction(), &goal)
            .await
            .map_err(anyhow::Error::from)?;
        super::revise::store(write, caller, (&goal, &after), (Some(&draft), None, ""))
            .await
            .map_err(anyhow::Error::from)?;
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(after.clone().into_active_model().reset_all())
            .await?;
    }
    let now = write.now_millis()?;
    record_void(write, caller, (&before, &after), (locked.relay, now)).await?;
    not_me_result(write, caller, &after, removed).await
}

async fn return_approved_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    tasks: Vec<space_task::Model>,
) -> Result<space_goal::Model, PersonRequestError> {
    let active_pursuer = pursuit::latest_row(write, goal.id)
        .await
        .map_err(anyhow::Error::from)?
        .filter(|row| row.ended_at.is_none())
        .map(|row| row.agent_id);
    let ended = end_goal(write, caller, goal, (Ending::ReturnedToProposed, tasks))
        .await
        .map_err(anyhow::Error::from)?;
    let now = health::now(write).map_err(anyhow::Error::from)?;
    pursuit::queue_goal_agent_notices(
        write,
        caller,
        &ended,
        ("goal_returned", active_pursuer),
        (None, now),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(ended)
}
