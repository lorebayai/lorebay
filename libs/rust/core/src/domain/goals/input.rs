use chrono::NaiveDate;
use lorebay_messages::{Message, Value, message};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::{
    DeciderRefusal, GoalChanges, GoalCheckKind, GoalError, NewGoal, NewGoalBudget, NewGoalCheck,
};
use crate::domain::space_access::{AuthorizedSpace, SpaceRole};
use crate::domain::stored::stored_id;
use crate::domain::task_result_sections::validate_nonempty_no_nul;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{
    Caller, TITLE_MAX_CHARACTERS, TextSanitizer, active_person_by_username, messages, read_role,
};

pub(super) const TEXT_LIMIT: usize = 2_000;
pub(super) const UNIT_LIMIT: usize = 32;

pub(super) fn invalid(field: impl Into<String>, detail: impl Into<Message>) -> GoalError {
    GoalError::Validation {
        field: field.into(),
        detail: detail.into(),
    }
}

pub(super) fn validate(input: &mut NewGoal, today: NaiveDate) -> Result<(), GoalError> {
    clean(&mut input.title, "title", TITLE_MAX_CHARACTERS)?;
    clean(&mut input.outcome, "outcome", TEXT_LIMIT)?;
    optional(&mut input.constraints, "constraints")?;
    validate_due(&input.due, today)?;
    if input.checks.is_empty() {
        return Err(invalid(
            "checks",
            message!(messages, "core-validation-failed-goal-check-required"),
        ));
    }
    validate_cadence(input.cadence.as_deref())?;
    for (index, check) in input.checks.iter_mut().enumerate() {
        validate_check(check, index + 1)?;
    }
    validate_budget(&mut input.budget)?;
    for gate in &mut input.gates {
        clean(&mut gate.wording, "gates.wording", TEXT_LIMIT)?;
    }
    Ok(())
}

pub(super) fn clean(text: &mut String, field: &'static str, limit: usize) -> Result<(), GoalError> {
    validate_nonempty_no_nul(text, field).map_err(|e| invalid(field, e.message()))?;
    TextSanitizer::new().clean(text, field);
    validate_nonempty_no_nul(text, field).map_err(|e| invalid(field, e.message()))?;
    let count = text.chars().count();
    if count > limit {
        return Err(invalid(
            field,
            message!(
                messages,
                "core-validation-failed-goal-too-long",
                field = Value::Text(field.to_owned()),
                count = Value::Count(i64::try_from(count).unwrap_or(i64::MAX)),
                limit = Value::Count(i64::try_from(limit).unwrap_or(i64::MAX))
            ),
        ));
    }
    Ok(())
}

pub(super) fn optional(text: &mut Option<String>, field: &'static str) -> Result<(), GoalError> {
    if text.as_ref().is_some_and(|s| s.trim().is_empty()) {
        *text = None;
    }
    if let Some(text) = text {
        clean(text, field, TEXT_LIMIT)?;
    }
    Ok(())
}

pub(super) fn validate_check(check: &mut NewGoalCheck, number: usize) -> Result<(), GoalError> {
    let kind = check.kind.unwrap_or(GoalCheckKind::PassFail);
    if kind == GoalCheckKind::Target {
        validate_target(check, number)?;
    } else if check.target.is_some() {
        return Err(invalid(
            "checks.target",
            message!(messages, "core-validation-failed-goal-target-only"),
        ));
    }
    if kind != GoalCheckKind::Judgment && check.decider.is_some() {
        return Err(invalid(
            "checks.decider",
            message!(
                messages,
                "core-validation-failed-goal-decider-judgment-only"
            ),
        ));
    }
    clean(
        check.wording.as_mut().ok_or_else(|| {
            invalid(
                "checks.wording",
                message!(messages, "core-validation-failed-goal-check-words"),
            )
        })?,
        "checks.wording",
        TEXT_LIMIT,
    )?;
    optional(&mut check.evidence_needed, "checks.evidence_needed")
}

pub(super) async fn deciding_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    reference: Option<&str>,
) -> Result<Uuid, GoalError> {
    let reference = reference.unwrap_or(caller.person_id());
    let id = if let Some(id) = stored_id(reference) {
        if MemberRepository::builder()
            .connection(tx)
            .build()
            .by_agent(space.space.id, id)
            .await?
            .is_some()
        {
            return Err(GoalError::DeciderNotAllowed(DeciderRefusal::Agent));
        }
        PersonRepository::builder()
            .connection(tx)
            .build()
            .by_id(&caller.tenant_id, reference)
            .await?
            .filter(|person| person.removed_at.is_none())
            .map(|person| person.id)
    } else {
        active_person_by_username(tx, &caller.tenant_id, reference)
            .await?
            .and_then(|person| stored_id(&person.id))
    }
    .ok_or_else(|| {
        GoalError::DeciderNotAllowed(DeciderRefusal::NotMember {
            space: space.space.name.clone(),
        })
    })?;
    match read_role(tx, &id.to_string(), &space.space.id.to_string()).await? {
        None => Err(GoalError::DeciderNotAllowed(DeciderRefusal::NotMember {
            space: space.space.name.clone(),
        })),
        Some(SpaceRole::Viewer) => Err(GoalError::DeciderNotAllowed(DeciderRefusal::Viewer {
            space: space.space.name.clone(),
        })),
        Some(_) => Ok(id),
    }
}

pub(super) fn validate_terms(changes: &mut GoalChanges, today: NaiveDate) -> Result<(), GoalError> {
    if changes.title.is_none()
        && changes.outcome.is_none()
        && changes.constraints.is_none()
        && changes.due.is_none()
        && changes.cadence.is_none()
        && changes.budget.is_none()
        && changes.checks.is_empty()
        && changes.remove.is_empty()
    {
        return Err(invalid(
            "version",
            message!(messages, "core-validation-failed-goal-change-required"),
        ));
    }
    validate_term_fields(changes, today)
}

pub(super) fn validate_term_fields(
    changes: &mut GoalChanges,
    today: NaiveDate,
) -> Result<(), GoalError> {
    if let Some(title) = &mut changes.title {
        clean(title, "title", TITLE_MAX_CHARACTERS)?;
    }
    if let Some(outcome) = &mut changes.outcome {
        clean(outcome, "outcome", TEXT_LIMIT)?;
    }
    if let Some(constraints) = &mut changes.constraints {
        optional(constraints, "constraints")?;
    }
    if let Some(due) = &changes.due {
        validate_due(due, today)?;
    }
    validate_cadence(changes.cadence.as_deref())?;
    if let Some(budget) = &mut changes.budget {
        validate_budget(budget)?;
    }
    Ok(())
}

fn validate_target(check: &mut NewGoalCheck, number: usize) -> Result<(), GoalError> {
    let target = check.target.as_mut().ok_or_else(|| {
        invalid(
            "checks.target",
            message!(messages, "core-validation-failed-goal-target-required"),
        )
    })?;
    clean(&mut target.name, "checks.target.name", TITLE_MAX_CHARACTERS)?;
    clean(&mut target.unit, "checks.target.unit", UNIT_LIMIT)?;
    if !target.baseline.is_finite() || !target.target.is_finite() {
        return Err(invalid(
            "checks.target",
            message!(messages, "core-validation-failed-goal-target-finite"),
        ));
    }
    if let Some(unit) = &target.baseline_unit
        && unit != &target.unit
    {
        return Err(GoalError::UnitMismatch {
            check: number,
            given: unit.clone(),
            expected: target.unit.clone(),
        });
    }
    check.wording.get_or_insert_with(|| {
        format!(
            "{} {} {} {}",
            target.name,
            if target.direction == super::GoalDirection::AtMost {
                "at most"
            } else {
                "at least"
            },
            target.target,
            target.unit
        )
    });
    Ok(())
}

fn validate_due(value: &str, today: NaiveDate) -> Result<(), GoalError> {
    let due = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| {
        invalid(
            "due",
            message!(messages, "core-validation-failed-goal-due-format"),
        )
    })?;
    if due < today || due.format("%Y-%m-%d").to_string() != value {
        return Err(invalid(
            "due",
            message!(messages, "core-validation-failed-goal-due-future"),
        ));
    }
    Ok(())
}

fn validate_cadence(value: Option<&str>) -> Result<(), GoalError> {
    if !matches!(
        value,
        None | Some("daily" | "weekly" | "two_weeks" | "monthly")
    ) {
        return Err(invalid(
            "cadence",
            message!(messages, "core-validation-failed-goal-cadence"),
        ));
    }
    Ok(())
}

fn validate_budget(value: &mut Option<NewGoalBudget>) -> Result<(), GoalError> {
    if let Some(budget) = value {
        if !budget.amount.is_finite() || budget.amount < 0.0 {
            return Err(invalid(
                "budget.amount",
                message!(messages, "core-validation-failed-goal-budget-amount"),
            ));
        }
        clean(&mut budget.unit, "budget.unit", UNIT_LIMIT)?;
        let words = budget
            .words
            .get_or_insert_with(|| format!("{} {}", budget.amount, budget.unit));
        clean(words, "budget.words", TEXT_LIMIT)?;
    }
    Ok(())
}
