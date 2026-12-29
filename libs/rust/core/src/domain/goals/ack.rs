use lorebay_http::ApiTime;
use lorebay_messages::message;
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;

use super::block::require_decider;
use super::change::require_state;
use super::confirm::{
    decided, goal_relay_error, lock_decided_goal, stale_request_error, withdrawn,
};
use super::input::invalid;
use super::pursuit::{PursuitTarget, latest_row, update_goal};
use super::read::render;
use super::{GoalError, GoalWrite, health, requests};
use crate::domain::id::primary_key;
use crate::domain::request_decide::{HoldAction, event_parts, settle_or_take_back};
use crate::domain::request_not_me::{
    NotMeStep, finish_preview_not_me, not_me_result, prepare_preview_not_me, record_void,
};
use crate::domain::request_relays::{RelayAct, RelayContext, RelayTarget, relay_context};
use crate::entity::{space_goal, space_person_request, space_request_relay};
use crate::repository::PersonRequestRepository;
use crate::{
    Caller, DecidedRequest, NotMeRequestInput, PersonRequestError, PersonRequestTarget,
    REQUEST_ACKNOWLEDGED, Write, WriteOperation, messages,
};

/// The promised answer time for an open Blocked goal request.
#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalAcknowledgement {
    /// Request key or ID; omit when only one waits on the caller.
    pub request: Option<String>,
    /// An RFC 3339 UTC time with milliseconds, strictly in the future.
    pub by: ApiTime,
    /// The person's own words when their agent relays this promise.
    pub quote: Option<String>,
}

/// Acknowledges a block without answering it, replacing its previous promised time.
pub async fn ack_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalAcknowledgement,
) -> Result<GoalWrite, GoalError> {
    let (space, row) = lock_decided_goal(write, caller, target, WriteOperation::AckGoal).await?;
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
    match request.status.as_str() {
        "pending" => require_state(write, &row).await?,
        "stale" => return Err(stale_request_error(write, "the request", &request)),
        "withdrawn" => return Err(withdrawn(write, caller, &request).await?),
        _ => return Err(decided(write, caller, &request).await?),
    }
    if input.by.0 <= now {
        return Err(invalid("by", message!(messages, "goal-ack-future")));
    }
    let target = RelayTarget::Goal {
        goal: &row,
        request: Some(&request),
    };
    let relay = relay_context(write, caller, target, (input.quote, RelayAct::AckGoal))
        .await
        .map_err(goal_relay_error)?;
    request.acknowledged_for = Some(input.by.0.fixed_offset());
    record_ack(write, caller, (&row, request), relay).await?;
    let pursuit = latest_row(write, row.id).await?;
    let updated = update_goal(write, &row, pursuit.as_ref(), now).await?;
    render(
        (write.transaction(), write.state(), caller),
        updated,
        &space,
        None,
    )
    .await
}

async fn record_ack(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, mut request): (&space_goal::Model, space_person_request::Model),
    relay: Option<RelayContext>,
) -> Result<(), GoalError> {
    request.acknowledged_decision_id = None;
    if let Some(relay) = relay {
        let decision = primary_key();
        relay
            .record(
                write,
                caller,
                RelayTarget::Goal {
                    goal,
                    request: Some(&request),
                },
                (None, decision, RelayAct::AckGoal, None, None),
            )
            .await
            .map_err(goal_relay_error)?;
        request.acknowledged_decision_id = Some(decision);
    }
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(request.clone().into_active_model().reset_all())
        .await?;
    let (refs, mut metadata) = event_parts(&request, "pending");
    metadata.insert("by".into(), json!(request.acknowledged_for));
    if let Some(decision) = request.acknowledged_decision_id {
        metadata.insert("decision".into(), json!(decision));
        metadata.insert("recorded_for".into(), json!(caller.person_id()));
    }
    write.record_kind_metadata(
        WriteOperation::AckGoal,
        REQUEST_ACKNOWLEDGED,
        &caller.tenant_id,
        (refs, metadata),
    );
    requests::tell_pursuer(write, goal, request.id, caller.person_id()).await?;
    Ok(())
}

pub(in crate::domain) async fn not_me_ack(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    (recorded, step, input): (&space_request_relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<DecidedRequest, PersonRequestError> {
    let mut prep = prepare_preview_not_me(
        write,
        caller,
        target,
        (recorded, step, input.quote.as_deref(), "acknowledgment"),
    )
    .await?;
    let removed = finish_preview_not_me(
        write,
        caller,
        (&prep.row, &prep.relay, prep.sign_in),
        input,
        Vec::new(),
    )
    .await?;
    let before = prep.row.clone();
    if prep.row.status == "pending" && prep.row.acknowledged_decision_id == Some(prep.relay.id) {
        prep.row.acknowledged_for = None;
        prep.row.acknowledged_decision_id = None;
        prep.row = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(prep.row.into_active_model().reset_all())
            .await?;
        if let Some(goal) = prep.row.goal_id {
            super::pursuit::refresh_reopened_many(write, &[goal]).await?;
        }
    }
    let at = write.now_millis()?;
    record_void(write, caller, (&before, &prep.row), (prep.relay, at)).await?;
    not_me_result(write, caller, &prep.row, removed).await
}
