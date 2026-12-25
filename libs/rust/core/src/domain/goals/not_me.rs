use std::slice::from_ref;

use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use uuid::Uuid;

use super::change::goal_key;
use super::words::goal_achieved_reason;
use super::{confirmation, health, pursuit};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_names;
use crate::domain::request_ask::invalid;
use crate::domain::request_decide::lock_decision_target;
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, decision_noun, locked_relay, not_me_result, record_void,
};
use crate::domain::request_relays::{RelayAct, RelayTarget, relay_gate, relay_words};
use crate::domain::stored::stored_time;
use crate::domain::{DecidedRequest, NotMeRequestInput, PersonRequestError, PersonRequestTarget};
use crate::entity::{
    space_goal, space_goal_pursuit, space_person_request as request, space_request_relay as relay,
};
use crate::repository::{
    GoalPursuitRepository, GoalRepository, MemberRepository, PersonRepository,
    PersonRequestRepository, SpaceRepository,
};
use crate::{Caller, Write, WriteOperation};

struct RestorablePursuit {
    pursuit: space_goal_pursuit::Model,
    agent_name: String,
}

struct GoalTakeBackPlan {
    goal: space_goal::Model,
    request: request::Model,
    relay: relay::Model,
    stands: bool,
    pursuit: Option<RestorablePursuit>,
}

/// Takes back a relayed goal confirmation after the owner confirms the preview.
pub(in crate::domain) async fn not_me_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    (recorded, step, input): (&relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<DecidedRequest, PersonRequestError> {
    let (row, _) =
        lock_decision_target(write, caller, target, WriteOperation::NotMeRequest).await?;
    let relay = locked_relay(write, caller, row.id, recorded).await?;
    if step != NotMeStep::Void {
        let field = if step == NotMeStep::Hold {
            "hold"
        } else {
            "undo"
        };
        return Err(invalid(
            field,
            "A goal confirmation cannot be held or undone; confirm its preview to take it back.",
        ));
    }
    let sign_in = relay_gate(
        write,
        caller,
        RelayTarget::Request(&row),
        (input.quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    let plan = build_plan(write, caller, row, relay).await?;
    let preview = preview_lines(write, caller, &plan).await?;
    let noun = decision_noun(Some(&plan.relay.operation));
    if input.confirm != Some(true) || input.preview.is_none() {
        return Err(PersonRequestError::ConfirmRequired { noun, preview });
    }
    if input.preview.as_deref() != Some(preview.as_slice()) {
        return Err(PersonRequestError::PreviewChanged { noun, preview });
    }
    let words = relay_words(
        write,
        caller,
        RelayTarget::Request(&plan.request),
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    let removed = words.map_or_else(Vec::new, |words| words.removed);
    apply_plan(write, caller, plan, removed).await
}

/// Reopens a resolved Achievement request, marks it stale if a check lost its pass, or leaves
/// it resolved when a newer decision or finished goal supersedes it.
pub(in crate::domain) async fn reopen_achievement(
    write: &mut Write<'_>,
    mut row: request::Model,
    _actor: Uuid,
) -> Result<request::Model, PersonRequestError> {
    let Some(goal_id) = row.goal_id else {
        return Ok(row);
    };
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let latest = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_achievement(goal.id)
        .await?;
    if goal.state != "active" || latest.as_ref().is_none_or(|item| item.id != row.id) {
        return Ok(row);
    }
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .live_by_id(&goal.space_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let checks = confirmation::standing_checks_named(write, &goal, &space.name)
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(lost) = checks.iter().find(|check| !check.passes()) {
        let reason =
            confirmation::lost_reason(&goal, &row, &lost.check.key).map_err(anyhow::Error::from)?;
        apply_due_void(&mut row, goal.owner_person_id);
        row.status = "stale".into();
        row.waits_on = None;
        row.reason = Some(reason);
        row.decided_at = Some(stored_time(write.now_millis()?)?);
    } else {
        apply_due_void(&mut row, goal.owner_person_id);
        confirmation::apply_checks(&mut row, &checks, Some(goal.revision));
    }
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?)
}

/// Recomputes a goal's health after its Achievement request reopened to wait again.
pub(in crate::domain) async fn refresh_reopened(
    write: &mut Write<'_>,
    goal_id: Uuid,
) -> Result<(), PersonRequestError> {
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let latest = pursuit::latest_row(write, goal.id)
        .await
        .map_err(anyhow::Error::from)?;
    let now = health::now(write).map_err(anyhow::Error::from)?;
    pursuit::update_goal(write, &goal, latest.as_ref(), now)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

async fn build_plan(
    write: &Write<'_>,
    caller: &Caller,
    request: request::Model,
    relay: relay::Model,
) -> Result<GoalTakeBackPlan, PersonRequestError> {
    let goal_id = request.goal_id.ok_or(PersonRequestError::NotFound)?;
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let latest = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_achievement(goal.id)
        .await?;
    let stands = goal.state == "achieved"
        && latest.as_ref().is_some_and(|item| item.id == request.id)
        && request.status == "resolved"
        && request.decision_id == Some(relay.id);
    let pursuit = if stands {
        restorable_pursuit(write, caller, &goal).await?
    } else {
        None
    };
    Ok(GoalTakeBackPlan {
        goal,
        request,
        relay,
        stands,
        pursuit,
    })
}

async fn restorable_pursuit(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<Option<RestorablePursuit>, PersonRequestError> {
    let Some(finished_at) = goal.finished_at else {
        return Ok(None);
    };
    let achieved_reason = goal_achieved_reason(&goal_key(goal));
    let Some(pursuit) = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .filter(|row| {
            row.ended_at == Some(finished_at)
                && row.end_reason.as_deref() == Some(achieved_reason.as_str())
        })
        .max_by_key(|row| (row.started_at, row.id))
    else {
        return Ok(None);
    };
    let tx = write.transaction();
    let members = MemberRepository::builder().connection(tx).build();
    let Some(agent) = members.by_agent(goal.space_id, pursuit.agent_id).await? else {
        return Ok(None);
    };
    if agent.state != "active"
        || agent.account_id != pursuit.sponsor_person_id
        || agent.role == "viewer"
    {
        return Ok(None);
    }
    let Some(sponsor) = members
        .by_space_and_account(
            &goal.space_id.to_string(),
            &pursuit.sponsor_person_id.to_string(),
        )
        .await?
    else {
        return Ok(None);
    };
    if sponsor.state != "active" || sponsor.role == "viewer" {
        return Ok(None);
    }
    let live_sponsor = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&caller.tenant_id, &pursuit.sponsor_person_id.to_string())
        .await?
        .is_some_and(|person| person.removed_at.is_none() && !person.left);
    if !live_sponsor {
        return Ok(None);
    }
    let agent_name = agent
        .agent_name
        .unwrap_or_else(|| "the pursuing agent".to_owned());
    Ok(Some(RestorablePursuit {
        pursuit,
        agent_name,
    }))
}

async fn preview_lines(
    write: &Write<'_>,
    caller: &Caller,
    plan: &GoalTakeBackPlan,
) -> Result<Vec<String>, PersonRequestError> {
    let goal_key = format_key(KeyKind::Goal, plan.goal.number);
    let req_key = format_key(
        KeyKind::Request,
        plan.request.number.ok_or(PersonRequestError::NotFound)?,
    );
    if !plan.stands {
        return Ok(vec![
            format!("Keeps {goal_key} {}", plan.goal.state),
            format!("Keeps {req_key} resolved"),
        ]);
    }
    let owner_id = plan.goal.owner_person_id.to_string();
    let names = people_names(write.transaction(), &caller.tenant_id, from_ref(&owner_id)).await?;
    let owner = names
        .get(&owner_id)
        .map(String::as_str)
        .unwrap_or("its owner");
    let mut lines = vec![
        format!("Makes {goal_key} active again with its checks as they were"),
        format!("Reopens {req_key} waiting on {owner}"),
    ];
    if let Some(restorable) = &plan.pursuit {
        lines.push(format!("Returns {} to {goal_key}", restorable.agent_name));
    }
    Ok(lines)
}

async fn apply_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    plan: GoalTakeBackPlan,
    removed: Vec<String>,
) -> Result<DecidedRequest, PersonRequestError> {
    let now_ms = write.now_millis()?;
    let now_db = stored_time(now_ms)?;
    let now_utc = now_db.with_timezone(&chrono::Utc);
    let after = if plan.stands {
        let mut updated = plan.request.clone();
        apply_due_void(&mut updated, plan.goal.owner_person_id);
        let parent = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(updated.into_active_model().reset_all())
            .await?;
        let restored = match plan.pursuit {
            Some(restorable) => Some(
                GoalPursuitRepository::builder()
                    .connection(write.transaction())
                    .build()
                    .reopen(restorable.pursuit, now_db)
                    .await?,
            ),
            None => None,
        };
        let mut facts = plan.goal.clone();
        facts.state = "active".into();
        facts.finished_at = None;
        facts.finished_by_person_id = None;
        facts.drop_reason = None;
        let mut active = plan.goal.clone().into_active_model();
        active.state = Set("active".into());
        active.finished_at = Set(None);
        active.finished_by_person_id = Set(None);
        active.drop_reason = Set(None);
        pursuit::apply_health(
            write,
            (&plan.goal, active, &facts),
            restored.as_ref(),
            now_utc,
        )
        .await
        .map_err(anyhow::Error::from)?;
        parent
    } else {
        plan.request.clone()
    };
    record_void(write, caller, (&plan.request, &after), (plan.relay, now_ms)).await?;
    not_me_result(write, caller, &after, removed).await
}
