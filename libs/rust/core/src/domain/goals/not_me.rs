use std::slice::from_ref;

use lorebay_messages::{Message, Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::{confirmation, pursuit};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_names;
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, finish_preview_not_me, not_me_result, prepare_preview_not_me,
    record_void,
};
use crate::domain::stored::stored_time;
use crate::domain::{DecidedRequest, NotMeRequestInput, PersonRequestError, PersonRequestTarget};
use crate::entity::{
    space_goal, space_goal_pursuit, space_person_request as request, space_request_relay as relay,
};
use crate::repository::{
    GoalPursuitRepository, GoalRepository, MemberRepository, PersonRepository,
    PersonRequestRepository, SpaceRepository,
};
use crate::{Caller, Write, messages};

struct RestorablePursuit {
    pursuit: space_goal_pursuit::Model,
    agent_name: Option<String>,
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
    let prep = prepare_preview_not_me(
        write,
        caller,
        target,
        (recorded, step, input.quote.as_deref(), "goal"),
    )
    .await?;
    let plan = build_plan(write, caller, prep.row, prep.relay).await?;
    let preview = preview_lines(write, caller, &plan).await?;
    let removed = finish_preview_not_me(
        write,
        caller,
        (&plan.request, &plan.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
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
    let checks = confirmation::standing_checks_for(write, &goal, &space.name, None)
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(lost) = checks.iter().find(|check| !check.passes()) {
        let reason =
            confirmation::lost_reason(&goal, &row, &lost.check.key).map_err(anyhow::Error::from)?;
        apply_due_void(&mut row, goal.owner_person_id);
        row.status = "stale".into();
        row.waits_on = None;
        crate::StoredReason::set_request(&reason, &mut row);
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
    let Some(pursuit) = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .filter(|row| {
            row.ended_at == Some(finished_at)
                && row.end_reason_code.as_deref() == Some("work_end.goal_achieved")
        })
        .max_by_key(|row| (row.started_at, row.id))
    else {
        return Ok(None);
    };
    let tx = write.transaction();
    let members = MemberRepository::builder().connection(tx).build();
    let Some(agent) = members
        .by_agent(goal.space_id, pursuit.agent_id)
        .await?
        .filter(|row| {
            row.state == "active"
                && row.account_id == pursuit.sponsor_person_id
                && row.role != "viewer"
        })
    else {
        return Ok(None);
    };
    let sponsor_id = pursuit.sponsor_person_id.to_string();
    let sponsor = members
        .by_space_and_account(&goal.space_id.to_string(), &sponsor_id)
        .await?
        .is_some_and(|row| row.state == "active" && row.role != "viewer");
    let live_sponsor = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&caller.tenant_id, &sponsor_id)
        .await?
        .is_some_and(|person| person.removed_at.is_none() && !person.left);
    if !sponsor || !live_sponsor {
        return Ok(None);
    }
    Ok(Some(RestorablePursuit {
        pursuit,
        agent_name: agent.agent_name,
    }))
}

async fn preview_lines(
    write: &Write<'_>,
    caller: &Caller,
    plan: &GoalTakeBackPlan,
) -> Result<Vec<Message>, PersonRequestError> {
    let goal_key = format_key(KeyKind::Goal, plan.goal.number);
    let goal = || Value::Text(goal_key.clone());
    let request = Value::Text(format_key(
        KeyKind::Request,
        plan.request.number.ok_or(PersonRequestError::NotFound)?,
    ));
    if !plan.stands {
        return Ok(vec![
            message!(
                messages,
                "request-take-back-keeps-goal",
                goal = goal(),
                state = Value::Text(plan.goal.state.clone())
            ),
            message!(
                messages,
                "request-take-back-keeps-resolved",
                request = request
            ),
        ]);
    }
    let owner_id = plan.goal.owner_person_id.to_string();
    let names = people_names(write.transaction(), &caller.tenant_id, from_ref(&owner_id)).await?;
    let reopens = match names.get(&owner_id) {
        Some(owner) => message!(
            messages,
            "request-take-back-reopens",
            request = request,
            person = Value::Text(owner.clone())
        ),
        None => message!(
            messages,
            "request-take-back-reopens-owner",
            request = request
        ),
    };
    let mut lines = vec![
        message!(messages, "request-take-back-activates-goal", goal = goal()),
        reopens,
    ];
    if let Some(restorable) = &plan.pursuit {
        lines.push(match &restorable.agent_name {
            Some(agent) => message!(
                messages,
                "request-take-back-returns-agent",
                agent = Value::Text(agent.clone()),
                goal = goal()
            ),
            None => message!(messages, "request-take-back-returns-pursuer", goal = goal()),
        });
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
        let facts = space_goal::Model {
            state: "active".into(),
            finished_at: None,
            finished_by_person_id: None,
            drop_reason: None,
            ..plan.goal.clone()
        };
        super::periods::restore(write, &plan.goal)
            .await
            .map_err(anyhow::Error::from)?;
        let active = facts.clone().into_active_model().reset_all();
        pursuit::apply_health(
            write,
            (&plan.goal, active, &facts),
            restored.as_ref(),
            now_utc,
        )
        .await
        .map_err(anyhow::Error::from)?;
        notify_restored(write, caller, &facts, restored.as_ref(), now_utc).await?;
        parent
    } else {
        plan.request.clone()
    };
    record_void(write, caller, (&plan.request, &after), (plan.relay, now_ms)).await?;
    not_me_result(write, caller, &after, removed).await
}

async fn notify_restored(
    write: &mut Write<'_>,
    caller: &Caller,
    facts: &space_goal::Model,
    restored: Option<&space_goal_pursuit::Model>,
    now_utc: chrono::DateTime<chrono::Utc>,
) -> Result<(), PersonRequestError> {
    if let Some(pursuit) = restored {
        let version = Some(facts.terms_version);
        pursuit::queue_pursuer_notice(write, caller, "goal_reopened", (pursuit, version), now_utc)
            .map_err(anyhow::Error::from)?;
    }
    pursuit::queue_goal_agent_notices(
        write,
        caller,
        facts,
        ("goal_reopened", restored.map(|p| p.agent_id)),
        (Some(facts.terms_version), now_utc),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(())
}
