use crate::domain::person_request_events::request_event_metadata;
use crate::domain::person_requests::person_request_result;
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

use super::GoalError;
use super::change::{self, Draft};
use crate::domain::key::ItemRef;
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::{require_stored_id, stored_id};
use crate::entity::{space_goal, space_goal_proposal_version, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalProposalVersionRepository, GoalRepository, GoalTermsRepository,
    PersonRequestRepository,
};
use crate::{
    Caller, PersonRequestRevision, RevisedPersonRequest, SpaceAccessError, Write, WriteOperation,
    messages,
};

pub(in crate::domain) async fn revise(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    observed: &space_person_request::Model,
    revision: PersonRequestRevision,
) -> Result<(RevisedPersonRequest, crate::SpaceIdentity), crate::PersonRequestError> {
    revise_goal(write, caller, space, observed, revision)
        .await
        .map_err(|e| match e {
            GoalError::Access(e) => e.into(),
            GoalError::Caller(e) => e.into(),
            other => other.problem().map_or_else(
                || anyhow::Error::from(other).into(),
                |p| crate::PersonRequestError::Problem(Box::new(p)),
            ),
        })
}

async fn revise_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    observed: &space_person_request::Model,
    revision: PersonRequestRevision,
) -> Result<(RevisedPersonRequest, crate::SpaceIdentity), GoalError> {
    let (authorized, mut goal, mut request) = lock_revision(write, caller, space, observed).await?;
    let (input, mut draft) =
        revision_draft(write, caller, (&authorized, &goal, &request), revision).await?;
    request.target_version += 1;
    if request.kind == "goal_proposal" {
        goal = save_proposed(write, caller, &goal, &draft).await?;
        draft = change::draft(write.transaction(), &goal).await?;
        request.prompt = Some(format!("Proposed goal: {}", goal.title));
    }
    store(
        write,
        caller,
        (&goal, &request),
        (
            input.fields.drop.is_none().then_some(&draft),
            input.fields.drop.as_deref(),
            &input.rationale,
        ),
    )
    .await?;
    refresh(
        write,
        caller,
        (&authorized, &goal),
        &mut request,
        Some(&draft),
    )
    .await?;
    finish_revision(write, caller, (&authorized, &goal, &request)).await
}

fn no_fields() -> GoalError {
    super::input::invalid(
        "changes",
        lorebay_messages::message!(messages, "core-validation-failed-goal-change-required"),
    )
}

pub(super) async fn store(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, &space_person_request::Model),
    (draft, drop, rationale): (Option<&Draft>, Option<&str>, &str),
) -> Result<(), GoalError> {
    GoalProposalVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_proposal_version::ActiveModel {
            request_id: Set(request.id),
            version: Set(request.target_version),
            tenant_id: Set(goal.tenant_id),
            base_terms_version: Set(goal.terms_version),
            draft: Set(draft
                .map(serde_json::to_value)
                .transpose()
                .map_err(anyhow::Error::from)?),
            drop_reason: Set(drop.map(str::to_owned)),
            rationale: Set(rationale.into()),
            author_person_id: Set(require_stored_id(caller.person_id())?),
            author_agent_id: Set(request
                .reverses_decision
                .is_none()
                .then(|| caller.agent_id())
                .flatten()),
            written_at: Set(super::health::now(write)?.fixed_offset()),
        })
        .await?;
    Ok(())
}

pub(super) async fn refresh(
    write: &Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    request: &mut space_person_request::Model,
    draft: Option<&Draft>,
) -> Result<(), GoalError> {
    let saved = super::change_proposal::version(write.transaction(), request).await?;
    let mut values = if request.kind == "goal_proposal" {
        let preview = Box::pin(super::read::render(
            (write.transaction(), write.state(), caller),
            goal.clone(),
            space,
            None,
        ))
        .await?;
        json!({"lines":super::proposal::lines(&preview)})
    } else {
        let base = change::draft(write.transaction(), goal).await?;
        let lines = if let Some(reason) = saved.drop_reason.as_deref() {
            super::change_proposal::drop_lines(goal, reason)
        } else if let Some(draft) = draft {
            super::difference::named_lines(write.transaction(), &caller.tenant_id, &base, draft)
                .await?
        } else {
            Vec::new()
        };
        json!({"lines":lines,
            "requires_step_up":saved.drop_reason.is_none() && draft.is_some_and(|d| super::difference::reworded(&base, d)),
            "base_version":saved.base_terms_version,"rationale":saved.rationale,"drop_reason":saved.drop_reason})
    };
    if draft.is_some_and(|d| d.terms.edited) {
        values["edited"] = json!(true);
    }
    request.values = Some(values);
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(request.clone().into_active_model().reset_all())
        .await?;
    Ok(())
}

pub(super) async fn save_proposed(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    draft: &Draft,
) -> Result<space_goal::Model, GoalError> {
    let mut draft = draft.clone();
    if !caller.is_agent() {
        draft.terms.edited = true;
    }
    let original = change::draft(write.transaction(), goal).await?;
    if original.terms.decision_id.is_some() {
        change::next_version(write, caller, goal, &mut draft).await?;
        if !caller.is_agent() {
            draft.terms.edited = true;
            GoalTermsRepository::builder()
                .connection(write.transaction())
                .build()
                .update(draft.terms.clone().into_active_model().reset_all())
                .await?;
        }
    } else {
        rewrite_proposed(write, goal, &mut draft, original.terms.id).await?;
    }
    let mut active = goal.clone().into_active_model();
    active.title = Set(draft.terms.title);
    active.terms_version = Set(draft.terms.version);
    active.next_check_number = Set(draft.next_number.max(goal.next_check_number));
    active.revision = Set(goal.revision + 1);
    active.updated_at = Set(super::health::now(write)?.fixed_offset());
    Ok(GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?)
}

async fn lock_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    observed: &space_person_request::Model,
) -> Result<
    (
        AuthorizedSpace,
        space_goal::Model,
        space_person_request::Model,
    ),
    GoalError,
> {
    let id = observed.goal_id.ok_or(GoalError::NotFound)?.to_string();
    let (authorized, locked) = super::confirm::lock_goal_in(
        write,
        caller,
        super::PursuitTarget {
            path_space: Some(space),
            goal_id: &id,
        },
        WriteOperation::RevisePersonRequest,
    )
    .await?;
    let goal = locked.goal;
    let request = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            &goal.space_id.to_string(),
            ItemRef::Id(&observed.id.to_string()),
        )
        .await?
        .ok_or(GoalError::NotFound)?;
    if !caller.is_agent()
        || request.requester_agent_id != caller.agent_id()
        || Some(request.requested_by) != stored_id(caller.person_id())
        || request.reverses_decision.is_some()
    {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if authorized.role == crate::SpaceRole::Viewer {
        return Err(SpaceAccessError::GoalRoleRequired {
            space: authorized.space.name.clone(),
        }
        .into());
    }
    super::edit_review::pending(
        (write.handle(), write.state(), caller),
        &goal,
        &request,
        request.target_version,
    )
    .await?;
    Ok((authorized, goal, request))
}

async fn revision_draft(
    write: &Write<'_>,
    caller: &Caller,
    (authorized, goal, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
    mut revision: PersonRequestRevision,
) -> Result<(super::ProposedGoalChange, Draft), GoalError> {
    let fields = revision.goal.ok_or_else(no_fields)?;
    if revision.changes.is_some() || !revision.proposal_id.is_empty() {
        return Err(no_fields());
    }
    if fields.is_empty() {
        return Err(no_fields());
    }
    let current = super::change_proposal::version(write.transaction(), request).await?;
    if current.drop_reason.is_some() || fields.drop.is_some() {
        let terms = super::ProposedGoalFields {
            drop: None,
            ..fields.clone()
        };
        if !terms.is_empty() {
            return Err(super::input::invalid(
                "drop",
                lorebay_messages::message!(messages, "core-validation-failed-goal-drop-edit"),
            ));
        }
    }
    if let Some(rationale) = &mut revision.rationale {
        super::input::clean(
            rationale,
            "rationale",
            write.state().settings().core.texts.reason,
        )?;
    }
    let mut input = super::ProposedGoalChange {
        version: current.base_terms_version,
        rationale: revision
            .rationale
            .unwrap_or_else(|| current.rationale.clone()),
        fields,
    };
    if input.fields.drop.is_none() {
        input.fields.drop = current.drop_reason;
    }
    if request.kind == "goal_proposal" && input.fields.drop.is_some() {
        return Err(no_fields());
    }
    let mut initial: Draft = match current.draft {
        Some(value) => serde_json::from_value(value).map_err(anyhow::Error::from)?,
        None => change::draft(write.transaction(), goal).await?,
    };
    change::merge_identities(write.transaction(), goal.id, &mut initial).await?;
    let mut draft =
        super::propose_change::revise_draft(write, caller, (authorized, goal), initial, &mut input)
            .await?;
    if request.kind == "goal_change" {
        let base = change::draft(write.transaction(), goal).await?;
        change::preserve_draft_checks(&base, None, &mut draft)?;
    }
    Ok((input, draft))
}

async fn finish_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    (authorized, goal, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
) -> Result<(RevisedPersonRequest, crate::SpaceIdentity), GoalError> {
    write.record_kind_metadata(
        WriteOperation::RevisePersonRequest,
        crate::REQUEST_REVISED,
        &caller.tenant_id,
        (
            vec![object_refs("request", request.id, request.space_id)],
            request_event_metadata(request, crate::REQUEST_REVISED, false),
        ),
    );
    let result = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        Some(&goal.space_id.to_string()),
        ItemRef::Id(&request.id.to_string()),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok((
        RevisedPersonRequest {
            person_request: result,
            proposal_id: String::new(),
            was_outdated: false,
            removed: Vec::new(),
        },
        authorized.identity(write.handle()).await?,
    ))
}

async fn rewrite_proposed(
    write: &Write<'_>,
    goal: &space_goal::Model,
    draft: &mut Draft,
    terms_id: uuid::Uuid,
) -> Result<(), GoalError> {
    let existing = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal.id)
        .await?;
    GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(
            draft
                .identities
                .iter()
                .filter(|id| !existing.iter().any(|old| old.id == id.id))
                .cloned()
                .map(IntoActiveModel::into_active_model)
                .collect(),
        )
        .await?;
    draft.terms.id = terms_id;
    draft.terms.goal_id = goal.id;
    draft.terms.version = goal.terms_version;
    GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .update(draft.terms.clone().into_active_model().reset_all())
        .await?;
    crate::repository::GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_at_version(goal.id, goal.terms_version)
        .await?;
    let rows = draft
        .checks
        .iter_mut()
        .enumerate()
        .map(|(i, c)| {
            c.goal_id = goal.id;
            c.tenant_id = goal.tenant_id;
            c.version = goal.terms_version;
            c.position = i32::try_from(i).map_err(anyhow::Error::from)?;
            if c.wording_version == 0 {
                c.wording_version = goal.terms_version;
            }
            Ok(c.clone().into_active_model())
        })
        .collect::<Result<Vec<_>, anyhow::Error>>()?;
    crate::repository::GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(rows)
        .await?;
    Ok(())
}
