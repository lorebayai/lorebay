use chrono::Utc;
use lorebay_messages::message;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::iter::once;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::input::{invalid, validate};
use super::read::render;
use super::write::{insert_checks, insert_goal, insert_terms, resolve_people};
use super::{
    GoalCheckKind, GoalError, GoalState, GoalWrite, NewGoal, NewGoalBudget, NewGoalCheck,
    NewGoalGate, NewGoalTarget,
};
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space_membership};
use crate::domain::stored::stored_time;
use crate::operation::object_refs;
use crate::repository::MemberRepository;
use crate::{
    CallTarget, Caller, SpaceAccessError, SpaceEntry, SpaceRole, Write, WriteOperation, messages,
    open_space,
};

/// The person's quoted words and the agent's inferences, in reading order.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TextInput {
    pub parts: Vec<TextInputPart>,
}

/// Attribution is supplied by the server, never by the agent.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum TextInputPart {
    Inferred { inferred: String },
    Quoted { quoted: String },
}

/// An agent's proposed finite goal, with attributed text.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposedGoal {
    pub title: String,
    pub outcome: TextInput,
    pub constraints: Option<TextInput>,
    pub checks: Vec<ProposedGoalCheck>,
    pub due: String,
    pub cadence: Option<String>,
    pub budget: Option<ProposedGoalBudget>,
    #[serde(default)]
    pub gates: Vec<ProposedGoalGate>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposedGoalCheck {
    pub wording: Option<TextInput>,
    pub evidence_needed: Option<TextInput>,
    pub kind: Option<GoalCheckKind>,
    pub target: Option<NewGoalTarget>,
    pub decider: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposedGoalBudget {
    pub amount: f64,
    pub unit: String,
    pub words: Option<TextInput>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposedGoalGate {
    pub wording: TextInput,
    pub person: String,
}

impl TextInput {
    pub(super) fn joined(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                TextInputPart::Quoted { quoted } => quoted.as_str(),
                TextInputPart::Inferred { inferred } => inferred.as_str(),
            })
            .collect()
    }

    pub(super) fn marked(&self, caller: &Caller) -> Value {
        json!({"parts":self.parts.iter().map(|part| match part {
            TextInputPart::Quoted { quoted } => json!({"quoted":quoted,"by":caller.person_id()}),
            TextInputPart::Inferred { inferred } => json!({"inferred":inferred}),
        }).collect::<Vec<_>>()})
    }

    pub(super) fn nonempty_marked(&self, caller: &Caller) -> Option<Value> {
        (!self.joined().trim().is_empty()).then(|| self.marked(caller))
    }
}

impl ProposedGoal {
    fn joined(&self) -> NewGoal {
        NewGoal {
            period: None,
            offer_to: None,
            title: self.title.clone(),
            outcome: self.outcome.joined(),
            constraints: self.constraints.as_ref().map(TextInput::joined),
            checks: self
                .checks
                .iter()
                .map(|check| NewGoalCheck {
                    wording: check.wording.as_ref().map(TextInput::joined),
                    evidence_needed: check.evidence_needed.as_ref().map(TextInput::joined),
                    kind: check.kind,
                    target: check.target.clone(),
                    decider: check.decider.clone(),
                })
                .collect(),
            due: self.due.clone(),
            cadence: self.cadence.clone(),
            budget: self.budget.as_ref().map(|budget| NewGoalBudget {
                amount: budget.amount,
                unit: budget.unit.clone(),
                words: budget.words.as_ref().map(TextInput::joined),
            }),
            gates: self
                .gates
                .iter()
                .map(|gate| NewGoalGate {
                    wording: gate.wording.joined(),
                    person: gate.person.clone(),
                })
                .collect(),
        }
    }
}

/// Opens a goal proposal waiting on the agent's sponsor, who owns its terms.
pub async fn propose_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: ProposedGoal,
) -> Result<GoalWrite, GoalError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ProposeGoal,
            CallTarget::Space(space),
        )
        .await??;
    if !caller.is_agent() {
        return Err(GoalError::RoleNotAllowed(message!(
            messages,
            "goal-propose-agent-only"
        )));
    }
    caller.agent()?;
    let mut authorized =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_person(authorized.space.id, caller.person_id())
        .await?
        .ok_or(GoalError::NotFound)?;
    let sponsor_role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    if sponsor_role == SpaceRole::Viewer || authorized.role == SpaceRole::Viewer {
        return Err(SpaceAccessError::GoalRoleRequired {
            space: authorized.space.name.clone(),
        }
        .into());
    }
    authorized.space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    create(write, caller, &authorized, input).await
}

async fn create(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    input: ProposedGoal,
) -> Result<GoalWrite, GoalError> {
    let now: DateTimeWithTimeZone = stored_time(write.now_millis()?)?;
    let mut joined = input.joined();
    validate(
        &mut joined,
        now.with_timezone(&Utc).date_naive(),
        &write.state().settings().core.texts,
    )?;
    validate_parts(&input)?;
    let (deciders, mut gates) = resolve_people(write, caller, space, &joined).await?;
    if let Some(gates) = gates.as_array_mut() {
        for (gate, text) in gates.iter_mut().zip(&input.gates) {
            gate["wording"] = text.wording.marked(caller);
        }
    }
    let row = insert_goal(
        write,
        caller,
        space.space.id,
        &joined,
        (now, GoalState::Proposed),
    )
    .await?;
    insert_terms(write, caller, &row, (&joined, Some(&input)), (gates, now)).await?;
    insert_checks(
        write,
        caller,
        &row,
        (&joined, Some(&input)),
        (&deciders, now),
    )
    .await?;
    super::proposal::open(write, caller, (&row, space)).await?;
    write.record_metadata(
        WriteOperation::ProposeGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [("version".into(), json!(1))].into(),
    );
    render(
        (write.transaction(), write.state(), caller),
        row,
        space,
        None,
    )
    .await
}

fn validate_parts(input: &ProposedGoal) -> Result<(), GoalError> {
    let texts = once(&input.outcome)
        .chain(input.constraints.iter())
        .chain(input.budget.iter().flat_map(|b| b.words.iter()))
        .chain(
            input
                .checks
                .iter()
                .flat_map(|c| c.wording.iter().chain(c.evidence_needed.iter())),
        )
        .chain(input.gates.iter().map(|g| &g.wording));
    for text in texts {
        text.validate()?;
    }
    Ok(())
}

impl TextInput {
    pub(super) fn validate(&self) -> Result<(), GoalError> {
        if self.parts.is_empty() {
            return Err(invalid(
                "parts",
                message!(messages, "core-validation-failed-goal-words-required"),
            ));
        }
        let original = self.joined();
        let mut cleaned = original.clone();
        crate::TextSanitizer::new().clean(&mut cleaned, "parts");
        if original != cleaned {
            return Err(invalid(
                "parts",
                message!(messages, "core-validation-failed-goal-proposal-clean-parts"),
            ));
        }
        Ok(())
    }
}
