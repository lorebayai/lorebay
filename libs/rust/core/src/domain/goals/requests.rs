use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_messages::{TimeStyle, Value as MessageValue, message};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel};
use uuid::Uuid;

use super::{
    GoalError, GoalHealth, GoalHealthReason, GoalHealthValue, GoalRequest, GoalWaiting,
    confirmation,
};
use crate::domain::key::{ItemRef, KeyKind, format_key};
use crate::domain::people::people_with_former;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_ask::request_check_id;
use crate::domain::request_not_me::apply_due_void;
use crate::domain::request_reads::waiting_notice_parts;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_goal, space_goal_terms, space_person_request};
use crate::repository::{GoalRepository, OpenGoalBlock, PersonRequestRepository};
use crate::{
    Caller, PersonRequestError, PersonRequestStatus, RequestRead, ServerWordsInput, StoredReason,
    Write, WriteOperation, messages,
};

pub(super) fn first_pending(
    mut rows: Vec<space_person_request::Model>,
) -> Option<space_person_request::Model> {
    if let Some(pos) = rows.iter().position(|row| row.status == "pending") {
        return Some(rows.swap_remove(pos));
    }
    rows.into_iter().next()
}

pub(super) async fn find_waiting(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (kind, reference): (&str, Option<&str>),
) -> Result<space_person_request::Model, GoalError> {
    let reference = match reference {
        Some(reference) => reference.to_owned(),
        None => waiting_id(write, caller, goal, kind).await?,
    };
    let row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            &goal.space_id.to_string(),
            ItemRef::parse(KeyKind::Request, &reference),
        )
        .await?
        .filter(|row| row.kind == kind && row.goal_id == Some(goal.id))
        .ok_or(GoalError::NotFound)?;
    Ok(row)
}

async fn waiting_id(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    kind: &str,
) -> Result<String, GoalError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let now = super::health::now(write)?;
    let reopened = super::reopened_gates(
        write.transaction(),
        super::GateScope::Goals(&[goal.id]),
        now,
    )
    .await?;
    let mut rows: Vec<_> = repo
        .waiting_on_goal(
            goal.id,
            require_stored_id(caller.person_id())?,
            now,
            &reopened,
        )
        .await?
        .into_iter()
        .filter(|row| row.kind == kind)
        .collect();
    if kind == "ownership" && rows.iter().any(|row| row.status == "pending") {
        rows.retain(|row| row.status == "pending");
    }
    if rows.is_empty() {
        let open = repo
            .open_on_goal(goal.id, now, &reopened)
            .await?
            .into_iter()
            .filter(|row| row.kind == kind)
            .collect();
        let other = first_pending(open).ok_or(GoalError::NotFound)?;
        super::block::require_decider(write, caller, &other).await?;
        return Err(GoalError::NotFound);
    }
    if rows.len() != 1 {
        return Err(super::input::invalid(
            "request",
            message!(
                messages,
                "goal-block-select-request",
                requests = MessageValue::List(
                    rows.iter()
                        .filter_map(|row| row.number)
                        .map(|number| MessageValue::Text(format_key(KeyKind::Request, number)))
                        .collect()
                )
            ),
        ));
    }
    Ok(rows[0].id.to_string())
}

pub(in crate::domain) async fn reopen(
    write: &mut Write<'_>,
    mut row: space_person_request::Model,
    actor: Uuid,
) -> Result<space_person_request::Model, PersonRequestError> {
    if row.kind == "ownership" {
        return super::offer::reopen_offer(write, row, actor).await;
    }
    if row.kind == "achievement" {
        return super::not_me::reopen_achievement(write, row, actor).await;
    }
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.goal_id.ok_or(PersonRequestError::NotFound)?.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if goal.state != "active" {
        return Ok(row);
    }
    let id = row.id;
    let on = row.decided_by.ok_or(PersonRequestError::NotFound)?;
    apply_due_void(&mut row, on);
    let row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?;
    super::pursuit::refresh_goals(write, &[goal.id]).await?;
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
        let notice = if write.current_operation() == Some(WriteOperation::AckGoal) {
            NewArrival::goal_acknowledged
        } else {
            NewArrival::goal_answered
        };
        let arrival = notice(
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
    let now = super::health::now(write)?;
    let reopened = super::reopened_gates(
        write.transaction(),
        super::GateScope::Goals(&[goal.id]),
        now,
    )
    .await?;
    let rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_on_goal(goal.id, now, &reopened)
        .await?;
    for mut row in rows
        .into_iter()
        .filter(|row| matches!(row.kind.as_str(), "blocked_goal" | "ownership"))
    {
        row.status = "withdrawn".into();
        row.waits_on = None;
        let reason = StoredReason::coded(
            "request_withdrawn.goal_ended",
            message!(
                messages,
                "request-withdrawn-goal-ended",
                goal = MessageValue::Text(super::change::goal_key(goal)),
                state = MessageValue::Text(goal.state.clone())
            ),
        );
        StoredReason::set_request(&reason, &mut row);
        row.decided_at = Some(stored_time(write.now_millis()?)?);
        confirmation::save(write, caller, &row, crate::REQUEST_WITHDRAWN).await?;
    }
    Ok(())
}

/// Loads all open blocks in one batch, including a held Not me that has become due.
pub(super) async fn rest_until(
    tx: &DatabaseTransaction,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, DateTime<Utc>>, DbErr> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_blocks(goals, now)
        .await?;
    block_rest_until(&rows)
}

pub(super) fn block_rest_until(
    rows: &[OpenGoalBlock],
) -> Result<HashMap<Uuid, DateTime<Utc>>, DbErr> {
    rest_deadlines(
        rows.iter()
            .filter(|row| row.acknowledged_for.is_none())
            .map(|row| (row.goal_id, row.created_at, row.cadence.clone())),
    )
}

/// Loads blocks open at a past time `at` using `terms` for each goal's cadence.
pub(super) async fn rest_until_at(
    tx: &DatabaseTransaction,
    terms: &HashMap<Uuid, space_goal_terms::Model>,
    goals: &[Uuid],
    at: DateTime<Utc>,
) -> Result<HashMap<Uuid, DateTime<Utc>>, DbErr> {
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_blocks_at(goals, at)
        .await?;
    rest_deadlines(rows.into_iter().filter_map(|row| {
        let goal = row.goal_id?;
        let cadence = terms.get(&goal)?.cadence.clone();
        Some((goal, row.created_at, cadence))
    }))
}

fn rest_deadlines(
    rows: impl IntoIterator<Item = (Uuid, chrono::DateTime<chrono::FixedOffset>, String)>,
) -> Result<HashMap<Uuid, DateTime<Utc>>, DbErr> {
    let mut rest = HashMap::<Uuid, DateTime<Utc>>::new();
    for (goal, created, cadence) in rows {
        let at = jiff::Timestamp::from_millisecond(created.timestamp_millis())
            .map_err(|e| DbErr::Custom(e.to_string()))?
            .to_zoned_datetime(TimeZone::UTC);
        let date = super::periods::due_date(at.date(), &cadence, i32::from(at.day()))
            .map_err(|e| DbErr::Custom(e.to_string()))?;
        let days = (date - at.date()).get_days();
        let until = created.with_timezone(&Utc) + chrono::Duration::days(i64::from(days));
        rest.entry(goal)
            .and_modify(|at| *at = (*at).max(until))
            .or_insert(until);
    }
    Ok(rest)
}

pub(super) fn block_waiting_words(person: String, needs: String, days: i64) -> String {
    message!(
        messages,
        "goal-block-waiting",
        person = MessageValue::Text(person),
        needs = MessageValue::Text(needs),
        days = MessageValue::Count(days)
    )
    .english()
}

pub(super) async fn block_reason_at(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    at: DateTime<Utc>,
) -> Result<String, GoalError> {
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let block = repo
        .open_blocks_at(&[row.id], at)
        .await?
        .into_iter()
        .next()
        .ok_or(GoalError::NotFound)?;
    let on = match block.waits_on {
        Some(id) => Some(id),
        None if block.status == "resolved" => block.decided_by,
        None if block.status == "withdrawn" => repo.withdrawn_waiter(&block).await?,
        None => None,
    };
    let person = match on {
        Some(id) => {
            let names =
                people_with_former(tx, &row.tenant_id.to_string(), &[id.to_string()]).await?;
            super::words::person(&names, id)?.name
        }
        None => String::new(),
    };
    Ok(block_waiting_words(
        person,
        block.prompt.unwrap_or_default(),
        (at - block.created_at.with_timezone(&Utc))
            .num_days()
            .max(0),
    ))
}

pub(super) async fn open_rows(
    tx: &DatabaseTransaction,
    tenant: &str,
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
) -> Result<
    (
        HashMap<Uuid, Vec<space_person_request::Model>>,
        super::words::Names,
    ),
    GoalError,
> {
    let ids = goals.iter().map(|row| row.id).collect::<Vec<_>>();
    let reopened = super::reopened_gates(tx, super::GateScope::Goals(&ids), now).await?;
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_for_goals(&ids, now, &reopened)
        .await?;
    let ids = rows
        .iter()
        .filter_map(|row| row.waits_on.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let names = people_with_former(tx, tenant, &ids).await?;
    let mut by_goal = HashMap::<Uuid, Vec<space_person_request::Model>>::new();
    for row in rows {
        let goal = row.goal_id.ok_or(GoalError::NotFound)?;
        by_goal.entry(goal).or_default().push(row);
    }
    Ok((by_goal, names))
}

pub(super) fn is_check_linked_wait(row: &space_person_request::Model) -> bool {
    request_check_id(row).is_some()
}

fn is_goal_block_wait(row: &space_person_request::Model) -> bool {
    (row.from_task_id.is_none() && matches!(row.kind.as_str(), "blocked_goal" | "ownership"))
        || is_check_linked_wait(row)
}

pub(super) async fn waiting(
    tx: &DatabaseTransaction,
    tenant: &str,
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, Vec<GoalWaiting>>, GoalError> {
    let (by_goal, names) = open_rows(tx, tenant, goals, now).await?;
    let rows = by_goal
        .into_values()
        .flatten()
        .filter(is_goal_block_wait)
        .collect();
    waiting_from_rows(rows, &names)
}

pub(super) fn waiting_from_rows(
    rows: Vec<space_person_request::Model>,
    names: &super::words::Names,
) -> Result<HashMap<Uuid, Vec<GoalWaiting>>, GoalError> {
    let mut waits = HashMap::<Uuid, Vec<GoalWaiting>>::new();
    for row in rows {
        let goal = row.goal_id.ok_or(GoalError::NotFound)?;
        waits
            .entry(goal)
            .or_default()
            .push(waiting_row(row, names)?);
    }
    Ok(waits)
}

pub(super) async fn add_blocks(
    (tx, state, caller): (&DatabaseTransaction, &crate::LibraryState, &Caller),
    row: &space_goal::Model,
    (waits, health, words, slug): (
        &mut Vec<RequestRead<GoalWaiting>>,
        &mut GoalHealth,
        Option<&ServerWordsInput>,
        &str,
    ),
) -> Result<(), GoalError> {
    let open = waiting(tx, &caller.tenant_id, from_ref(row), state.read_time())
        .await?
        .remove(&row.id)
        .unwrap_or_default();
    apply_blocks(open, state.read_time(), (waits, health, words, slug));
    Ok(())
}

pub(super) fn add_blocks_cached(
    cache: &super::cache::GoalCache,
    row: &space_goal::Model,
    (waits, health, words, slug): (
        &mut Vec<RequestRead<GoalWaiting>>,
        &mut GoalHealth,
        Option<&ServerWordsInput>,
        &str,
    ),
) -> Result<(), GoalError> {
    let rows: Vec<_> = cache
        .effective_requests
        .iter()
        .filter(|r| r.goal_id == Some(row.id) && r.status == "pending" && is_goal_block_wait(r))
        .cloned()
        .collect();
    let open = waiting_from_rows(rows, &cache.people)?
        .remove(&row.id)
        .unwrap_or_default();
    apply_blocks(open, cache.read_time, (waits, health, words, slug));
    Ok(())
}

fn apply_blocks(
    open: Vec<GoalWaiting>,
    read_time: DateTime<Utc>,
    (waits, health, words, slug): (
        &mut Vec<RequestRead<GoalWaiting>>,
        &mut GoalHealth,
        Option<&ServerWordsInput>,
        &str,
    ),
) {
    *health = word_blocks(health.clone(), &open, read_time, (words, Some(slug)));
    let seen: HashSet<Uuid> = waits
        .iter()
        .filter_map(|wait| wait.full().map(|full| full.request.id))
        .collect();
    waits.extend(
        open.into_iter()
            .filter(|wait| {
                (matches!(wait.kind.as_str(), "blocked_goal" | "ownership")
                    || wait.check_id.is_some())
                    && !seen.contains(&wait.request.id)
            })
            .map(RequestRead::Full),
    );
}

pub(super) fn word_blocks(
    mut health: GoalHealth,
    waiting: &[GoalWaiting],
    now: DateTime<Utc>,
    presentation: (Option<&ServerWordsInput>, Option<&str>),
) -> GoalHealth {
    if presentation.0.is_some() {
        for period in &mut health.history {
            if period.health == Some(GoalHealthValue::BlockedGoal) {
                period.reason.clear();
            }
        }
    }
    let words = waiting
        .iter()
        .filter(|row| row.kind == "blocked_goal")
        .map(|row| {
            if let Some(words) = presentation.0 {
                return waiting_notice_parts(
                    (&row.request.id.to_string(), presentation.1),
                    words,
                    PersonRequestStatus::Pending,
                )
                .0;
            }
            block_waiting_words(
                row.waits_on.name.clone(),
                row.needs.clone().unwrap_or_default(),
                (now - row.since.0).num_days().max(0),
            )
        })
        .collect::<Vec<_>>();
    let first = usize::from(health.health == Some(GoalHealthValue::BlockedGoal));
    if first == 1
        && let Some(words) = words.first()
    {
        health.reason = words.clone();
    }
    health
        .fired
        .retain(|rule| rule.health != GoalHealthValue::BlockedGoal);
    health.fired.extend(
        words
            .into_iter()
            .skip(first)
            .map(|reason| GoalHealthReason {
                health: GoalHealthValue::BlockedGoal,
                reason,
            }),
    );
    health
}

pub(super) fn waiting_row(
    row: space_person_request::Model,
    names: &super::words::Names,
) -> Result<GoalWaiting, GoalError> {
    let on = row.waits_on.ok_or(GoalError::NotFound)?;
    let check_id = request_check_id(&row);
    Ok(GoalWaiting {
        request: GoalRequest {
            id: row.id,
            key: row
                .number
                .map(|number| format_key(KeyKind::Request, number))
                .unwrap_or_default(),
        },
        kind: row.kind.clone(),
        waits_on: super::words::person(names, on)?,
        since: super::words::api_time(row.created_at),
        needs: (row.kind == "blocked_goal").then_some(row.prompt.unwrap_or_default()),
        check_id,
        seen: row.acknowledged_for.map(|at| {
            message!(
                messages,
                "goal-block-seen",
                by = MessageValue::Time {
                    at: at.to_utc(),
                    zone: None,
                    style: TimeStyle::DateClock
                }
            )
            .english()
        }),
    })
}
