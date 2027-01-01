use lorebay_messages::message;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::change::{change_checks, change_terms, draft, goal_key, require_state};
use super::confirm::lock_decided_goal;
use super::input::{
    PersonLookup, clean, deciding_person, invalid, validate_term_fields, validate_terms,
};
use super::propose::{ProposedGoalBudget, ProposedGoalGate, TextInput};
use super::read::render;
use super::{
    GoalChanges, GoalCheckChange, GoalCheckKind, GoalError, GoalWrite, NewGoalBudget,
    NewGoalTarget, PursuitTarget,
};
use crate::domain::id::primary_key;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::domain::stored::stored_id;
use crate::entity::space_goal;
use crate::{Caller, Write, WriteOperation, messages};

/// A change against the goal's current terms, or a proposed drop.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ProposedGoalChange {
    pub version: i64,
    pub rationale: String,
    #[serde(flatten)]
    pub fields: ProposedGoalFields,
}

/// Marked proposal fields; omission preserves the proposed value in a revision.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposedGoalFields {
    pub title: Option<String>,
    pub outcome: Option<TextInput>,
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub constraints: Option<Option<TextInput>>,
    pub due: Option<String>,
    pub cadence: Option<String>,
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub budget: Option<Option<ProposedGoalBudget>>,
    #[serde(default)]
    pub checks: Vec<ProposedGoalCheckChange>,
    #[serde(default)]
    pub remove: Vec<String>,
    pub gate: Option<ProposedGoalGate>,
    pub edit_gate: Option<String>,
    pub remove_gate: Option<String>,
    pub drop: Option<String>,
}

/// Marked check words; omitting the reference adds a check.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ProposedGoalCheckChange {
    pub check: Option<String>,
    pub wording: Option<TextInput>,
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub evidence_needed: Option<Option<TextInput>>,
    pub kind: Option<GoalCheckKind>,
    pub target: Option<NewGoalTarget>,
    pub decider: Option<String>,
}

impl ProposedGoalFields {
    pub fn is_empty(&self) -> bool {
        !self.joined(0).has_changes()
            && self.gate.is_none()
            && self.drop.is_none()
            && self.edit_gate.is_none()
            && self.remove_gate.is_none()
    }

    pub(super) fn joined(&self, version: i64) -> GoalChanges {
        GoalChanges {
            version,
            title: self.title.clone(),
            outcome: self.outcome.as_ref().map(TextInput::joined),
            constraints: self
                .constraints
                .as_ref()
                .map(|t| t.as_ref().map(TextInput::joined)),
            due: self.due.clone(),
            cadence: self.cadence.clone(),
            budget: self.budget.as_ref().map(|b| {
                b.as_ref().map(|b| NewGoalBudget {
                    amount: b.amount,
                    unit: b.unit.clone(),
                    words: b.words.as_ref().map(TextInput::joined),
                })
            }),
            checks: self
                .checks
                .iter()
                .map(|c| GoalCheckChange {
                    check: c.check.clone(),
                    wording: c.wording.as_ref().map(TextInput::joined),
                    evidence_needed: c
                        .evidence_needed
                        .as_ref()
                        .map(|t| t.as_ref().map(TextInput::joined)),
                    kind: c.kind,
                    target: c.target.clone(),
                    decider: c.decider.clone(),
                })
                .collect(),
            remove: self.remove.clone(),
        }
    }
}

/// Proposes terms without changing the terms currently in force.
pub async fn propose_goal_change(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    mut input: ProposedGoalChange,
) -> Result<GoalWrite, GoalError> {
    let (space, row) =
        lock_decided_goal(write, caller, target, WriteOperation::ProposeGoalChange).await?;
    require_proposer(write.handle(), caller, (&space, &row)).await?;
    require_state(write, &row).await?;
    if input.version != row.terms_version {
        return Err(GoalError::ChangeStale {
            goal: goal_key(&row),
            current: row.terms_version,
        });
    }
    clean(
        &mut input.rationale,
        "rationale",
        write.state().settings().core.texts.reason,
    )?;
    let result = proposed_draft(write, caller, (&space, &row), &mut input).await?;
    let request_id =
        super::change_proposal::open(write, caller, (&space, &row), (&input, result, None)).await?;
    let mut goal = render(
        (write.transaction(), write.state(), caller),
        row,
        &space,
        None,
    )
    .await?;
    goal.raised_request = Some(request_id);
    Ok(goal)
}

impl ProposedGoalFields {
    pub(super) fn mark(
        &self,
        caller: &Caller,
        draft: &mut super::change::Draft,
    ) -> Result<(), GoalError> {
        if let Some(text) = &self.outcome {
            draft.terms.outcome = text.marked(caller);
        }
        if let Some(text) = &self.constraints {
            draft.terms.constraints = text.as_ref().and_then(|t| t.nonempty_marked(caller));
        }
        if let Some(Some(budget)) = &self.budget
            && let Some(words) = &budget.words
        {
            draft.terms.budget_words = Some(words.marked(caller));
        }
        let added = draft
            .checks
            .iter()
            .filter(|c| c.goal_id.is_nil())
            .map(|c| c.check_id)
            .collect::<Vec<_>>();
        let count = self.checks.iter().filter(|c| c.check.is_none()).count();
        let mut added = added
            .into_iter()
            .rev()
            .take(count)
            .collect::<Vec<_>>()
            .into_iter()
            .rev();
        for change in &self.checks {
            let id = if let Some(reference) = &change.check {
                Some(
                    super::change::named_check(&draft.identities, reference)
                        .ok_or(GoalError::NotFound)?
                        .id,
                )
            } else {
                added.next()
            };
            if let Some(check) = draft.checks.iter_mut().find(|c| Some(c.check_id) == id) {
                if let Some(text) = &change.wording {
                    check.wording = text.marked(caller);
                }
                if let Some(text) = &change.evidence_needed {
                    check.evidence_needed = text.as_ref().and_then(|t| t.nonempty_marked(caller));
                }
            }
        }
        Ok(())
    }
}

async fn require_proposer(
    handle: crate::OperationHandle<'_>,
    caller: &Caller,
    (space, row): (&AuthorizedSpace, &space_goal::Model),
) -> Result<(), GoalError> {
    if !caller.is_agent()
        || (stored_id(caller.person_id()) != Some(row.owner_person_id)
            && crate::repository::GoalPursuitRepository::builder()
                .connection(handle.transaction())
                .build()
                .latest_for(&[row.id])
                .await?
                .pop()
                .is_none_or(|p| p.ended_at.is_some() || Some(p.agent_id) != caller.agent_id()))
    {
        return Err(GoalError::RoleNotAllowed(message!(
            messages,
            "goal-change-agent-only"
        )));
    }
    if space.role == crate::SpaceRole::Viewer {
        return Err(crate::SpaceAccessError::GoalRoleRequired {
            space: space.space.name.clone(),
        }
        .into());
    }
    Ok(())
}

async fn proposed_draft(
    write: &Write<'_>,
    caller: &Caller,
    (space, row): (&AuthorizedSpace, &space_goal::Model),
    input: &mut ProposedGoalChange,
) -> Result<super::change::Draft, GoalError> {
    let result = draft(write.transaction(), row).await?;
    revise_draft(write, caller, (space, row), result, input).await
}

pub(super) async fn revise_draft(
    write: &Write<'_>,
    caller: &Caller,
    (space, row): (&AuthorizedSpace, &space_goal::Model),
    mut result: super::change::Draft,
    input: &mut ProposedGoalChange,
) -> Result<super::change::Draft, GoalError> {
    check_gate_edits(write, caller, row, input).await?;
    input.fields.validate()?;
    let limits = &write.state().settings().core.texts;
    let mut changes = input.fields.joined(input.version);
    let today = super::health::now(write)?.date_naive();
    if input.fields.gate.is_some() || input.fields.drop.is_some() {
        validate_term_fields(&mut changes, today, limits, &result.terms)?;
    } else {
        validate_terms(&mut changes, today, limits, &result.terms)?;
    }
    change_terms(&mut result.terms, caller, &changes);
    change_checks(
        (
            write.transaction(),
            &write.state().settings().core.texts,
            super::health::now(write)?,
            PersonLookup::ActiveDecider,
        ),
        (caller, space),
        row,
        &mut result,
        changes,
    )
    .await?;
    input.fields.mark(caller, &mut result)?;
    if let Some(gate) = &input.fields.gate {
        let mut wording = gate.wording.joined();
        clean(&mut wording, "gate.wording", limits.reason)?;
        let person =
            deciding_person(write.transaction(), caller, space, Some(&gate.person)).await?;
        result
            .terms
            .gates
            .as_array_mut()
            .ok_or(GoalError::NotFound)?
            .push(serde_json::json!({
                "id":primary_key(), "wording":gate.wording.marked(caller), "person_id":person,
            }));
    }
    if let Some(reason) = &mut input.fields.drop {
        clean(reason, "drop", limits.reason)?;
        if reason.is_empty() {
            return Err(invalid(
                "drop",
                message!(messages, "core-validation-failed-goal-reason-line"),
            ));
        }
    }
    Ok(result)
}

impl ProposedGoalFields {
    fn validate(&self) -> Result<(), GoalError> {
        let texts = self
            .outcome
            .iter()
            .chain(self.constraints.iter().flatten())
            .chain(self.budget.iter().flatten().flat_map(|b| b.words.iter()))
            .chain(
                self.checks
                    .iter()
                    .flat_map(|c| c.wording.iter().chain(c.evidence_needed.iter().flatten())),
            )
            .chain(self.gate.iter().map(|g| &g.wording));
        for text in texts {
            text.validate()?;
        }
        Ok(())
    }
}

pub(crate) async fn authorize_change_proposal_repeat(
    handle: crate::OperationHandle<'_>,
    caller: &Caller,
    target: crate::CallTarget<'_>,
) -> Result<(), crate::SpaceError> {
    let crate::CallTarget::Object(crate::TargetKind::Goal, id) = target else {
        return Err(crate::SpaceAccessError::NotFound.into());
    };
    let row = crate::repository::GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(id)
        .await?
        .filter(|g| Some(g.tenant_id) == stored_id(&caller.tenant_id))
        .ok_or(crate::SpaceAccessError::NotFound)?;
    let space = check_space(
        crate::OperationAccess::Read(handle),
        caller,
        &row.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    require_proposer(handle, caller, (&space, &row))
        .await
        .map_err(|error| match error {
            GoalError::Access(error) => error.into(),
            GoalError::RoleNotAllowed(detail) => {
                crate::SpaceAccessError::GoalDecisionOwnerRequired(detail).into()
            }
            other => anyhow::Error::from(other).into(),
        })
}

async fn check_gate_edits(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    input: &ProposedGoalChange,
) -> Result<(), GoalError> {
    if input.fields.edit_gate.is_some() || input.fields.remove_gate.is_some() {
        return Err(GoalError::GatesOwnerOnly(message!(
            messages,
            "goal-gates-owner-only",
            owner = lorebay_messages::Value::Text(
                crate::people_names(
                    write.transaction(),
                    &caller.tenant_id,
                    &[row.owner_person_id.to_string()]
                )
                .await?
                .remove(&row.owner_person_id.to_string())
                .ok_or(GoalError::NotFound)?
            )
        )));
    }
    Ok(())
}
