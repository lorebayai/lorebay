use std::collections::{HashMap, HashSet};
use std::iter::once;

use lorebay_http::ApiTime;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{ConnectionTrait, prelude::DateTimeWithTimeZone};
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use super::check_state::Board;
use super::*;
use crate::StoredReason;
use crate::domain::agent_departure::bounded_reason_name;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::people::people_with_former;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::stored::require_stored_id;
use crate::entity::{
    space_goal as goal, space_goal_check as check, space_goal_finding as finding,
    space_goal_term_check as term_check, space_goal_terms as terms, space_task,
};
use crate::{Caller, Write};

/// Each person's name, and whether they have left the tenant.
pub(super) type Names = HashMap<String, (String, bool)>;

pub(super) fn name_ids<'a>(
    (rows, findings): (&[goal::Model], impl Iterator<Item = &'a finding::Model>),
    terms: &[terms::Model],
    checks: &[term_check::Model],
) -> Vec<String> {
    let mut ids: HashSet<_> = findings
        .flat_map(|finding| {
            once(finding.person_id.to_string())
                .chain(finding.evidence_token_person_id.map(|id| id.to_string()))
        })
        .collect();
    for row in rows {
        ids.insert(row.owner_person_id.to_string());
        ids.extend(row.not_yet_by.map(|id| id.to_string()));
        ids.extend(row.passed_from_person_id.map(|id| id.to_string()));
        ids.extend(row.finished_by_person_id.map(|id| id.to_string()));
    }
    for row in terms {
        ids.insert(row.made_by_person_id.to_string());
        collect_text_ids(&row.outcome, &mut ids);
        for value in [&row.constraints, &row.budget_words].into_iter().flatten() {
            collect_text_ids(value, &mut ids);
        }
        collect_text_ids(&row.gates, &mut ids);
    }
    for check in checks {
        ids.extend(check.decider_person_id.map(|id| id.to_string()));
        collect_text_ids(&check.wording, &mut ids);
        if let Some(value) = &check.evidence_needed {
            collect_text_ids(value, &mut ids);
        }
    }
    ids.into_iter().collect()
}

pub(super) async fn names<'a, C: ConnectionTrait>(
    tx: &C,
    tenant: &str,
    (rows, findings): (&[goal::Model], impl Iterator<Item = &'a finding::Model>),
    terms: &[terms::Model],
    checks: &[term_check::Model],
) -> Result<Names, GoalError> {
    let ids = name_ids((rows, findings), terms, checks);
    Ok(people_with_former(tx, tenant, &ids).await?)
}

pub(in crate::domain) fn collect_text_ids(value: &Value, ids: &mut HashSet<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_text_ids(value, ids);
            }
        }
        Value::Object(object) => {
            for (key, value) in object {
                if matches!(key.as_str(), "by" | "person_id")
                    && let Some(id) = value.as_str()
                {
                    ids.insert(id.into());
                }
                collect_text_ids(value, ids);
            }
        }
        _ => {}
    }
}

pub(super) fn person(names: &Names, id: Uuid) -> Result<PersonRef, GoalError> {
    let (name, former) = names
        .get(&id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing goal person"))?;
    Ok(PersonRef { id, name, former })
}

pub(super) fn enum_value<T: DeserializeOwned>(value: &str) -> Result<T, GoalError> {
    serde_json::from_value(Value::String(value.into()))
        .map_err(|error| anyhow::Error::from(error).into())
}

pub(super) fn health(
    row: &goal::Model,
    pursued: bool,
    // What the goal reads as in place of a rule's reason: its wait, or how it ended.
    instead: Option<String>,
    read: &super::health_reads::HealthRead,
) -> Result<GoalHealth, GoalError> {
    let rules: Vec<super::health::HealthRule> = row
        .health_rules
        .as_ref()
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default();
    let reason_for = |rule: &super::health::HealthRule| read.reason(rule);
    let reason_index = read.reason_index(&rules, row);
    let listed = if instead.is_none() {
        reason_index
    } else {
        None
    };
    let reason = if let Some(instead) = instead {
        instead
    } else if row.state == "dropped" {
        dropped(row)
    } else if row.state == "declined" {
        message!(
            messages,
            "goal-health-ended",
            state = MessageValue::Text("declined".into())
        )
        .english()
    } else {
        reason_index.and_then(|index| rules.get(index)).map_or_else(
            || {
                if pursued {
                    "New".into()
                } else {
                    "New · no agent yet".into()
                }
            },
            reason_for,
        )
    };
    Ok(GoalHealth {
        health: health_value(row)?,
        reason,
        stated: None,
        fired: rules
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != listed)
            .map(|(_, rule)| rule)
            .map(|rule| GoalHealthReason {
                health: rule.health(),
                reason: reason_for(rule),
            })
            .collect(),
        history: Vec::new(),
    })
}

pub(super) fn finished(
    row: &goal::Model,
    names: &Names,
    released_agent: Option<GoalAgent>,
) -> Result<Option<GoalFinished>, GoalError> {
    match (row.finished_at, row.finished_by_person_id) {
        (Some(at), Some(by)) => {
            let by = person(names, by)?;
            let words = if row.state == "achieved" {
                format!(
                    "Reached {} · confirmed by {}",
                    format_month_day(at),
                    by.name
                )
            } else {
                dropped(row)
            };
            Ok(Some(GoalFinished {
                at: api_time(at),
                by,
                reason: row.drop_reason.clone(),
                released_agent: (row.state == "achieved")
                    .then_some(released_agent)
                    .flatten(),
                words,
            }))
        }
        _ => Ok(None),
    }
}

fn health_value(row: &goal::Model) -> Result<Option<GoalHealthValue>, GoalError> {
    if row.state == "proposed" {
        return Ok(Some(GoalHealthValue::Proposed));
    }
    row.health.as_deref().map(enum_value).transpose()
}

fn dropped(row: &goal::Model) -> String {
    format!(
        "Dropped: '{}'",
        row.drop_reason.as_deref().unwrap_or_default()
    )
}

pub(super) fn text(value: &Value, names: &Names) -> Result<GoalText, GoalError> {
    let parts = value
        .get("parts")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Invalid goal text"))?;
    let parts = parts
        .iter()
        .map(|part| {
            if let Some(inferred) = part.get("inferred").and_then(Value::as_str) {
                return Ok(GoalTextPart::Inferred {
                    inferred: inferred.into(),
                });
            }
            let quoted = part
                .get("quoted")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Missing quoted words"))?;
            let by = part
                .get("by")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Missing quoted author"))?;
            Ok(GoalTextPart::Quoted {
                quoted: quoted.into(),
                by: person(names, Uuid::parse_str(by).map_err(anyhow::Error::from)?)?,
            })
        })
        .collect::<Result<_, GoalError>>()?;
    Ok(GoalText { parts })
}

pub(super) fn budget(row: &terms::Model, names: &Names) -> Result<Option<GoalBudget>, GoalError> {
    Ok(
        match (row.budget_amount, &row.budget_unit, &row.budget_words) {
            (Some(amount), Some(unit), Some(words)) => Some(GoalBudget {
                amount,
                unit: unit.clone(),
                words: text(words, names)?,
            }),
            (None, None, None) => None,
            _ => return Err(anyhow::anyhow!("Incomplete stored goal budget").into()),
        },
    )
}

pub(super) fn checks(
    identities: &[check::Model],
    rows: &[term_check::Model],
    names: &Names,
    board: &Board,
) -> Result<Vec<GoalCheck>, GoalError> {
    let numbers: HashMap<_, _> = identities.iter().map(|row| (row.id, row.number)).collect();
    rows.iter()
        .map(|row| {
            let number = numbers
                .get(&row.check_id)
                .ok_or_else(|| anyhow::anyhow!("Missing goal check identity"))?;
            let mut check = GoalCheck {
                id: row.check_id,
                key: format_key(KeyKind::Check, *number),
                wording: text(&row.wording, names)?,
                wording_version: row.wording_version,
                evidence_needed: row
                    .evidence_needed
                    .as_ref()
                    .map(|value| text(value, names))
                    .transpose()?,
                kind: enum_value(&row.kind)?,
                target: target(row)?,
                decider: None,
                state: String::new(),
                state_line: String::new(),
                state_finding: None,
                reset: None,
                findings: Vec::new(),
            };
            board.fill(&mut check, row, names)?;
            Ok(check)
        })
        .collect()
}

pub(in crate::domain) fn target(row: &term_check::Model) -> Result<Option<GoalTarget>, GoalError> {
    if row.kind != "target" {
        return Ok(None);
    }
    match (
        &row.target_name,
        &row.target_unit,
        &row.target_direction,
        row.target_baseline,
        row.target_value,
    ) {
        (Some(name), Some(unit), Some(direction), Some(baseline), Some(target)) => {
            Ok(Some(GoalTarget {
                name: name.clone(),
                unit: unit.clone(),
                direction: enum_value(direction)?,
                baseline,
                target,
            }))
        }
        _ => Err(anyhow::anyhow!("Missing goal target fields").into()),
    }
}

pub(super) fn gate_people(row: &terms::Model) -> Result<Vec<Uuid>, GoalError> {
    row.gates
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Invalid goal gates"))?
        .iter()
        .map(|gate| {
            serde_json::from_value(gate["person_id"].clone())
                .map_err(|error| anyhow::Error::from(error).into())
        })
        .collect()
}

pub(super) fn terms(
    row: &terms::Model,
    checks: Vec<GoalCheck>,
    names: &Names,
    board: &Board,
) -> Result<GoalTerms, GoalError> {
    let gates = row
        .gates
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Invalid goal gates"))?
        .iter()
        .zip(gate_people(row)?)
        .map(|(gate, person_id)| {
            let id = serde_json::from_value(gate["id"].clone()).map_err(anyhow::Error::from)?;
            Ok(GoalGate {
                approvals: Vec::new(),
                approvals_more: 0,
                id,
                wording: text(&gate["wording"], names)?,
                person: person(names, person_id)?,
                in_place: board.in_place(person_id, names)?,
            })
        })
        .collect::<Result<_, GoalError>>()?;
    let author = person(names, row.made_by_person_id)?;
    Ok(GoalTerms {
        version: row.version,
        outcome: text(&row.outcome, names)?,
        constraints: row
            .constraints
            .as_ref()
            .map(|value| text(value, names))
            .transpose()?,
        checks,
        deadline: row.deadline.clone(),
        period: row.period.clone(),
        cadence: row.cadence.clone(),
        budget: budget(row, names)?,
        gates,
        made: GoalMade {
            by: author.clone(),
            at: api_time(row.made_at),
            channel: row.made_channel.clone(),
            relayed: None,
            edited: row.edited.then(|| {
                lorebay_messages::message!(
                    messages,
                    "goal-edited-before-approving",
                    owner = lorebay_messages::Value::Text(author.name.clone())
                )
                .english()
            }),
            taken_back: None,
        },
    })
}

pub(super) fn passed_on(
    row: &goal::Model,
    names: &Names,
) -> Result<Option<GoalPassedOn>, GoalError> {
    let (Some(from), Some(cause), Some(at)) =
        (row.passed_from_person_id, &row.passed_cause, row.passed_at)
    else {
        return Ok(None);
    };
    let to = person(names, row.owner_person_id)?;
    let from = person(names, from)?;
    let reason = match cause.as_str() {
        "accepted" => format!("{} accepted", to.name),
        "acceptance_taken_back" => format!("{} took back the acceptance", from.name),
        "member_left" => format!("{} left the space", from.name),
        "member_removed" => format!("{} was removed from the space", from.name),
        "person_left" => format!("{} left the organization", from.name),
        "person_removed" => format!("{} was removed from the organization", from.name),
        _ => format!("{} became a Viewer", from.name),
    };
    let words = format!("passed to {} from {} · {reason}", to.name, from.name);
    Ok(Some(GoalPassedOn {
        to,
        from,
        cause: cause.clone(),
        at: api_time(at),
        words,
    }))
}

pub(in crate::domain) fn goal_dropped_reason(
    goal_key: &str,
    dropper: Option<&str>,
    reason_limit: usize,
) -> StoredReason {
    let goal = MessageValue::Text(goal_key.to_owned());
    match dropper {
        Some(name) => {
            let prefix = format!("not needed: {goal_key} was dropped by ");
            let limit = reason_limit.saturating_sub(prefix.chars().count());
            StoredReason::coded(
                "work_end.goal_dropped",
                message!(
                    messages,
                    "work-end-goal-dropped",
                    goal = goal,
                    name = MessageValue::Text(bounded_reason_name(name, limit))
                ),
            )
        }
        None => StoredReason::coded(
            "work_end.goal_dropped_by_former_member",
            message!(
                messages,
                "work-end-goal-dropped-by-former-member",
                goal = goal
            ),
        ),
    }
}

pub(in crate::domain) fn goal_achieved_reason(goal_key: &str) -> StoredReason {
    StoredReason::coded(
        "work_end.goal_achieved",
        message!(
            messages,
            "work-end-goal-achieved",
            goal = MessageValue::Text(goal_key.to_owned())
        ),
    )
}

pub(in crate::domain) fn goal_returned_reason(goal_key: &str) -> StoredReason {
    StoredReason::coded(
        "work_end.goal_returned_to_proposed",
        message!(
            messages,
            "work-end-goal-returned-to-proposed",
            goal = MessageValue::Text(goal_key.to_owned())
        ),
    )
}

pub(in crate::domain) fn plan_dropped_reason(agent: String) -> StoredReason {
    StoredReason::coded(
        "work_end.dropped_from_plan",
        message!(
            messages,
            "work-end-dropped-from-plan",
            agent = MessageValue::Text(agent)
        ),
    )
}

pub(super) fn queue_goal_task_notices(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &goal::Model,
    tasks: &[space_task::Model],
    version: Option<i64>,
) -> Result<(), GoalError> {
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let actor_person_id = Some(require_stored_id(caller.person_id())?);
    for task in tasks {
        if !matches!(task.state.as_str(), "working" | "waiting") {
            continue;
        }
        let Some(agent_id) = task.holder.or(task.agent_id) else {
            continue;
        };
        let target_session = task
            .holder
            .filter(|holder| Some(*holder) == Some(agent_id))
            .and(
                task.holding_sign_in_id
                    .zip(task.holding_session_key.clone()),
            );
        let arrival = match version {
            Some(goal_version) => NewArrival::goal_changed(
                (goal.space_id, agent_id),
                (task.id, goal.id, goal_version),
                actor_person_id,
                target_session,
                goal.updated_at,
            ),
            None => NewArrival::goal_ended(
                (ended_notice(goal), task.id, goal.id),
                (goal.space_id, agent_id),
                actor_person_id,
                target_session,
                goal.updated_at,
            ),
        };
        write.queue_arrival(tenant_id, arrival);
    }
    Ok(())
}

pub(super) fn api_time(time: DateTimeWithTimeZone) -> ApiTime {
    ApiTime(time.with_timezone(&chrono::Utc))
}

fn ended_notice(goal: &goal::Model) -> &'static str {
    if goal.state == "proposed" {
        "goal_returned"
    } else if goal.state == "achieved" {
        "goal_achieved"
    } else {
        "goal_dropped"
    }
}

pub(super) fn health_rule_reason(
    rule: super::health::HealthRule,
    context: &super::health_reads::ReasonContext<'_>,
    settings: &crate::TaskSettings,
) -> String {
    use super::health::HealthRule;
    let terms = context.terms;
    let goal = context.goal;
    let key = format_key(KeyKind::Goal, goal.number);
    let deadline = terms
        .deadline
        .as_deref()
        .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
    match rule {
        HealthRule::OverBudget => terms
            .budget_amount
            .zip(terms.budget_unit.as_deref())
            .map_or_else(String::new, |(budget, unit)| {
                let total = context
                    .inputs
                    .reports
                    .iter()
                    .filter(|r| r.goal_id == goal.id && r.unit_key == unit.to_lowercase())
                    .map(|r| r.amount)
                    .sum();
                super::spend_words::over_budget_words(total, budget, unit)
            }),
        HealthRule::SpendAhead => spend_ahead_reason(context),
        HealthRule::NoCheckPassed => message!(
            messages,
            "goal-health-no-check-passed",
            share = MessageValue::Count(i64::from(settings.goal_late_share))
        )
        .english(),
        HealthRule::FailedInRow { number } => message!(
            messages,
            "goal-health-failed-in-row",
            count = MessageValue::Count(
                i64::try_from(settings.goal_failures_in_row).unwrap_or(i64::MAX)
            ),
            check = MessageValue::Text(format_key(KeyKind::Check, number))
        )
        .english(),
        HealthRule::SilentPursuer => {
            let newest = context
                .pursuit
                .map_or(context.now, |p| context.inputs.newest(goal.id, p));
            message!(
                messages,
                "goal-health-silent-pursuer",
                agent = MessageValue::Text(context.agent.to_owned()),
                days = MessageValue::Count((context.now - newest).num_days())
            )
            .english()
        }
        HealthRule::QuestionWaiting { request } => question_reason(request, context),
        _ => rule.reason(deadline, context.now.date_naive(), &key),
    }
}

fn question_reason(request: Uuid, context: &super::health_reads::ReasonContext<'_>) -> String {
    let days = MessageValue::Count((context.inputs.wait(request).0 / 86_400_000.0).floor() as i64);
    if context.redacted {
        return message!(messages, "goal-health-question-shared", days = days).english();
    }
    let Some(row) = context.inputs.questions.iter().find(|r| r.id == request) else {
        return String::new();
    };
    let who = row
        .waits_on
        .and_then(|id| context.people.get(&id.to_string()))
        .map_or_else(String::new, |(name, _)| {
            message!(
                messages,
                "goal-health-question-waiter",
                person = MessageValue::Text(name.clone())
            )
            .english()
        });
    message!(
        messages,
        "goal-health-question-waiting",
        request = MessageValue::Text(row.number.map_or_else(
            || row.id.to_string(),
            |number| format_key(KeyKind::Request, number)
        )),
        days = days,
        waiter = MessageValue::Text(who)
    )
    .english()
}

fn spend_ahead_reason(context: &super::health_reads::ReasonContext<'_>) -> String {
    let goal = context.goal;
    let terms = context.terms;
    let period = context.inputs.periods.get(&goal.id);
    let start = period.map_or(goal.active_since.to_utc(), |c| c.current.starts_at.to_utc());
    let span = period
        .map(|c| c.current.due_at.to_utc() - start)
        .or_else(|| super::health_inputs::span(goal, terms));
    let share = span.map_or(0.0, |span| {
        (context.now - start).num_milliseconds() as f64 / span.num_milliseconds() as f64 * 100.0
    });
    let spent = terms.budget_unit.as_ref().map_or(0.0, |unit| {
        context
            .inputs
            .reports
            .iter()
            .filter(|r| r.goal_id == goal.id && r.unit_key == unit.to_lowercase())
            .map(|r| r.amount)
            .sum::<f64>()
    }) / terms.budget_amount.unwrap_or(1.0)
        * 100.0;
    message!(
        messages,
        "goal-health-spend-ahead",
        spent = MessageValue::Text(spent.round().to_string()),
        time = MessageValue::Text(share.round().to_string())
    )
    .english()
}
