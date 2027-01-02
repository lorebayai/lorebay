use std::collections::HashSet;
use std::slice::from_ref;

use chrono::{DateTime, Utc};

use super::draft_serde;
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::{IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::confirmation::{self, Touched};
use super::finish::{LockedGoal, lock_ending_goal, lock_goal_with_gate_tasks};
use super::health;
use super::input::{
    PersonLookup, at_position, clean, clean_changed, invalid, is_target_sentence, resolve_person,
    validate_check, validate_terms,
};
use super::pursuit::{latest_row, queue_goal_agent_notices, queue_pursuer_notice};
use super::read::render;
use super::write::{check_words, enum_text, quoted};
use super::{
    GoalChanges, GoalCheckChange, GoalCheckKind, GoalError, GoalGateChanges, GoalWrite,
    NewGoalCheck, NewGoalTarget,
};
use crate::domain::agent_only;
use crate::domain::id::primary_key;
use crate::domain::key::{ItemRef, KeyKind, format_key};
use crate::domain::request_decide::channel;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_space, check_space_membership,
};
use crate::domain::stored::{require_stored_id, stored_id};
use crate::entity::{
    space_goal, space_goal_check, space_goal_pursuit, space_goal_term_check, space_goal_terms,
    space_task,
};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalRepository, GoalTermCheckRepository, GoalTermsRepository,
    PersonRepository,
};
use crate::{
    CallTarget, Caller, OperationAccess, OperationHandle, SpaceAccessError, SpaceEntry, SpaceError,
    TargetKind, Write, WriteOperation, messages, open_space,
};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct Draft {
    #[serde(with = "draft_serde::Terms")]
    pub terms: space_goal_terms::Model,
    #[serde(with = "draft_serde::checks")]
    pub checks: Vec<space_goal_term_check::Model>,
    #[serde(with = "draft_serde::identities")]
    pub identities: Vec<space_goal_check::Model>,
    pub next_number: i64,
}

/// Changes an active goal's terms at the supplied current version.
pub async fn change_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    mut changes: GoalChanges,
) -> Result<GoalWrite, GoalError> {
    let (authorized, locked) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::ChangeGoal).await?;
    let row = &locked.goal;
    require_state(write, row).await?;
    if row.terms_version != changes.version {
        return Err(GoalError::VersionChanged {
            goal: goal_key(row),
            current: row.terms_version,
            given: changes.version,
        });
    }
    let mut draft = draft(write.transaction(), row).await?;
    validate_terms(
        &mut changes,
        health::now(write)?.date_naive(),
        &write.state().settings().core.texts,
        &draft.terms,
    )?;
    change_terms(&mut draft.terms, caller, &changes);
    change_checks(
        (
            write.transaction(),
            &write.state().settings().core.texts,
            super::health::now(write)?,
            PersonLookup::ActiveDecider,
        ),
        (caller, &authorized),
        row,
        &mut draft,
        changes,
    )
    .await?;
    next_version(write, caller, row, &mut draft).await?;
    save_version(
        write,
        (caller, &authorized),
        locked,
        draft,
        WriteOperation::ChangeGoal,
    )
    .await
}

/// Adds, edits and removes ask-first gates in one new terms version.
pub async fn change_goal_gates(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    changes: GoalGateChanges,
) -> Result<GoalWrite, GoalError> {
    let (authorized, locked) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::ChangeGoalGates).await?;
    let row = &locked.goal;
    require_state(write, row).await?;
    if changes.add.is_none() && changes.edit.is_none() && changes.remove.is_none() {
        return Err(invalid(
            "gates",
            message!(messages, "core-validation-failed-goal-gate-change-required"),
        ));
    }
    let mut draft = draft(write.transaction(), row).await?;
    let mut gates = draft
        .terms
        .gates
        .as_array()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Invalid goal gates"))?;
    change_gates(
        (
            write.transaction(),
            &write.state().settings().core.texts,
            PersonLookup::ActiveDecider,
        ),
        (caller, &authorized),
        row,
        &mut gates,
        changes,
    )
    .await?;
    draft.terms.gates = json!(gates);
    next_version(write, caller, row, &mut draft).await?;
    save_version(
        write,
        (caller, &authorized),
        locked,
        draft,
        WriteOperation::ChangeGoalGates,
    )
    .await
}

pub(super) async fn lock_owned_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    operation: WriteOperation,
) -> Result<(AuthorizedSpace, LockedGoal), GoalError> {
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    let mut authorized =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let locked = if operation == WriteOperation::DropGoal {
        crate::repository::MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&authorized.space.id.to_string())
            .await?;
        lock_ending_goal(write, authorized.space.id, goal).await?
    } else {
        lock_goal_with_gate_tasks(write, authorized.space.id, goal).await?
    };
    require_owner(write.handle(), caller, &locked.goal).await?;
    super::periods::hold_after_close(write, &locked.goal_ids()).await?;
    authorized.space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    Ok((authorized, locked))
}

pub(crate) async fn authorize_owner_repeat(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    let CallTarget::Object(TargetKind::Goal, id) = target else {
        return Err(SpaceAccessError::NotFound.into());
    };
    let row = GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(id)
        .await?
        .filter(|row| Some(row.tenant_id) == stored_id(&caller.tenant_id))
        .ok_or(SpaceAccessError::NotFound)?;
    check_space(
        OperationAccess::Read(handle),
        caller,
        &row.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    require_owner(handle, caller, &row).await?;
    Ok(())
}

async fn require_owner(
    handle: OperationHandle<'_>,
    caller: &Caller,
    row: &space_goal::Model,
) -> Result<(), SpaceAccessError> {
    if !caller.is_agent() && Some(row.owner_person_id) == stored_id(caller.person_id()) {
        return Ok(());
    }
    let owner = PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id, &row.owner_person_id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .name;
    let goal = goal_key(row);
    Err(if caller.is_agent() {
        SpaceAccessError::GoalPersonRequired { goal, owner }
    } else {
        SpaceAccessError::GoalEditOwnerRequired { goal, owner }
    })
}

pub(super) fn goal_key(row: &space_goal::Model) -> String {
    format_key(KeyKind::Goal, row.number)
}

pub(super) fn require_revision(
    row: &space_goal::Model,
    given: Option<i64>,
) -> Result<(), GoalError> {
    if let Some(given) = given
        && given != row.revision
    {
        return Err(GoalError::RevisionChanged {
            goal: goal_key(row),
            current: row.revision,
            given,
        });
    }
    Ok(())
}

pub(in crate::domain) async fn require_state(
    write: &Write<'_>,
    row: &space_goal::Model,
) -> Result<(), GoalError> {
    let op = write.current_operation();
    let reopen = op == Some(WriteOperation::ReopenGoal);
    if (!reopen && row.state == "active")
        || (reopen && matches!(row.state.as_str(), "achieved" | "dropped"))
    {
        return Ok(());
    }
    let key = goal_key(row);
    let detail = if row.state == "proposed" {
        super::proposal::proposed_refusal((write.transaction(), write.state().settings()), row)
            .await?
    } else {
        state_invalid_message(&key, &row.state, op)?
    };
    Err(GoalError::StateInvalid(detail))
}

pub(super) fn state_invalid_message(
    key: &str,
    state: &str,
    op: Option<WriteOperation>,
) -> Result<Message, GoalError> {
    Ok(match state {
        "achieved" | "dropped" => ended_state_message(key, state, op),
        "declined" => declined_state_message(key, op),
        "active" => message!(
            messages,
            "goal-state-invalid-active",
            goal = MessageValue::Text(key.to_owned())
        ),
        _ => return Err(anyhow::anyhow!("Invalid goal state").into()),
    })
}

fn ended_state_message(key: &str, state: &str, op: Option<WriteOperation>) -> Message {
    match op {
        Some(WriteOperation::AddFinding) => message!(
            messages,
            "goal-state-invalid-finding-ended",
            goal = MessageValue::Text(key.to_owned()),
            state = MessageValue::Text(state.to_owned())
        ),
        Some(WriteOperation::BindGoal | WriteOperation::PursueGoal) => {
            agent_only(format!("{key} is {state}, so no agent can work on it."))
        }
        Some(WriteOperation::JoinGoal) => {
            agent_only(format!("{key} is {state}, so no agent can verify it."))
        }
        _ => message!(
            messages,
            "goal-state-invalid-change-ended",
            goal = MessageValue::Text(key.to_owned()),
            state = MessageValue::Text(state.to_owned())
        ),
    }
}

fn declined_state_message(key: &str, op: Option<WriteOperation>) -> Message {
    match op {
        Some(WriteOperation::AddFinding) => message!(
            messages,
            "goal-state-invalid-finding-declined",
            goal = MessageValue::Text(key.to_owned())
        ),
        Some(WriteOperation::BindGoal | WriteOperation::PursueGoal) => {
            agent_only(format!("{key} was declined, so no agent can work on it."))
        }
        Some(WriteOperation::JoinGoal) => {
            agent_only(format!("{key} was declined, so no agent can verify it."))
        }
        op => {
            let action = if op == Some(WriteOperation::ReopenGoal) {
                "reopen"
            } else {
                "change"
            };
            message!(
                messages,
                "goal-state-invalid-change-declined",
                goal = MessageValue::Text(key.to_owned()),
                action = MessageValue::Text(action.to_owned())
            )
        }
    }
}

pub(super) async fn draft(
    tx: &sea_orm::DatabaseTransaction,
    row: &space_goal::Model,
) -> Result<Draft, GoalError> {
    draft_at(tx, row, row.terms_version).await
}

pub(in crate::domain) async fn draft_at(
    tx: &sea_orm::DatabaseTransaction,
    row: &space_goal::Model,
    version: i64,
) -> Result<Draft, GoalError> {
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(row.id, version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let checks = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .at_version(row.id, version)
        .await?;
    Ok(Draft {
        terms,
        checks,
        next_number: row.next_check_number,
        identities: GoalCheckRepository::builder()
            .connection(tx)
            .build()
            .for_goal(row.id)
            .await?,
    })
}

pub(super) fn change_terms(
    terms: &mut space_goal_terms::Model,
    caller: &Caller,
    changes: &GoalChanges,
) {
    if let Some(title) = &changes.title {
        terms.title.clone_from(title);
    }
    if let Some(outcome) = &changes.outcome {
        terms.outcome = quoted(outcome, caller);
    }
    if let Some(constraints) = &changes.constraints {
        terms.constraints = constraints.as_deref().map(|text| quoted(text, caller));
    }
    if let Some(due) = &changes.due {
        terms.deadline = Some(due.clone());
    }
    if let Some(cadence) = &changes.cadence {
        terms.cadence.clone_from(cadence);
    }
    if let Some(budget) = &changes.budget {
        terms.budget_amount = budget.as_ref().map(|budget| budget.amount);
        terms.budget_unit = budget.as_ref().map(|budget| budget.unit.clone());
        terms.budget_words = budget
            .as_ref()
            .and_then(|budget| budget.words.as_deref())
            .map(|text| quoted(text, caller));
    }
}

pub(super) async fn change_checks(
    (tx, limits, now, lookup): (
        &sea_orm::DatabaseTransaction,
        &crate::TextSettings,
        DateTime<Utc>,
        PersonLookup,
    ),
    (caller, space): (&Caller, &AuthorizedSpace),
    row: &space_goal::Model,
    draft: &mut Draft,
    changes: GoalChanges,
) -> Result<(), GoalError> {
    let identities = draft.identities.clone();
    let CheckEdits { edits, remove } = resolve_checks(row, draft, &identities, changes)?;
    let mut added = Vec::new();
    for (request_index, (index, change)) in edits.into_iter().enumerate() {
        let number = index
            .and_then(|index| {
                identities
                    .iter()
                    .find(|id| id.id == draft.checks[index].check_id)
            })
            .map_or(draft.next_number, |id| id.number);
        let current = index.map(|index| &draft.checks[index]);
        let check = merged_check(
            (tx, limits, lookup),
            caller,
            space,
            (current, change),
            number,
        )
        .await
        .map_err(|error| at_position(error, request_index))?;
        if let Some(index) = index {
            draft.checks[index] = check;
        } else {
            let mut check = check;
            check.check_id = primary_key();
            added.push(new_identity(now, row, check.check_id, draft.next_number)?);
            draft.next_number += 1;
            draft.checks.push(check);
        }
    }
    for identity in added {
        draft
            .identities
            .push(sea_orm::TryIntoModel::try_into_model(identity)?);
    }
    draft.checks = draft
        .checks
        .iter()
        .enumerate()
        .filter(|(index, _)| !remove.contains(index))
        .map(|(_, check)| check.clone())
        .collect();
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CheckEdits {
    edits: Vec<(Option<usize>, GoalCheckChange)>,
    remove: HashSet<usize>,
}

fn resolve_checks(
    row: &space_goal::Model,
    draft: &Draft,
    identities: &[space_goal_check::Model],
    changes: GoalChanges,
) -> Result<CheckEdits, GoalError> {
    let mut seen = HashSet::new();
    let mut edits = Vec::new();
    for (request_index, change) in changes.checks.into_iter().enumerate() {
        let index = change
            .check
            .as_deref()
            .map(|reference| check_index(row, draft, identities, reference, "checks.check"))
            .transpose()
            .map_err(|error| at_position(error, request_index))?;
        if let Some(index) = index {
            check_once(&mut seen, index, identities, draft, "checks.check")
                .map_err(|error| at_position(error, request_index))?;
        }
        edits.push((index, change));
    }
    let mut remove = HashSet::new();
    for reference in changes.remove {
        let index = check_index(row, draft, identities, &reference, "remove")?;
        check_once(&mut seen, index, identities, draft, "remove")?;
        remove.insert(index);
    }
    if draft.checks.len() + edits.iter().filter(|(index, _)| index.is_none()).count()
        == remove.len()
    {
        return Err(invalid(
            "remove",
            message!(messages, "core-validation-failed-goal-keep-check"),
        ));
    }
    Ok(CheckEdits { edits, remove })
}

fn new_identity(
    now: DateTime<Utc>,
    row: &space_goal::Model,
    id: Uuid,
    number: i64,
) -> Result<space_goal_check::ActiveModel, GoalError> {
    Ok(space_goal_check::ActiveModel {
        id: Set(id),
        tenant_id: Set(row.tenant_id),
        goal_id: Set(row.id),
        number: Set(number),
        created_at: Set(now.fixed_offset()),
    })
}

pub(super) fn check_index(
    row: &space_goal::Model,
    draft: &Draft,
    identities: &[space_goal_check::Model],
    reference: &str,
    field: &'static str,
) -> Result<usize, GoalError> {
    if reference.trim().is_empty() {
        return Err(invalid(
            field,
            message!(
                messages,
                "core-validation-failed-goal-check-required-key",
                goal = MessageValue::Text(goal_key(row))
            ),
        ));
    }
    named_check(identities, reference)
        .and_then(|identity| {
            draft
                .checks
                .iter()
                .position(|check| check.check_id == identity.id)
        })
        .ok_or_else(|| {
            invalid(
                field,
                message!(
                    messages,
                    "core-validation-failed-goal-no-check",
                    goal = MessageValue::Text(goal_key(row)),
                    reference = MessageValue::Text(reference.to_owned())
                ),
            )
        })
}

/// The identity a check key or ID names, current or removed.
pub(in crate::domain) fn named_check<'a>(
    identities: &'a [space_goal_check::Model],
    reference: &str,
) -> Option<&'a space_goal_check::Model> {
    let reference = ItemRef::parse(KeyKind::Check, reference);
    identities.iter().find(|identity| match reference {
        ItemRef::Id(id) => Some(identity.id) == stored_id(id),
        ItemRef::Key(number) => identity.number == number,
    })
}

/// Resolves a check key or ID against a goal's current terms.
pub(in crate::domain) async fn resolve_check_id(
    tx: &sea_orm::DatabaseTransaction,
    row: &space_goal::Model,
    reference: &str,
    field: &'static str,
) -> Result<Uuid, GoalError> {
    let draft = draft_at(tx, row, row.terms_version).await?;
    let index = check_index(row, &draft, &draft.identities, reference, field)?;
    Ok(draft.checks[index].check_id)
}

fn check_once(
    seen: &mut HashSet<usize>,
    index: usize,
    identities: &[space_goal_check::Model],
    draft: &Draft,
    field: &'static str,
) -> Result<(), GoalError> {
    if seen.insert(index) {
        return Ok(());
    }
    let number = identities
        .iter()
        .find(|id| id.id == draft.checks[index].check_id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal check identity"))?
        .number;
    Err(invalid(
        field,
        message!(
            messages,
            "core-validation-failed-goal-check-twice",
            check = MessageValue::Count(number)
        ),
    ))
}

fn stored_check(row: &space_goal_term_check::Model) -> Result<NewGoalCheck, GoalError> {
    Ok(NewGoalCheck {
        wording: Some(text_words(&row.wording)?),
        evidence_needed: row.evidence_needed.as_ref().map(text_words).transpose()?,
        kind: Some(super::words::enum_value(&row.kind)?),
        target: if row.kind == "target" {
            Some(NewGoalTarget {
                name: row
                    .target_name
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("Missing target name"))?,
                unit: row
                    .target_unit
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("Missing target unit"))?,
                direction: super::words::enum_value(
                    row.target_direction
                        .as_deref()
                        .ok_or_else(|| anyhow::anyhow!("Missing target direction"))?,
                )?,
                baseline: row
                    .target_baseline
                    .ok_or_else(|| anyhow::anyhow!("Missing baseline"))?,
                baseline_unit: None,
                target: row
                    .target_value
                    .ok_or_else(|| anyhow::anyhow!("Missing target"))?,
            })
        } else {
            None
        },
        decider: row.decider_person_id.map(|id| id.to_string()),
    })
}

pub(in crate::domain) fn text_words(value: &Value) -> Result<String, GoalError> {
    Ok(value["parts"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Invalid goal text"))?
        .iter()
        .map(|part| {
            part["quoted"]
                .as_str()
                .or_else(|| part["inferred"].as_str())
                .unwrap_or_default()
        })
        .collect())
}

fn has_quote(words: &Value) -> bool {
    words["parts"]
        .as_array()
        .is_some_and(|parts| parts.iter().any(|part| part["quoted"].is_string()))
}

async fn merged_check(
    (tx, limits, lookup): (
        &sea_orm::DatabaseTransaction,
        &crate::TextSettings,
        PersonLookup,
    ),
    caller: &Caller,
    space: &AuthorizedSpace,
    (current, change): (Option<&space_goal_term_check::Model>, GoalCheckChange),
    number: i64,
) -> Result<space_goal_term_check::Model, GoalError> {
    if current.is_some()
        && change.wording.is_none()
        && change.evidence_needed.is_none()
        && change.kind.is_none()
        && change.target.is_none()
        && change.decider.is_none()
    {
        return Err(invalid(
            "checks",
            message!(
                messages,
                "core-validation-failed-goal-check-change-required",
                check = MessageValue::Count(number)
            ),
        ));
    }
    let mut input = current
        .map(stored_check)
        .transpose()?
        .unwrap_or(NewGoalCheck {
            wording: None,
            evidence_needed: None,
            kind: None,
            target: None,
            decider: None,
        });
    let decider_changed =
        change.decider.is_some() || change.kind.is_some_and(|kind| Some(kind) != input.kind);
    let prior = current.map(stored_check).transpose()?;
    let follows_target = change.target.is_some()
        && current
            .zip(prior.as_ref())
            .is_some_and(|(row, check)| is_target_sentence(check) || !has_quote(&row.wording));
    // Words someone quoted stay; only an unquoted or generated sentence follows the target.
    if follows_target {
        input.wording = None;
    }
    merge_input(&mut input, change);
    validate_check(
        &mut input,
        usize::try_from(number).map_err(anyhow::Error::from)?,
        limits,
        prior.as_ref(),
    )?;
    let decider = if input.kind == Some(GoalCheckKind::Judgment) {
        if decider_changed || current.is_none() {
            Some(resolve_person(tx, caller, space, input.decider.as_deref(), lookup).await?)
        } else {
            current.and_then(|row| row.decider_person_id)
        }
    } else {
        None
    };
    check_row(caller, current, input, decider)
}

fn merge_input(input: &mut NewGoalCheck, change: GoalCheckChange) {
    if let Some(kind) = change.kind {
        if kind != GoalCheckKind::Target {
            input.target = None;
        }
        if kind != GoalCheckKind::Judgment || input.kind != Some(kind) {
            input.decider = None;
        }
        input.kind = Some(kind);
    }
    if let Some(wording) = change.wording {
        input.wording = Some(wording);
    }
    if let Some(evidence) = change.evidence_needed {
        input.evidence_needed = evidence;
    }
    if let Some(target) = change.target {
        input.target = Some(target);
    }
    if let Some(decider) = change.decider {
        input.decider = Some(decider);
    }
}

fn check_row(
    caller: &Caller,
    current: Option<&space_goal_term_check::Model>,
    input: NewGoalCheck,
    decider: Option<Uuid>,
) -> Result<space_goal_term_check::Model, GoalError> {
    let target = input.target.as_ref();
    let words = input.wording.as_deref().ok_or_else(|| {
        invalid(
            "checks.wording",
            message!(messages, "core-validation-failed-goal-words-required"),
        )
    })?;
    let wording = check_words(&input, words, caller);
    let mut row = space_goal_term_check::Model {
        goal_id: Uuid::nil(),
        version: 0,
        check_id: Uuid::nil(),
        tenant_id: Uuid::nil(),
        position: 0,
        wording,
        wording_version: 0,
        evidence_needed: input
            .evidence_needed
            .as_deref()
            .map(|text| quoted(text, caller)),
        kind: enum_text(input.kind.unwrap_or(GoalCheckKind::PassFail))?,
        target_name: target.map(|target| target.name.clone()),
        target_unit: target.map(|target| target.unit.clone()),
        target_direction: target
            .map(|target| enum_text(target.direction))
            .transpose()?,
        target_baseline: target.map(|target| target.baseline),
        target_value: target.map(|target| target.target),
        decider_person_id: decider,
    };
    if let Some(current) = current {
        preserve_check(current, &mut row, &input.evidence_needed)?;
    }
    Ok(row)
}

pub(super) async fn next_version(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    draft: &mut Draft,
) -> Result<(), GoalError> {
    let existing = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    let added = draft
        .identities
        .iter()
        .filter(|id| !existing.iter().any(|old| old.id == id.id))
        .cloned()
        .map(IntoActiveModel::into_active_model)
        .collect();
    GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(added)
        .await?;
    draft.next_number = draft.next_number.max(row.next_check_number);
    let version = row.terms_version + 1;
    let now = health::now(write)?.fixed_offset();
    draft.terms.id = primary_key();
    draft.terms.version = version;
    draft.terms.made_by_person_id = require_stored_id(caller.person_id())?;
    draft.terms.decision_id = None;
    draft.terms.edited = false;
    draft.terms.takes_back_decision_id = None;
    draft.terms.made_channel = channel(caller).into();
    draft.terms.made_at = now;
    draft.terms.created_at = now;
    draft.terms.reopened_from_achieved =
        write.current_operation() == Some(WriteOperation::ReopenGoal) && row.state == "achieved";
    GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(draft.terms.clone().into_active_model())
        .await?;
    let mut checks = Vec::new();
    for (position, check) in draft.checks.iter_mut().enumerate() {
        check.goal_id = row.id;
        check.tenant_id = row.tenant_id;
        check.version = version;
        check.position = i32::try_from(position).map_err(anyhow::Error::from)?;
        // A pass from before a confirmation no longer counts once the goal reopens.
        if check.wording_version == 0 || draft.terms.reopened_from_achieved {
            check.wording_version = version;
        }
        checks.push(check.clone().into_active_model());
    }
    GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(checks)
        .await?;
    Ok(())
}

pub(super) async fn save_version(
    write: &mut Write<'_>,
    (caller, space): (&Caller, &AuthorizedSpace),
    locked: LockedGoal,
    draft: Draft,
    operation: WriteOperation,
) -> Result<GoalWrite, GoalError> {
    let row = locked.goal.clone();
    let now = health::now(write)?;
    let latest = latest_row(write, row.id).await?;
    let open = super::change_proposal::lock_tasks_and_requests(
        write,
        &locked,
        super::change_proposal::TaskScope::Open,
        None,
    )
    .await?;
    let synced = sync_confirmation(write, (caller, space), (&row, &draft)).await?;
    let (mut facts, mut active) = synced.columns.map_or_else(
        || (row.clone(), row.clone().into_active_model()),
        |columns| columns.apply(&row),
    );
    facts.terms_version = draft.terms.version;
    super::gates::stale_gate_approvals(write, caller, &facts).await?;
    let loaded = health::load_facts(write, from_ref(&facts)).await?;
    let at = (now, write.task_settings().stalled_after);
    let derived = loaded.derive(&facts, latest.as_ref(), at)?;
    active.title = Set(draft.terms.title);
    active.terms_version = Set(draft.terms.version);
    active.next_check_number = Set(draft.next_number);
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(write, &row, &mut active, derived)?;
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    notify_version_change(write, caller, (&updated, &open, latest.as_ref()), now).await?;
    super::change_proposal::stale_changes(write, caller, &updated, None).await?;
    write.record_kind_metadata(
        operation,
        crate::GOAL_TERMS_CHANGED,
        &caller.tenant_id,
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [
                ("from_version".into(), json!(row.terms_version)),
                ("to_version".into(), json!(updated.terms_version)),
            ]
            .into(),
        ),
    );
    let at = (write.transaction(), write.state(), caller);
    render(at, updated, space, None).await
}

async fn notify_version_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (updated, open, latest): (
        &space_goal::Model,
        &[space_task::Model],
        Option<&space_goal_pursuit::Model>,
    ),
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    super::words::queue_goal_task_notices(
        write,
        caller,
        updated,
        open,
        Some(updated.terms_version),
    )?;
    let active_pursuit = latest.filter(|pursuit| pursuit.ended_at.is_none());
    if let Some(pursuit) = active_pursuit {
        let version = Some(updated.terms_version);
        queue_pursuer_notice(write, caller, "goal_changed", (pursuit, version), now)?;
    }
    queue_goal_agent_notices(
        write,
        caller,
        updated,
        (
            "goal_changed",
            active_pursuit.map(|pursuit| pursuit.agent_id),
        ),
        (Some(updated.terms_version), now),
    )
    .await
}

/// Brings the confirmation request up to date with a new terms version.
async fn sync_confirmation(
    write: &mut Write<'_>,
    actor: (&Caller, &AuthorizedSpace),
    (row, draft): (&space_goal::Model, &Draft),
) -> Result<confirmation::Synced, GoalError> {
    let before = GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(row.id, row.terms_version)
        .await?;
    let wordings = |checks: &[space_goal_term_check::Model]| {
        checks
            .iter()
            .map(|check| (check.check_id, check.wording_version))
            .collect::<Vec<_>>()
    };
    let facts = space_goal::Model {
        terms_version: draft.terms.version,
        revision: row.revision + 1,
        ..row.clone()
    };
    let touched = if wordings(&before) == wordings(&draft.checks) {
        Touched::Nothing
    } else {
        Touched::Terms(facts.revision)
    };
    confirmation::sync(write, actor, &facts, touched).await
}

pub(super) async fn change_gates(
    (tx, limits, lookup): (
        &sea_orm::DatabaseTransaction,
        &crate::TextSettings,
        PersonLookup,
    ),
    (caller, space): (&Caller, &AuthorizedSpace),
    row: &space_goal::Model,
    gates: &mut Vec<Value>,
    changes: GoalGateChanges,
) -> Result<(), GoalError> {
    let limit = limits.reason;
    let edit = changes
        .edit
        .as_ref()
        .map(|edit| gate_index(row, gates, &edit.gate, "edit.gate"))
        .transpose()?;
    let remove = changes
        .remove
        .as_deref()
        .map(|reference| gate_index(row, gates, reference, "remove"))
        .transpose()?;
    if let Some(index) = edit {
        if remove == Some(index) {
            return Err(invalid(
                "remove",
                message!(
                    messages,
                    "core-validation-failed-goal-gate-conflict",
                    gate = MessageValue::Count(i64::try_from(index + 1).unwrap_or(i64::MAX))
                ),
            ));
        }
        let edit = changes
            .edit
            .ok_or_else(|| anyhow::anyhow!("Missing gate edit"))?;
        if edit.wording.is_none() && edit.person.is_none() {
            return Err(invalid(
                "edit",
                message!(
                    messages,
                    "core-validation-failed-goal-gate-edit-required",
                    gate = MessageValue::Count(i64::try_from(index + 1).unwrap_or(i64::MAX))
                ),
            ));
        }
        if let Some(mut wording) = edit.wording {
            clean_changed(
                &mut wording,
                "edit.wording",
                limit,
                Some(&text_words(&gates[index]["wording"])?),
            )?;
            gates[index]["wording"] = quoted(&wording, caller);
        }
        if let Some(person) = edit.person {
            gates[index]["person_id"] =
                json!(gate_person(tx, caller, (space, lookup), &person, "edit.person").await?);
        }
    }
    if let Some(index) = remove {
        gates.remove(index);
    }
    if let Some(mut add) = changes.add {
        clean(&mut add.wording, "add.wording", limit)?;
        gates.push(json!({"id":primary_key(),"wording":quoted(&add.wording, caller),"person_id":gate_person(tx, caller, (space, lookup), &add.person, "add.person").await?}));
    }
    Ok(())
}

fn gate_index(
    row: &space_goal::Model,
    gates: &[Value],
    reference: &str,
    field: &'static str,
) -> Result<usize, GoalError> {
    super::gates::gate_index(gates, reference).ok_or_else(|| {
        invalid(
            field,
            message!(
                messages,
                "core-validation-failed-goal-no-gate",
                goal = MessageValue::Text(goal_key(row)),
                reference = MessageValue::Text(reference.to_owned())
            ),
        )
    })
}

async fn gate_person(
    tx: &sea_orm::DatabaseTransaction,
    caller: &Caller,
    (space, lookup): (&AuthorizedSpace, PersonLookup),
    person: &str,
    field: &'static str,
) -> Result<Uuid, GoalError> {
    resolve_person(tx, caller, space, Some(person), lookup)
        .await
        .map_err(|error| match error {
            GoalError::DeciderNotAllowed(refusal) => invalid(field, refusal.message()),
            error => error,
        })
}

pub(super) fn check_meaning_changed(
    old: &space_goal_term_check::Model,
    new: &space_goal_term_check::Model,
) -> bool {
    text_words(&old.wording).ok() != text_words(&new.wording).ok()
        || old.kind != new.kind
        || old.target_name != new.target_name
        || old.target_unit != new.target_unit
        || old.target_direction != new.target_direction
        || old.target_baseline != new.target_baseline
        || old.target_value != new.target_value
        || old.decider_person_id != new.decider_person_id
}

pub(super) fn preserve_check(
    current: &space_goal_term_check::Model,
    row: &mut space_goal_term_check::Model,
    evidence: &Option<String>,
) -> Result<(), GoalError> {
    row.goal_id = current.goal_id;
    row.tenant_id = current.tenant_id;
    row.check_id = current.check_id;
    if text_words(&current.wording)? == text_words(&row.wording)? {
        row.wording.clone_from(&current.wording);
    }
    if current
        .evidence_needed
        .as_ref()
        .map(text_words)
        .transpose()?
        == *evidence
    {
        row.evidence_needed.clone_from(&current.evidence_needed);
    }
    if !check_meaning_changed(current, row) {
        row.wording_version = current.wording_version;
    }
    Ok(())
}

/// Restores wording versions from `base` when a check returns to the terms in force.
pub(super) fn preserve_draft_checks(
    base: &Draft,
    original_checks: Option<&[space_goal_term_check::Model]>,
    draft: &mut Draft,
) -> Result<(), GoalError> {
    for check in &mut draft.checks {
        let Some(base_check) = base.checks.iter().find(|c| c.check_id == check.check_id) else {
            continue;
        };
        let orig_check =
            original_checks.and_then(|checks| checks.iter().find(|c| c.check_id == check.check_id));
        let keep_wording = match original_checks {
            None => Some(check.wording.clone()),
            Some(_) => orig_check
                .filter(|orig| orig.wording == check.wording)
                .map(|_| check.wording.clone()),
        };
        let keep_evidence = match original_checks {
            None => Some(check.evidence_needed.clone()),
            Some(_) => orig_check
                .filter(|orig| orig.evidence_needed == check.evidence_needed)
                .map(|_| check.evidence_needed.clone()),
        };
        let evidence = check.evidence_needed.as_ref().map(text_words).transpose()?;
        preserve_check(base_check, check, &evidence)?;
        if let Some(wording) = keep_wording {
            check.wording = wording;
        }
        if let Some(evidence) = keep_evidence {
            check.evidence_needed = evidence;
        }
    }
    Ok(())
}

pub(super) async fn merge_identities(
    tx: &sea_orm::DatabaseTransaction,
    goal: Uuid,
    draft: &mut Draft,
) -> Result<(), GoalError> {
    let existing = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal)
        .await?;
    for id in existing {
        if !draft.identities.iter().any(|old| old.id == id.id) {
            draft.identities.push(id);
        }
    }
    Ok(())
}
