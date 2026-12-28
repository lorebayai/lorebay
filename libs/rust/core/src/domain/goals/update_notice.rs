use jiff::{Timestamp, tz::TimeZone};
use uuid::Uuid;

use super::GoalError;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::space_access::check_active_person;
use crate::domain::stored::require_stored_id;
use crate::repository::GoalPeriodRepository;
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState, OperationHandle,
    TargetKind,
};

/// A due goal's stable ID and the reminder the agent reads.
#[derive(Clone, Debug, serde::Serialize, utoipa::ToSchema, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalUpdateDue {
    /// The ID to give add_goal_update, including when spaces share a G key.
    #[schema(value_type=String,format="uuid")]
    pub goal_id: uuid::Uuid,
    /// The reminder, repeated until the agent posts the update.
    pub words: String,
}

/// The goal updates due today, repeated until the agent posts them.
pub async fn goal_updates_due(
    state: &LibraryState,
    caller: &Caller,
) -> Result<Vec<GoalUpdateDue>, GoalError> {
    let Some(agent) = caller.agent_id() else {
        return Ok(Vec::new());
    };
    state
        .run_read(caller, "list_goals", CallTarget::None, async |handle| {
            read_updates_due(state, handle, caller, agent).await
        })
        .await
}

pub(in crate::domain) async fn goal_updates_due_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<Vec<GoalUpdateDue>, GoalError> {
    let Some(agent) = caller.agent_id() else {
        return Ok(Vec::new());
    };
    let allowance = state
        .allow_call(
            handle.transaction(),
            &CallContext {
                caller,
                operation: CallOperation::Read("list_goals"),
                target: CallTarget::None,
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?;
    if allowance.is_err() {
        return Ok(Vec::new());
    }
    read_updates_due(state, handle, caller, agent).await
}

async fn read_updates_due(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    agent: Uuid,
) -> Result<Vec<GoalUpdateDue>, GoalError> {
    check_active_person(handle, caller).await?;
    let periods = GoalPeriodRepository::builder()
        .connection(handle.transaction())
        .build()
        .due_for_agent(
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(caller.person_id())?,
            agent,
        )
        .await?;
    let ids = periods.iter().map(|(id, _, _, _)| *id).collect::<Vec<_>>();
    let rests = super::requests::rest_until(handle.transaction(), &ids, state.read_time()).await?;
    let periods = periods
        .into_iter()
        .filter(|(id, _, _, _)| !rests.contains_key(id))
        .collect::<Vec<_>>();
    let keys = periods
        .iter()
        .map(|(id, _, _, _)| id.to_string())
        .collect::<Vec<_>>();
    let calls = keys
        .iter()
        .map(|key| {
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read("get_goal"))
                .target(CallTarget::Object(TargetKind::Goal, key))
                .build()
        })
        .collect::<Vec<_>>();
    let allowed = state
        .allow_caller_policy_batch(handle.transaction(), &calls)
        .await?;
    let mut notices = Vec::new();
    for ((goal_id, number, due, zone), allowed) in periods.into_iter().zip(allowed) {
        if !matches!(allowed, Allowance::Allowed) {
            continue;
        }
        let start = Timestamp::from_millisecond(due.timestamp_millis())
            .map_err(anyhow::Error::from)?
            .to_zoned_datetime(TimeZone::get(&zone).map_err(anyhow::Error::from)?)
            .start_of_day()
            .map_err(anyhow::Error::from)?
            .timestamp()
            .as_millisecond();
        if state.read_time().timestamp_millis() >= start {
            notices.push(GoalUpdateDue {
                goal_id,
                words: format!(
                    "{}'s update is due {}.",
                    format_key(KeyKind::Goal, number),
                    super::update_reads::date_in_zone(due, &zone)?
                ),
            });
        }
    }
    Ok(notices)
}
