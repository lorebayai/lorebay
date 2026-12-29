use super::*;

use sea_orm::sea_query::Query;
use sea_orm::{Condition, ExprTrait, Order, QueryOrder};

use crate::entity::{space_knowledge_proposal as proposal, space_request_relay as relay};
use crate::{LibraryState, WriteOperation};

/// The copy sentence for a successful relay, including a keyed repeat's current relay state.
/// `id` names the request, Knowledge proposal, goal, or exact task verdict for `operation`.
/// A person, an unavailable email channel or a decision with no live relay gets no sentence.
pub async fn relay_copy_say(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    id: &str,
) -> Result<Option<String>> {
    if !caller.is_agent() || !state.settings().relay_copy_email {
        return Ok(None);
    }
    let Some(filter) = relay_filter(operation, require_stored_id(id)?) else {
        return Ok(None);
    };
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let tenant = require_stored_id(&caller.tenant_id)?;
            if !live_reader(tx, caller, tenant).await? {
                return Ok(None);
            }
            let row = relay::Entity::find()
                .filter(relay::Column::TenantId.eq(tenant))
                .filter(relay::Column::PersonId.eq(require_stored_id(caller.person_id())?))
                .filter(
                    relay::Column::AgentId.eq(caller
                        .agent_id()
                        .ok_or_else(|| anyhow::anyhow!("Missing relaying agent"))?),
                )
                .filter(filter)
                .order_by_desc(relay::Column::CreatedAt)
                .one(tx)
                .await?;
            let Some(row) = row.filter(|row| row.voided_at.is_none()) else {
                return Ok(None);
            };
            let person = require_stored_id(caller.person_id())?;
            let states =
                super::relay::relay_not_me(tx, (tenant, person), from_ref(&row), state.settings())
                    .await?;
            let not_me = states.get(&row.id);
            if not_me.is_some_and(|state| state.state == "voided") {
                return Ok(None);
            }
            Ok(Some(
                if not_me.is_some_and(|state| state.state == "available") {
                    "Lorebay emails you a copy. Not you? Its link lets you take it back."
                } else {
                    "Lorebay emails you a copy."
                }
                .to_owned(),
            ))
        })
        .await
}

fn relay_filter(operation: WriteOperation, id: Uuid) -> Option<Condition> {
    use WriteOperation::{
        AcceptTask, AckGoal, AnswerGoal, AnswerRequest, ApproveGoal, ApprovePersonRequest,
        ApproveRequest, ConfirmGoal, DeclineGoal, DeclineRequest, DeclineTask, NotYetGoal,
        RejectPersonRequest, ReturnTask,
    };
    let filter = match operation {
        AnswerRequest | ApproveRequest | DeclineRequest => {
            let decision = Query::select()
                .column(request::Column::DecisionId)
                .from(request::Entity)
                .and_where(request::Column::Id.eq(id))
                .take();
            relay::Column::Id.in_subquery(decision)
        }
        ApprovePersonRequest | RejectPersonRequest => {
            let decision = Query::select()
                .column(proposal::Column::DecisionId)
                .from(proposal::Entity)
                .and_where(proposal::Column::Id.eq(id))
                .take();
            relay::Column::Id.in_subquery(decision)
        }
        AcceptTask | DeclineTask | ReturnTask => relay::Column::Id.eq(id),
        AckGoal | AnswerGoal => {
            let (column, act) = match operation {
                AckGoal => (request::Column::AcknowledgedDecisionId, "ack_goal"),
                _ => (request::Column::DecisionId, "answer_goal"),
            };
            let decisions = Query::select()
                .column(column)
                .from(request::Entity)
                .and_where(request::Column::GoalId.eq(id))
                .and_where(request::Column::Kind.eq("blocked_goal"))
                .take();
            relay::Column::Id
                .in_subquery(decisions)
                .and(relay::Column::Operation.eq(act))
        }
        ApproveGoal | DeclineGoal | ConfirmGoal | NotYetGoal => {
            let kinds: &[&str] = match operation {
                ApproveGoal | DeclineGoal => &["goal_proposal", "goal_change"],
                _ => &["achievement"],
            };
            let requests = Query::select()
                .column(request::Column::DecisionId)
                .from(request::Entity)
                .and_where(request::Column::GoalId.eq(id))
                .and_where(request::Column::Kind.is_in(kinds.iter().copied()))
                .and_where(request::Column::DecisionId.is_not_null())
                .order_by(request::Column::CreatedAt, Order::Desc)
                .limit(1)
                .take();
            relay::Column::Id.in_subquery(requests)
        }
        _ => return None,
    };
    Some(Condition::all().add(filter))
}
