use chrono::Duration;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::change::{draft, goal_key, lock_owned_goal, next_version, require_state, save_version};
use super::input::invalid;
use super::{GoalError, GoalWrite, NewGoalBudget, confirmation, health, periods};
use crate::StoredReason;
use crate::entity::{space_goal, space_goal_period};
use crate::repository::{GoalPeriodRepository, GoalRepository, PersonRequestRepository};
use crate::{Caller, Write, WriteOperation, messages};

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalStandingInput {
    /// A day, week, two_weeks or month; also sets the update cadence.
    pub period: String,
    /// A replacement per-period budget; omission preserves the existing budget.
    #[builder(default = None)]
    pub budget: Option<NewGoalBudget>,
}

/// Makes an active finite goal repeat, retaining its checks' wording versions.
pub async fn make_goal_standing(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    input: GoalStandingInput,
) -> Result<GoalWrite, GoalError> {
    let (space, mut locked) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::MakeGoalStanding).await?;
    let row = &locked.goal;
    require_state(write, row).await?;
    if row.kind != "finite" {
        return Err(GoalError::StateInvalid(message!(
            messages,
            "goal-standing-finite-only"
        )));
    }
    let cadence = cadence(&input.period)?;
    let mut draft = draft(write.transaction(), row).await?;
    let mut changes = super::GoalChanges {
        version: row.terms_version,
        cadence: Some(cadence.into()),
        budget: input.budget.map(Some),
        ..Default::default()
    };
    super::input::validate_terms(
        &mut changes,
        health::now(write)?.date_naive(),
        &write.state().settings().core.texts,
        &draft.terms,
    )?;
    super::change::change_terms(&mut draft.terms, caller, &changes);
    let switch = periods::close_time(write, row, health::now(write)?).await?;
    close_finite_periods(write, row, switch).await?;
    super::update_reads::capture_conversion(write, row, switch).await?;
    draft.terms.period = Some(input.period);
    draft.terms.deadline = None;
    draft.terms.cadence = cadence.into();
    next_version(write, caller, row, &mut draft).await?;
    let mut active = row.clone().into_active_model();
    active.kind = Set("standing".into());
    let standing = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    periods::open_at(
        write,
        &standing,
        &draft.terms,
        switch + Duration::milliseconds(1),
    )
    .await?;
    stale_achievement(write, caller, row).await?;
    locked.goal = standing;
    save_version(
        write,
        (caller, &space),
        locked,
        draft,
        WriteOperation::MakeGoalStanding,
    )
    .await
}

pub(super) fn cadence(period: &str) -> Result<&'static str, GoalError> {
    match period {
        "day" => Ok("daily"),
        "week" => Ok("weekly"),
        "two_weeks" => Ok("two_weeks"),
        "month" => Ok("monthly"),
        _ => Err(invalid(
            "period",
            message!(messages, "goal-standing-period"),
        )),
    }
}

async fn stale_achievement(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<(), GoalError> {
    let now = crate::live_database_now(write.transaction()).await?;
    let reopened =
        super::reopened_gates(write.transaction(), super::GateScope::Goals(&[row.id]), now).await?;
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_on_goal(row.id, now, &reopened)
        .await?;
    for request in requests.into_iter().filter(|r| r.kind == "achievement") {
        let reason = StoredReason::coded(
            "request_stale.goal_standing",
            message!(
                messages,
                "request-stale-goal-standing",
                goal = MessageValue::Text(goal_key(row))
            ),
        );
        confirmation::stale(write, caller, request, reason).await?;
    }
    Ok(())
}

async fn close_finite_periods(
    write: &Write<'_>,
    row: &space_goal::Model,
    switch: chrono::DateTime<chrono::Utc>,
) -> Result<(), GoalError> {
    let repo = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo
        .for_goals(&[row.id])
        .await?
        .into_iter()
        .filter(|p| p.outcome.is_none())
        .map(|p| p.id)
        .collect::<Vec<_>>();
    repo.update_many(
        &ids,
        space_goal_period::ActiveModel {
            outcome: Set(Some("ended".into())),
            ended_at: Set(Some(switch.fixed_offset())),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}
