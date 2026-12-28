use lorebay_messages::{Value as MessageValue, message};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::change::require_state;
use super::confirm::{decided, goal_relay_error, stale_request_error, withdrawn};
use super::input::{clean, deciding_person, invalid};
use super::pursuit::{PursuitTarget, enter, latest_row, update_goal};
use super::read::render;
use super::rounds::{PursuerAction, require_pursuer};
use super::{GoalError, GoalWrite, confirmation, health, requests};
use crate::domain::people::people_names;
use crate::domain::request_decide::{HoldAction, settle_or_take_back};
use crate::domain::request_relays::{RelayAct, RelayContext, RelayTarget, relay_context};
use crate::domain::stored::stored_id;
use crate::entity::{space_goal, space_person_request};
use crate::operation::object_refs;
use crate::{Caller, Write, WriteOperation, messages};

/// The person and the answer a pursuing agent needs.
#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalBlock {
    /// A non-Viewer person of this space, by ID or username.
    pub on: String,
    /// Exactly what that person needs to supply.
    pub needs: String,
}

/// A named person's answer to an open block.
#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalAnswer {
    /// The request ID or key; may be omitted when only one waits on the caller.
    pub request: Option<String>,
    /// The answer supplied to the pursuing agent.
    pub answer: String,
    /// The person's own words when their agent relays this answer.
    pub quote: Option<String>,
}

/// Blocks an active goal on a named person; only its pursuing agent may call.
pub async fn block_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    mut input: GoalBlock,
) -> Result<GoalWrite, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::BlockGoal).await?;
    require_state(write, &row).await?;
    let pursuit = require_pursuer(write, caller, (&row, PursuerAction::Blocks)).await?;
    let on = deciding_person(write.transaction(), caller, &space, Some(&input.on))
        .await
        .map_err(|error| match error {
            GoalError::DeciderNotAllowed(_) => invalid("on", error.message()),
            other => other,
        })?;
    clean(
        &mut input.needs,
        "needs",
        write.state().settings().core.texts.note,
    )?;
    let mut request = confirmation::new_request(write, caller, &row, (&[], row.revision)).await?;
    request.kind = "blocked_goal".into();
    request.waits_on = Some(on);
    request.blocking = true;
    request.prompt = Some(input.needs);
    request.values = None;
    confirmation::open(write, caller, request).await?;
    write.record_metadata(
        WriteOperation::BlockGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [].into(),
    );
    let now = health::now(write)?;
    let updated = update_goal(write, &row, Some(&pursuit.row), now).await?;
    let context = (write.transaction(), write.state(), caller);
    render(context, updated, &space, None).await
}

/// Answers a block directly or through the named person's permitted agent.
pub async fn answer_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    mut input: GoalAnswer,
) -> Result<GoalWrite, GoalError> {
    let (space, row) =
        super::confirm::lock_decided_goal(write, caller, target, WriteOperation::AnswerGoal)
            .await?;
    clean(
        &mut input.answer,
        "answer",
        write.state().settings().core.texts.note,
    )?;
    let mut request = requests::find_waiting(
        write,
        caller,
        &row,
        ("blocked_goal", input.request.as_deref()),
    )
    .await?;
    require_decider(write, caller, &request).await?;
    let now = health::now(write)?;
    settle_or_take_back(write, &mut request, now, HoldAction::Keep)
        .await
        .map_err(goal_relay_error)?;
    let relay_target = RelayTarget::Goal {
        goal: &row,
        request: Some(&request),
    };
    let relay = relay_context(
        write,
        caller,
        relay_target,
        (input.quote, RelayAct::AnswerGoal),
    )
    .await
    .map_err(goal_relay_error)?;
    if request.status == "resolved" && request.resolution_text.as_deref() == Some(&input.answer) {
        write.finish_without_record();
        let context = (write.transaction(), write.state(), caller);
        return render(context, row, &space, None).await;
    }
    match request.status.as_str() {
        "pending" => require_state(write, &row).await?,
        "stale" => return Err(stale_request_error(write, "the request", &request)),
        "withdrawn" => return Err(withdrawn(write, caller, &request).await?),
        _ => return Err(decided(write, caller, &request).await?),
    }
    record_answer(write, caller, &row, request, (input.answer, relay)).await?;
    let pursuit = latest_row(write, row.id).await?;
    let now = health::now(write)?;
    let updated = update_goal(write, &row, pursuit.as_ref(), now).await?;
    let context = (write.transaction(), write.state(), caller);
    render(context, updated, &space, None).await
}

async fn record_answer(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    request: space_person_request::Model,
    (answer, relay): (String, Option<RelayContext>),
) -> Result<(), GoalError> {
    let id = request.id;
    super::confirm::resolve(
        write,
        caller,
        (row, request),
        ("answer_goal", Some(answer), RelayAct::AnswerGoal),
        (relay.as_ref(), false),
    )
    .await?;
    requests::tell_pursuer(write, row, id, caller.person_id()).await?;
    write.record_metadata(
        WriteOperation::AnswerGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [].into(),
    );
    Ok(())
}

pub(super) async fn require_decider(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(), GoalError> {
    if row.waits_on.or(row.decided_by) == stored_id(caller.person_id()) {
        return Ok(());
    }
    let ids: Vec<_> = row
        .waits_on
        .or(row.decided_by)
        .map(|id| id.to_string())
        .into_iter()
        .collect();
    let names = people_names(write.transaction(), &caller.tenant_id, &ids).await?;
    let name = ids.first().and_then(|id| names.get(id));
    Err(GoalError::NotDecider(name.map_or_else(
        || message!(messages, "request-not-decider-waits-unnamed"),
        |name| {
            message!(
                messages,
                "request-not-decider-waits",
                decider = MessageValue::Text(name.clone())
            )
        },
    )))
}
