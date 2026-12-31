use chrono::{DateTime, Utc};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::change::{self, Draft};
use super::input::PersonLookup;
use super::{GoalChanges, GoalCheckChange, GoalError, GoalGateChanges, GoalHealth, NewGoalBudget};
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::knowledge_hash::canonical_json;
use crate::domain::request_decide::request_label;
use crate::domain::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use crate::entity::{space_goal, space_goal_terms, space_person_request};
use crate::repository::{GoalRepository, PersonRequestRepository};
use crate::{
    CallTarget, Caller, LibraryState, OperationAccess, OperationHandle, WriteOperation, messages,
};

/// The owner's replacement fields; omitted fields preserve the proposal.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema)]
pub struct GoalEdits {
    pub title: Option<String>,
    pub outcome: Option<String>,
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub constraints: Option<Option<String>>,
    pub due: Option<String>,
    pub cadence: Option<String>,
    #[serde(
        default,
        deserialize_with = "lorebay_http::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub budget: Option<Option<NewGoalBudget>>,
    #[serde(default)]
    pub checks: Vec<GoalCheckChange>,
    #[serde(default)]
    pub remove: Vec<String>,
    pub gates: Option<GoalGateChanges>,
}

impl GoalEdits {
    pub fn has_edits(&self) -> bool {
        self.title.is_some()
            || self.outcome.is_some()
            || self.constraints.is_some()
            || self.due.is_some()
            || self.cadence.is_some()
            || self.budget.is_some()
            || !self.checks.is_empty()
            || !self.remove.is_empty()
            || self.gates.is_some()
    }

    fn changes(&self, version: i64) -> GoalChanges {
        GoalChanges {
            version,
            title: self.title.clone(),
            outcome: self.outcome.clone(),
            constraints: self.constraints.clone(),
            due: self.due.clone(),
            cadence: self.cadence.clone(),
            budget: self.budget.clone(),
            checks: self.checks.clone(),
            remove: self.remove.clone(),
        }
    }
}

/// The server's review of the exact resulting proposal, without deciding it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EditReview {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub title: Option<String>,
    pub difference: Vec<String>,
    pub effects: Vec<String>,
    pub preview: Option<Box<GoalHealth>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub terms: Option<Box<super::GoalTerms>>,
    pub requires_step_up: bool,
    pub edit_hash: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalEditReviewInput {
    pub request: String,
    pub version: i64,
    #[serde(flatten)]
    pub edit: GoalEdits,
}

/// Reads the edited proposal's difference, effects and health for its owner.
pub async fn review_goal_edits(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    goal: &str,
    input: GoalEditReviewInput,
) -> Result<EditReview, GoalError> {
    caller.person()?;
    state
        .run_read(
            caller,
            "review_goal_edits",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let row = GoalRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_space_and_number(authorized.space.id, goal)
                    .await?
                    .ok_or(GoalError::NotFound)?;
                let request = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .read(
                        &authorized.space.id.to_string(),
                        ItemRef::parse(KeyKind::Request, &input.request),
                    )
                    .await?
                    .filter(|r| {
                        r.goal_id == Some(row.id)
                            && matches!(r.kind.as_str(), "goal_change" | "goal_proposal")
                    })
                    .ok_or(GoalError::NotFound)?;
                super::confirm::require_decider(
                    handle,
                    caller,
                    WriteOperation::ApproveGoal,
                    &authorized,
                    &row,
                )
                .await?;
                pending((handle, state, caller), &row, &request, input.version).await?;
                let (_, review) = review_edits(
                    (handle.transaction(), state, caller),
                    (&authorized, &row, &request),
                    &input.edit,
                )
                .await?;
                Ok(review)
            },
        )
        .await
}

pub(super) async fn pending(
    (handle, state, caller): (OperationHandle<'_>, &LibraryState, &Caller),
    goal: &space_goal::Model,
    request: &space_person_request::Model,
    version: i64,
) -> Result<(), GoalError> {
    match request.status.as_str() {
        "pending" => {}
        "stale" => {
            return Err(super::confirm::stale_request_error_in(
                state,
                &request_label(request),
                request,
            ));
        }
        "withdrawn" => {
            return Err(super::confirm::withdrawn_in((handle, state, caller), request).await?);
        }
        _ => {
            return Err(
                super::confirm::decided_in((handle.transaction(), state, caller), request).await?,
            );
        }
    }
    if request.target_version != version {
        return Err(GoalError::ProposalVersionChanged {
            goal: change::goal_key(goal),
            given: version,
            current: request.target_version,
        });
    }
    if request.kind == "goal_change" {
        let saved = super::change_proposal::version(handle.transaction(), request).await?;
        if saved.base_terms_version != goal.terms_version {
            return Err(GoalError::ChangeStale {
                goal: change::goal_key(goal),
                current: goal.terms_version,
            });
        }
    }
    Ok(())
}

pub(super) async fn review_edits(
    context @ (tx, _, _): (&DatabaseTransaction, &LibraryState, &Caller),
    (space, goal, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
    edit: &GoalEdits,
) -> Result<(Option<Draft>, EditReview), GoalError> {
    let version = super::change_proposal::version(tx, request).await?;
    let Some(value) = version.draft else {
        return Ok((
            None,
            drop_review(context, goal, version.drop_reason.as_deref(), edit).await?,
        ));
    };
    let mut original: Draft = serde_json::from_value(value).map_err(anyhow::Error::from)?;
    change::merge_identities(tx, goal.id, &mut original).await?;
    let base = if request.kind == "goal_change" {
        Some(change::draft(tx, goal).await?)
    } else {
        None
    };
    let edited = apply_edits(
        context,
        (space, goal),
        original.clone(),
        base.as_ref(),
        (edit, context.1.read_time(), PersonLookup::ActiveDecider),
    )
    .await?;
    let edit_hash = draft_hash(request.target_version, &original, &edited)?;
    let preview = Box::pin(super::read::render_draft(context, goal, (space, &edited))).await?;
    let (difference, effects, requires_step_up) = if let Some(base) = base.as_ref() {
        let before = Box::pin(super::read::render(context, goal.clone(), space, None)).await?;
        (
            super::difference::named_lines(tx, &context.2.tenant_id, base, &edited).await?,
            super::change_proposal::effects(&before, &preview),
            super::difference::reworded(base, &edited),
        )
    } else {
        (super::proposal::lines(&preview), Vec::new(), false)
    };
    Ok((
        Some(edited),
        EditReview {
            title: Some(preview.title),
            difference,
            effects,
            preview: Some(Box::new(preview.health)),
            terms: Some(Box::new(preview.terms)),
            requires_step_up,
            edit_hash,
        },
    ))
}

async fn drop_review(
    context: (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    drop_reason: Option<&str>,
    edit: &GoalEdits,
) -> Result<EditReview, GoalError> {
    if edit.has_edits() {
        return Err(super::input::invalid(
            "edit",
            lorebay_messages::message!(messages, "core-validation-failed-goal-drop-edit"),
        ));
    }
    Ok(EditReview {
        title: None,
        difference: super::change_proposal::drop_lines(
            goal,
            drop_reason.ok_or(GoalError::NotFound)?,
        ),
        effects: super::change_proposal::drop_effects(context, goal).await?,
        preview: None,
        terms: None,
        requires_step_up: false,
        edit_hash: None,
    })
}

pub(super) async fn repeats_edits(
    context @ (tx, _, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    (space, goal, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
    input: &super::GoalApproval,
) -> Result<bool, GoalError> {
    caller.person()?;
    let repo = crate::repository::GoalProposalVersionRepository::builder()
        .connection(tx)
        .build();
    let original_version = repo
        .at_version(request.id, input.version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let approved = super::change_proposal::version(tx, request).await?;
    let approved_at = request
        .decided_at
        .unwrap_or(approved.written_at)
        .with_timezone(&Utc);
    let (Some(original), Some(approved)) = (original_version.draft, approved.draft) else {
        return Ok(false);
    };
    let mut original: Draft = serde_json::from_value(original).map_err(anyhow::Error::from)?;
    let mut approved: Draft = serde_json::from_value(approved).map_err(anyhow::Error::from)?;
    change::merge_identities(tx, goal.id, &mut original).await?;
    change::merge_identities(tx, goal.id, &mut approved).await?;
    let base = if request.kind == "goal_change" {
        Some(change::draft_at(tx, goal, original_version.base_terms_version).await?)
    } else {
        None
    };
    match apply_edits(
        context,
        (space, goal),
        original.clone(),
        base.as_ref(),
        (&input.edit, approved_at, PersonLookup::AnyInTenant),
    )
    .await
    {
        Ok(edited) => {
            Ok(canonical_draft(&original, &edited) == canonical_draft(&original, &approved))
        }
        Err(error) if error.problem().is_some() => Ok(false),
        Err(error) => Err(error),
    }
}

async fn apply_edits(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    mut draft: Draft,
    base: Option<&Draft>,
    (edit, now, lookup): (&GoalEdits, DateTime<Utc>, PersonLookup),
) -> Result<Draft, GoalError> {
    if !edit.has_edits() {
        return Ok(draft);
    }
    let limits = &state.settings().core.texts;
    let mut changes = edit.changes(draft.terms.version);
    super::input::validate_term_fields(&mut changes, now.date_naive(), limits, &draft.terms)?;
    let original_terms = draft.terms.clone();
    let original_checks = draft.checks.clone();
    change::change_terms(&mut draft.terms, caller, &changes);
    change::change_checks(
        (tx, limits, now, lookup),
        (caller, space),
        goal,
        &mut draft,
        changes,
    )
    .await?;
    if let Some(base) = base {
        change::preserve_draft_checks(base, Some(&original_checks), &mut draft)?;
    }
    if let Some(gates) = &edit.gates {
        let mut rows = draft
            .terms
            .gates
            .as_array()
            .cloned()
            .ok_or(GoalError::NotFound)?;
        change::change_gates(
            (tx, limits, lookup),
            (caller, space),
            goal,
            &mut rows,
            gates.clone(),
        )
        .await?;
        draft.terms.gates = json!(rows);
    }
    preserve_terms_words(&original_terms, &mut draft.terms)?;
    Ok(draft)
}

fn preserve_terms_words(
    original: &space_goal_terms::Model,
    edited: &mut space_goal_terms::Model,
) -> Result<(), GoalError> {
    preserve_words(&original.outcome, &mut edited.outcome)?;
    for (before, after) in [
        (&original.constraints, &mut edited.constraints),
        (&original.budget_words, &mut edited.budget_words),
    ] {
        if let (Some(before), Some(after)) = (before, after) {
            preserve_words(before, after)?;
        }
    }
    if let Some(gates) = edited.gates.as_array_mut() {
        for gate in gates {
            if let Some(before) = original
                .gates
                .as_array()
                .and_then(|gates| gates.iter().find(|before| before["id"] == gate["id"]))
            {
                preserve_words(&before["wording"], &mut gate["wording"])?;
            }
        }
    }
    Ok(())
}

fn preserve_words(original: &Value, edited: &mut Value) -> Result<(), GoalError> {
    if change::text_words(original)? == change::text_words(edited)? {
        edited.clone_from(original);
    }
    Ok(())
}

fn draft_hash(version: i64, original: &Draft, edited: &Draft) -> Result<Option<String>, GoalError> {
    let before = canonical_draft(original, original);
    let after = canonical_draft(original, edited);
    if before == after {
        return Ok(None);
    }
    Ok(Some(lorebay_types::sha256_hex(
        &canonical_json(&json!({"proposal_version":version, "draft":after}))
            .map_err(anyhow::Error::from)?,
    )))
}

fn canonical_draft(original: &Draft, draft: &Draft) -> Value {
    let t = &draft.terms;
    let checks: Vec<_> = draft.checks.iter().map(|c| json!({
        "check_id":original.checks.iter().any(|old| old.check_id == c.check_id).then_some(c.check_id),
        "number":draft.identities.iter().find(|id| id.id == c.check_id).map(|id| id.number),
        "wording":c.wording, "evidence_needed":c.evidence_needed, "kind":c.kind,
        "target_name":c.target_name, "target_unit":c.target_unit, "target_direction":c.target_direction,
        "target_baseline":c.target_baseline, "target_value":c.target_value, "decider_person_id":c.decider_person_id,
    })).collect();
    let gates: Vec<_> = t.gates.as_array().into_iter().flatten().map(|g| json!({
        "id":original.terms.gates.as_array().is_some_and(|old| old.iter().any(|old| old["id"] == g["id"])).then_some(&g["id"]),
        "wording":g["wording"], "person_id":g["person_id"],
    })).collect();
    json!({"title":t.title, "outcome":t.outcome, "constraints":t.constraints,
        "deadline":t.deadline, "period":t.period, "cadence":t.cadence,
        "budget_amount":t.budget_amount,"budget_unit":t.budget_unit,"budget_words":t.budget_words,
        "checks":checks,"gates":gates})
}
