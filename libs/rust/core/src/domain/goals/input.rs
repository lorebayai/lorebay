use chrono::NaiveDate;
use lorebay_messages::{Message, Value, message};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::{
    DeciderRefusal, GoalChanges, GoalCheckKind, GoalError, NewGoal, NewGoalBudget, NewGoalCheck,
};
use crate::domain::people::person_by_username;
use crate::domain::space_access::{AuthorizedSpace, SpaceRole};
use crate::domain::stored::stored_id;
use crate::domain::task_input::validate_one_line;
use crate::domain::task_result_sections::validate_nonempty_no_nul;
use crate::entity::space_goal_terms;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{
    Caller, OverLimit, TextSanitizer, TextSettings, active_person_by_username, check_changed,
    check_length, messages, read_role,
};

pub(super) fn invalid(field: impl Into<String>, detail: impl Into<Message>) -> GoalError {
    GoalError::Validation {
        field: field.into(),
        detail: detail.into(),
    }
}

pub(super) fn at_position(error: GoalError, index: usize) -> GoalError {
    match error {
        GoalError::Validation { field, detail } => {
            let field = if field == "checks" {
                format!("checks.{index}")
            } else if let Some(rest) = field.strip_prefix("checks.") {
                format!("checks.{index}.{rest}")
            } else {
                field
            };
            GoalError::Validation { field, detail }
        }
        other => other,
    }
}

pub(super) fn validate(
    input: &mut NewGoal,
    today: NaiveDate,
    limits: &TextSettings,
) -> Result<(), GoalError> {
    clean(&mut input.title, "title", limits.title)?;
    clean(&mut input.outcome, "outcome", limits.reason)?;
    optional(&mut input.constraints, "constraints", limits.reason, None)?;
    if let Some(period) = &input.period {
        super::standing::cadence(period)?;
        if !input.due.is_empty() || input.cadence.is_some() {
            return Err(invalid(
                "period",
                message!(messages, "goal-standing-exclusive"),
            ));
        }
    } else {
        validate_due(&input.due, today)?;
    }
    if input.checks.is_empty() {
        return Err(invalid(
            "checks",
            message!(messages, "core-validation-failed-goal-check-required"),
        ));
    }
    validate_cadence(input.cadence.as_deref())?;
    for (index, check) in input.checks.iter_mut().enumerate() {
        validate_check(check, index + 1, limits, None)
            .map_err(|error| at_position(error, index))?;
    }
    validate_budget(&mut input.budget, limits, None)?;
    for gate in &mut input.gates {
        clean(&mut gate.wording, "gates.wording", limits.reason)?;
    }
    Ok(())
}

pub(super) fn clean(text: &mut String, field: &'static str, limit: usize) -> Result<(), GoalError> {
    clean_form(text, field)?;
    check_length(text, limit).map_err(|length| length_error(field, length))
}

pub(super) fn clean_line(
    text: &mut String,
    field: &'static str,
    limit: usize,
    form_refusal: Message,
) -> Result<(), GoalError> {
    if text.contains('\0') {
        return Err(invalid(
            field,
            message!(messages, "core-validation-failed-nul-byte"),
        ));
    }
    TextSanitizer::new().clean(text, field);
    validate_one_line(text, limit).map_err(|error| match error {
        crate::TaskTextError::TooLong(length) => length_error(field, length),
        _ => invalid(field, form_refusal),
    })
}

pub(super) fn clean_changed(
    text: &mut String,
    field: &'static str,
    limit: usize,
    stored: Option<&str>,
) -> Result<(), GoalError> {
    clean_form(text, field)?;
    check_changed(text, stored, limit).map_err(|length| length_error(field, length))
}

pub(super) fn optional(
    text: &mut Option<String>,
    field: &'static str,
    limit: usize,
    stored: Option<&str>,
) -> Result<(), GoalError> {
    if text.as_ref().is_some_and(|s| s.trim().is_empty()) {
        *text = None;
    }
    if let Some(text) = text {
        clean_changed(text, field, limit, stored)?;
    }
    Ok(())
}

pub(super) fn validate_check(
    check: &mut NewGoalCheck,
    number: usize,
    limits: &TextSettings,
    prior: Option<&NewGoalCheck>,
) -> Result<(), GoalError> {
    let supplied_wording = check.wording.is_some();
    let kind = check.kind.unwrap_or(GoalCheckKind::PassFail);
    if kind == GoalCheckKind::Target {
        validate_target(
            check,
            number,
            limits,
            prior.and_then(|check| check.target.as_ref()),
        )?;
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
    clean_changed(
        check.wording.as_mut().ok_or_else(|| {
            invalid(
                "checks.wording",
                message!(messages, "core-validation-failed-goal-check-words"),
            )
        })?,
        "checks.wording",
        if supplied_wording {
            limits.reason
        } else {
            usize::MAX
        },
        prior.and_then(|check| check.wording.as_deref()),
    )?;
    optional(
        &mut check.evidence_needed,
        "checks.evidence_needed",
        limits.reason,
        prior.and_then(|check| check.evidence_needed.as_deref()),
    )
}

/// How `resolve_person` validates a named check decider or gate person.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PersonLookup {
    /// Active non-Viewer space member (for new writes and pending reviews).
    ActiveDecider,
    /// Any person in the tenant regardless of space role or removal (for repeat matching).
    AnyInTenant,
}

pub(super) async fn deciding_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    reference: Option<&str>,
) -> Result<Uuid, GoalError> {
    resolve_person(tx, caller, space, reference, PersonLookup::ActiveDecider).await
}

pub(super) async fn resolve_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    reference: Option<&str>,
    lookup: PersonLookup,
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
            .filter(|person| lookup == PersonLookup::AnyInTenant || person.removed_at.is_none())
            .map(|person| person.id)
    } else if lookup == PersonLookup::AnyInTenant {
        person_by_username(tx, &caller.tenant_id, reference)
            .await?
            .and_then(|person| stored_id(&person.id))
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
    if lookup == PersonLookup::AnyInTenant {
        return Ok(id);
    }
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

pub(super) fn validate_terms(
    changes: &mut GoalChanges,
    today: NaiveDate,
    limits: &TextSettings,
    stored: &space_goal_terms::Model,
) -> Result<(), GoalError> {
    if !changes.has_changes() {
        return Err(invalid(
            "version",
            message!(messages, "core-validation-failed-goal-change-required"),
        ));
    }
    validate_term_fields(changes, today, limits, stored)
}

pub(super) fn validate_term_fields(
    changes: &mut GoalChanges,
    today: NaiveDate,
    limits: &TextSettings,
    stored: &space_goal_terms::Model,
) -> Result<(), GoalError> {
    if stored.period.is_some() && (changes.due.is_some() || changes.cadence.is_some()) {
        return Err(invalid(
            if changes.due.is_some() {
                "due"
            } else {
                "cadence"
            },
            message!(messages, "goal-standing-fixed-period"),
        ));
    }
    if let Some(title) = &mut changes.title {
        clean_changed(title, "title", limits.title, Some(&stored.title))?;
    }
    if let Some(outcome) = &mut changes.outcome {
        clean_changed(
            outcome,
            "outcome",
            limits.reason,
            Some(&super::change::text_words(&stored.outcome)?),
        )?;
    }
    if let Some(constraints) = &mut changes.constraints {
        optional(
            constraints,
            "constraints",
            limits.reason,
            stored
                .constraints
                .as_ref()
                .map(super::change::text_words)
                .transpose()?
                .as_deref(),
        )?;
    }
    if let Some(due) = &changes.due {
        validate_due(due, today)?;
    }
    validate_cadence(changes.cadence.as_deref())?;
    if let Some(budget) = &mut changes.budget {
        validate_budget(budget, limits, Some(stored))?;
    }
    Ok(())
}

pub(super) fn clean_form(text: &mut String, field: &'static str) -> Result<(), GoalError> {
    validate_nonempty_no_nul(text, field).map_err(|error| invalid(field, error.message()))?;
    TextSanitizer::new().clean(text, field);
    validate_nonempty_no_nul(text, field).map_err(|error| invalid(field, error.message()))
}

fn length_error(field: &'static str, length: OverLimit) -> GoalError {
    invalid(
        field,
        message!(
            messages,
            "core-validation-failed-goal-too-long",
            field = Value::Text(field.to_owned()),
            count = Value::Count(length.actual as i64),
            limit = Value::Count(length.limit as i64)
        ),
    )
}

fn clean_trimmed(
    text: &mut String,
    field: &'static str,
    limit: usize,
    stored: Option<&str>,
) -> Result<(), GoalError> {
    clean_changed(text, field, limit, stored)?;
    let trimmed = text.trim();
    if trimmed.len() != text.len() {
        *text = trimmed.to_owned();
    }
    validate_nonempty_no_nul(text, field).map_err(|error| invalid(field, error.message()))
}

fn validate_target(
    check: &mut NewGoalCheck,
    number: usize,
    limits: &TextSettings,
    prior: Option<&super::NewGoalTarget>,
) -> Result<(), GoalError> {
    let target = check.target.as_mut().ok_or_else(|| {
        invalid(
            "checks.target",
            message!(messages, "core-validation-failed-goal-target-required"),
        )
    })?;
    clean_trimmed(
        &mut target.name,
        "checks.target.name",
        limits.title,
        prior.map(|target| target.name.as_str()),
    )?;
    clean_trimmed(
        &mut target.unit,
        "checks.target.unit",
        limits.unit,
        prior.map(|target| target.unit.as_str()),
    )?;
    if !target.baseline.is_finite() || !target.target.is_finite() {
        return Err(invalid(
            "checks.target",
            message!(messages, "core-validation-failed-goal-target-finite"),
        ));
    }
    if let Some(unit) = &mut target.baseline_unit {
        clean_form(unit, "checks.target.baseline_unit")?;
        let trimmed = unit.trim();
        if trimmed.len() != unit.len() {
            *unit = trimmed.to_owned();
        }
        if unit != &target.unit {
            return Err(GoalError::UnitMismatch {
                check: number,
                given: unit.clone(),
                expected: target.unit.clone(),
            });
        }
    }
    check.wording.get_or_insert_with(|| target_sentence(target));
    Ok(())
}

/// Whether the check's words are the sentence Lorebay writes for its target.
pub(super) fn is_target_sentence(check: &NewGoalCheck) -> bool {
    check.wording.is_some() && check.wording == check.target.as_ref().map(target_sentence)
}

fn target_sentence(target: &super::NewGoalTarget) -> String {
    let direction = if target.direction == super::GoalDirection::AtMost {
        "at most"
    } else {
        "at least"
    };
    lorebay_types::target_sentence(&target.name, direction, target.target, &target.unit)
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

fn validate_budget(
    value: &mut Option<NewGoalBudget>,
    limits: &TextSettings,
    stored: Option<&space_goal_terms::Model>,
) -> Result<(), GoalError> {
    if let Some(budget) = value {
        if !budget.amount.is_finite() || budget.amount < 0.0 {
            return Err(invalid(
                "budget.amount",
                message!(messages, "core-validation-failed-goal-budget-amount"),
            ));
        }
        clean_trimmed(
            &mut budget.unit,
            "budget.unit",
            limits.unit,
            stored.and_then(|row| row.budget_unit.as_deref()),
        )?;
        let words = budget
            .words
            .get_or_insert_with(|| format!("{} {}", budget.amount, budget.unit));
        let prior = stored
            .and_then(|row| row.budget_words.as_ref())
            .map(super::change::text_words)
            .transpose()?;
        clean_changed(words, "budget.words", limits.reason, prior.as_deref())?;
    }
    Ok(())
}
