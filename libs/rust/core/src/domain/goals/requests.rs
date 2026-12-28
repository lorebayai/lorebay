use super::confirm::goal_relay_error;
use super::confirmation::{AchievementValues, StandingCheck};
use super::pursuit::PursuitTarget;
use super::{GoalError, confirmation};
use crate::domain::id::primary_key;
use crate::domain::person_request_apply::resolution_channel_and_tool;
use crate::domain::person_request_events::request_event_metadata;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_ask::next_identifiers;
use crate::domain::request_relays::{RelayAct, RelayContext, RelayTarget};
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_space_membership, tenant_space,
};
use crate::domain::space_state::{SpaceEntry, open_space};
use crate::domain::stored::stored_id;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_goal, space_person_request};
use crate::operation::object_refs;
use crate::repository::PersonRequestRepository;
use crate::repository::{GoalRepository, MemberRepository};
use crate::{ACHIEVEMENT_REQUESTS_SURFACE, CallerError, WriteOperation};
use crate::{Caller, REQUEST_CREATED, REQUEST_RESOLVED, Write, messages};
use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel, prelude::DateTimeWithTimeZone};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(super) async fn open_achievement(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (checks, revision): (&[StandingCheck], i64),
) -> Result<(), GoalError> {
    let row = new_request(write, caller, goal, (checks, revision)).await?;
    open(write, caller, row).await?;
    Ok(())
}

pub(super) async fn open(
    write: &mut Write<'_>,
    caller: &Caller,
    row: space_person_request::Model,
) -> Result<space_person_request::Model, GoalError> {
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    let arrival = NewArrival::request(
        row.space_id,
        row.waits_on.ok_or(GoalError::NotFound)?,
        row.id,
        None,
        row.created_at,
    );
    write.queue_arrival(row.tenant_id, arrival);
    let refs = vec![object_refs("request", row.id, row.space_id)];
    let metadata = request_event_metadata(&row, REQUEST_CREATED, false);
    let operation = write
        .current_operation()
        .ok_or_else(|| anyhow::anyhow!("Missing goal operation"))?;
    write.record_kind_metadata(
        operation,
        REQUEST_CREATED,
        &caller.tenant_id,
        (refs, metadata),
    );
    Ok(row)
}

pub(super) async fn new_request(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (checks, revision): (&[StandingCheck], i64),
) -> Result<space_person_request::Model, GoalError> {
    let space = goal.space_id.to_string();
    let (number, link_token) = next_identifiers(write, &space).await?;
    let values = confirmation::values(checks);
    let now = stored_time(write.now_millis()?)?;
    let opening = AchievementRequestOpening::builder()
        .id(primary_key())
        .number(number)
        .link_token(link_token)
        .requested_by(require_stored_id(caller.person_id())?)
        .requester_agent_id(caller.agent_id())
        .created_at(now)
        .build();
    Ok(achievement_request_model(goal, &values, revision, opening))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AchievementRequestOpening {
    id: Uuid,
    number: i64,
    link_token: String,
    requested_by: Uuid,
    requester_agent_id: Option<Uuid>,
    created_at: DateTimeWithTimeZone,
}

fn achievement_request_model(
    goal: &space_goal::Model,
    values: &AchievementValues,
    revision: i64,
    opening: AchievementRequestOpening,
) -> space_person_request::Model {
    space_person_request::Model {
        text_folded: String::new(),
        id: opening.id,
        tenant_id: goal.tenant_id,
        space_id: Some(goal.space_id),
        number: Some(opening.number),
        link_token: opening.link_token,
        requested_by: opening.requested_by,
        requester_agent_id: opening.requester_agent_id,
        operation: None,
        arguments: None,
        opened_for_join: false,
        reverses_decision: None,
        from_task_id: None,
        open_task_id: None,
        goal_id: Some(goal.id),
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(goal.owner_person_id),
        status: "pending".into(),
        kind: "achievement".into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: opening.created_at,
        target_version: revision,
        blocking: false,
        prompt: Some(values.label(None)),
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        if_no_answer_at: None,
        options: None,
        values: Some(json!(values)),
        details: None,
        decided_channel: None,
        decided_device: None,
        decided_tool: None,
        decision_id: None,
        resolution_decision: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        resolution_text: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        host_kind: None,
        host_target: None,
        host_target_kind: None,
    }
}

pub(super) async fn resolve(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, mut row): (&space_goal::Model, space_person_request::Model),
    (decision, text, act): (&str, Option<String>, RelayAct),
    (relay, from_step_up_page): (Option<&RelayContext>, bool),
) -> Result<(), GoalError> {
    let (channel, device, tool) = resolution_channel_and_tool(
        write.transaction(),
        caller,
        row.id,
        (relay.is_some(), from_step_up_page),
    )
    .await
    .map_err(goal_relay_error)?;
    let decision_id = primary_key();
    if let Some(relay) = relay {
        let target = RelayTarget::Goal {
            goal,
            request: Some(&row),
        };
        relay
            .record(write, caller, target, (None, decision_id, act, None, None))
            .await
            .map_err(goal_relay_error)?;
    }
    row.status = "resolved".into();
    row.decision_id = Some(decision_id);
    row.decided_by = Some(require_stored_id(caller.person_id())?);
    row.decided_at = Some(stored_time(write.now_millis()?)?);
    row.decided_channel = Some(channel.into());
    row.decided_device = device;
    row.decided_tool = tool;
    row.resolution_decision = Some(decision.into());
    row.resolution_text = text;
    confirmation::save(write, caller, &row, REQUEST_RESOLVED).await
}

/// Locks the space's member rows in `id` order, then the goal, for a decision only its owner takes.
pub(super) async fn lock_goal_for_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, space_goal::Model), GoalError> {
    write
        .begin_operation(caller, operation, target.into())
        .await??;
    if matches!(
        operation,
        WriteOperation::ConfirmGoal | WriteOperation::NotYetGoal
    ) && caller.is_agent()
        && !write
            .state()
            .settings()
            .released
            .contains(ACHIEVEMENT_REQUESTS_SURFACE)
    {
        return Err(CallerError::PersonRequired.into());
    }
    let space = match target.path_space {
        Some(space) => space.to_owned(),
        None => GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(target.goal_id)
            .await?
            .filter(|row| Some(row.tenant_id) == stored_id(&caller.tenant_id))
            .ok_or(GoalError::NotFound)?
            .space_id
            .to_string(),
    };
    write.handle().check_live_tenant(&caller.tenant_id).await?;
    let (observed, _) = tenant_space(write.transaction(), caller, &space).await?;
    let space_id = observed.id.to_string();
    // Lock member rows in `id` order before reading either sponsor or agent role.
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space_id)
        .await?;
    let mut authorized =
        check_space_membership(write.access(), caller, &space_id, READ_ROLES, false).await?;
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(authorized.space.id, target.goal_id)
        .await?
        .ok_or(GoalError::NotFound)?;
    authorized.space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    Ok((authorized, row))
}

pub(super) async fn find_waiting(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (kind, reference): (&str, Option<&str>),
) -> Result<space_person_request::Model, GoalError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let reference = match reference {
        Some(reference) => reference.to_owned(),
        None => {
            let rows: Vec<_> = repo
                .waiting_on_goal(
                    goal.id,
                    require_stored_id(caller.person_id())?,
                    super::health::now(write)?,
                )
                .await?
                .into_iter()
                .filter(|row| row.kind == kind)
                .collect();
            if rows.len() != 1 {
                return Err(super::input::invalid(
                    "request",
                    message!(
                        messages,
                        "goal-block-select-request",
                        requests = MessageValue::List(
                            rows.iter()
                                .filter_map(|row| row.number)
                                .map(|number| MessageValue::Text(crate::domain::key::format_key(
                                    crate::domain::key::KeyKind::Request,
                                    number
                                )))
                                .collect()
                        )
                    ),
                ));
            }
            rows[0].id.to_string()
        }
    };
    let mut row = repo
        .locked(
            &goal.space_id.to_string(),
            crate::domain::key::ItemRef::parse(crate::domain::key::KeyKind::Request, &reference),
        )
        .await?
        .filter(|row| row.kind == kind && row.goal_id == Some(goal.id))
        .ok_or(GoalError::NotFound)?;
    let now = super::health::now(write)?;
    crate::domain::request_decide::settle_or_take_back(
        write,
        &mut row,
        now,
        crate::domain::request_decide::HoldAction::Keep,
    )
    .await
    .map_err(goal_relay_error)?;
    Ok(row)
}

pub(in crate::domain) async fn reopen(
    write: &mut Write<'_>,
    mut row: space_person_request::Model,
    actor: Uuid,
) -> Result<space_person_request::Model, crate::PersonRequestError> {
    if row.kind == "achievement" {
        return super::not_me::reopen_achievement(write, row, actor).await;
    }
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(
            &row.goal_id
                .ok_or(crate::PersonRequestError::NotFound)?
                .to_string(),
        )
        .await?
        .ok_or(crate::PersonRequestError::NotFound)?;
    if goal.state != "active" {
        return Ok(row);
    }
    let id = row.id;
    let on = row.decided_by.ok_or(crate::PersonRequestError::NotFound)?;
    crate::domain::request_not_me::apply_due_void(&mut row, on);
    let row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?;
    tell_pursuer(write, &goal, id, &actor.to_string())
        .await
        .map_err(anyhow::Error::from)?;
    Ok(row)
}

pub(super) async fn tell_pursuer(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
    request: Uuid,
    actor: &str,
) -> Result<(), GoalError> {
    if let Some(pursuit) = super::pursuit::latest_row(write, goal.id)
        .await?
        .filter(|row| row.ended_at.is_none())
    {
        let arrival = NewArrival::goal_answered(
            (goal.space_id, pursuit.agent_id),
            (pursuit.id, request),
            require_stored_id(actor)?,
            stored_time(write.now_millis()?)?,
        );
        write.queue_arrival(goal.tenant_id, arrival);
    }
    Ok(())
}

pub(super) async fn close_for_ended_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    let rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_on_goal(goal.id, super::health::now(write)?)
        .await?;
    for mut row in rows.into_iter().filter(|row| row.kind == "blocked_goal") {
        row.status = "withdrawn".into();
        row.waits_on = None;
        let reason = crate::StoredReason::coded(
            "request_withdrawn.goal_ended",
            message!(
                messages,
                "goal-block-ended",
                goal = MessageValue::Text(super::change::goal_key(goal)),
                state = MessageValue::Text(goal.state.clone())
            ),
        );
        crate::StoredReason::set_request(&reason, &mut row);
        row.decided_at = Some(stored_time(write.now_millis()?)?);
        confirmation::save(write, caller, &row, crate::REQUEST_WITHDRAWN).await?;
    }
    Ok(())
}

/// Loads all open blocks in one batch, including a held Not me that has become due.
pub(super) async fn rest_until(
    tx: &sea_orm::DatabaseTransaction,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<std::collections::HashMap<Uuid, DateTime<Utc>>, sea_orm::DbErr> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_blocks(goals, now)
        .await?;
    let mut rest = std::collections::HashMap::<Uuid, DateTime<Utc>>::new();
    for (goal, created, cadence) in rows {
        let at = jiff::Timestamp::from_millisecond(created.timestamp_millis())
            .map_err(|e| sea_orm::DbErr::Custom(e.to_string()))?
            .to_zoned_datetime(jiff::tz::TimeZone::UTC);
        let date = super::periods::due_date(at.date(), &cadence, i32::from(at.day()))
            .map_err(|e| sea_orm::DbErr::Custom(e.to_string()))?;
        let days = (date - at.date()).get_days();
        let until = created.with_timezone(&Utc) + chrono::Duration::days(days);
        if until > now {
            rest.entry(goal)
                .and_modify(|at| *at = (*at).max(until))
                .or_insert(until);
        }
    }
    Ok(rest)
}

pub(super) async fn waiting(
    tx: &sea_orm::DatabaseTransaction,
    tenant: &str,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<std::collections::HashMap<Uuid, Vec<super::GoalWaiting>>, GoalError> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_for_goals(goals, now)
        .await?;
    let ids = rows
        .iter()
        .filter_map(|row| row.waits_on.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let names = crate::domain::people::people_with_former(tx, tenant, &ids).await?;
    let mut waits = std::collections::HashMap::<Uuid, Vec<super::GoalWaiting>>::new();
    for row in rows {
        let goal = row.goal_id.ok_or(GoalError::NotFound)?;
        let on = row.waits_on.ok_or(GoalError::NotFound)?;
        waits.entry(goal).or_default().push(super::GoalWaiting {
            request: super::GoalRequest {
                id: row.id,
                key: row
                    .number
                    .map(|number| {
                        crate::domain::key::format_key(crate::domain::key::KeyKind::Request, number)
                    })
                    .unwrap_or_default(),
            },
            kind: row.kind.clone(),
            waits_on: super::words::person(&names, on)?,
            since: super::words::api_time(row.created_at),
            needs: (row.kind == "blocked_goal").then_some(row.prompt.unwrap_or_default()),
        });
    }
    Ok(waits)
}

pub(super) fn word_blocks(
    health: &mut super::GoalHealth,
    waiting: &[super::GoalWaiting],
    now: DateTime<Utc>,
) {
    let words = waiting
        .iter()
        .filter(|row| row.kind == "blocked_goal")
        .map(|row| {
            format!(
                "Waiting on {}: '{}' · {} d",
                row.waits_on.name,
                row.needs.as_deref().unwrap_or_default(),
                (now - row.since.0).num_days().max(0)
            )
        })
        .collect::<Vec<_>>();
    let first = usize::from(health.health == Some(super::GoalHealthValue::BlockedGoal));
    if first == 1
        && let Some(words) = words.first()
    {
        health.reason = words.clone();
    }
    health
        .fired
        .retain(|rule| rule.health != super::GoalHealthValue::BlockedGoal);
    health.fired.extend(
        words
            .into_iter()
            .skip(first)
            .map(|reason| super::GoalHealthReason {
                health: super::GoalHealthValue::BlockedGoal,
                reason,
            }),
    );
}
