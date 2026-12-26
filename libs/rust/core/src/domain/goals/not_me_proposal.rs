use lorebay_messages::{Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use typed_builder::TypedBuilder;

use super::change::goal_key;
use super::confirmation::{self, Touched};
use super::finish::{Ending, end_goal};
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, check_preview_not_me, finish_preview_not_me, locked_relay,
    not_me_result, record_void,
};
use crate::domain::request_routing::lock_request_space;
use crate::domain::space_access::{AuthorizedSpace, WRITE_ROLES};
use crate::domain::stored::stored_time;
use crate::entity::{space_goal, space_person_request, space_request_relay, space_task};
use crate::repository::{GoalRepository, PersonRequestRepository, TaskRepository};
use crate::{Caller, DecidedRequest, NotMeRequestInput, PersonRequestError, Write, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LockedProposal {
    space: AuthorizedSpace,
    goal: space_goal::Model,
    request: space_person_request::Model,
    relay: space_request_relay::Model,
    tasks: Vec<space_task::Model>,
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
    let preview = if stands {
        vec![message!(
            messages,
            "goal-take-back-proposal",
            goal = Value::Text(key),
            count = Value::Count(
                i64::try_from(locked.tasks.iter().filter(|t| t.state == "planned").count())
                    .unwrap_or(i64::MAX)
            )
        )]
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

async fn lock_goal_for_not_me(
    write: &Write<'_>,
    caller: &Caller,
    (observed, recorded): (&space_person_request::Model, &space_request_relay::Model),
) -> Result<LockedProposal, PersonRequestError> {
    let space_id = observed.space_id.ok_or(PersonRequestError::NotFound)?;
    let space = lock_request_space(write, caller, &space_id.to_string(), WRITE_ROLES).await?;
    let goal_id = observed.goal_id.ok_or(PersonRequestError::NotFound)?;
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(space_id, &goal_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let tasks = if recorded.operation == "approve_goal" {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_open_under_goal(goal_id)
            .await?
    } else {
        Vec::new()
    };
    let request = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            &space_id.to_string(),
            ItemRef::parse(KeyKind::Request, &observed.id.to_string()),
        )
        .await?
        .filter(|r| r.kind == "goal_proposal" && r.goal_id == Some(goal_id))
        .ok_or(PersonRequestError::NotFound)?;
    let relay = locked_relay(write, caller, request.id, recorded).await?;
    Ok(LockedProposal {
        space,
        goal,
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
            end_goal(
                write,
                caller,
                &locked.goal,
                (Ending::ReturnedToProposed, locked.tasks),
            )
            .await
            .map_err(anyhow::Error::from)?
        } else {
            let mut active = locked.goal.clone().into_active_model();
            active.state = Set("proposed".into());
            active.updated_at = Set(stored_time(write.now_millis()?)?);
            GoalRepository::builder()
                .connection(write.transaction())
                .build()
                .update(active)
                .await?
        };
        confirmation::sync(write, (caller, &locked.space), &goal, Touched::Nothing)
            .await
            .map_err(anyhow::Error::from)?;
        apply_due_void(&mut after, goal.owner_person_id);
        after.target_version += 1;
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
