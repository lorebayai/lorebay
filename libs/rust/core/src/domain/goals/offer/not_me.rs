use lorebay_messages::{Message, Value, message};
use sea_orm::{ActiveModelTrait, IntoActiveModel};
use uuid::Uuid;

use super::{open_ownerships, transfer_owner, withdraw_offer, withdraw_owned_offers};
use crate::domain::goals::departure::goal_successor;
use crate::domain::people::people_names;
use crate::domain::request_not_me::{
    NotMeStep, apply_due_void, finish_preview_not_me, not_me_result, prepare_preview_not_me,
    record_void,
};
use crate::domain::stored::stored_id;
use crate::entity::space_goal;
use crate::entity::{space_person_request as request, space_request_relay as relay};
use crate::members::goal_departure_roster;
use crate::repository::{GoalRepository, PersonRequestRepository, RequestRelayRepository};
use crate::{
    Caller, DecidedRequest, NotMeRequestInput, PersonRequestError, PersonRequestTarget, Write,
    messages,
};

pub(in crate::domain) async fn not_me_offer(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    (recorded, step, input): (&relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<DecidedRequest, PersonRequestError> {
    let prep = prepare_preview_not_me(
        write,
        caller,
        target,
        (recorded, step, input.quote.as_deref(), "goal-offer"),
    )
    .await?;
    let (row, relay) = (prep.row, prep.relay);
    if row.kind != "ownership"
        || relay.request_id != Some(row.id)
        || (relay.operation == "accept_goal"
            && (row.status != "resolved" || row.decision_id != Some(relay.id)))
    {
        return Err(PersonRequestError::NotFound);
    }
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.goal_id.ok_or(PersonRequestError::NotFound)?.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let restore = restorable_owner(write, caller, (&goal, &row, &relay)).await?;
    let withdraw = relay.operation == "offer_goal" && row.status == "pending";
    let transfer = restore.filter(|to| *to != goal.owner_person_id);
    let preview = preview_lines(write, caller, (transfer, withdraw)).await?;
    let removed =
        finish_preview_not_me(write, caller, (&row, &relay, prep.sign_in), input, preview).await?;
    let mut parent = row.clone();
    if let Some(to) = transfer {
        transfer_owner(write, &goal, to, "acceptance_taken_back")
            .await
            .map_err(anyhow::Error::from)?;
        withdraw_owned_offers(write, &[goal.id]).await?;
    }
    if restore.is_some() {
        parent = reopen_offer(write, row.clone(), relay.person_id).await?;
    } else if withdraw {
        withdraw_offer(
            write,
            &row,
            crate::StoredReason::coded(
                "request_withdrawn.goal_offer",
                message!(messages, "request-withdrawn-goal-offer"),
            ),
        )
        .await?;
        parent = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(&row.id.to_string())
            .await?
            .ok_or(PersonRequestError::NotFound)?;
    }
    let at = write.now_millis()?;
    record_void(write, caller, (&row, &parent), (relay, at)).await?;
    not_me_result(write, caller, &parent, removed).await
}

async fn preview_lines(
    write: &Write<'_>,
    caller: &Caller,
    (restore, withdraw): (Option<Uuid>, bool),
) -> Result<Vec<Message>, PersonRequestError> {
    let mut preview = Vec::new();
    if let Some(to) = restore {
        let names = people_names(write.transaction(), &caller.tenant_id, &[to.to_string()]).await?;
        let name = names
            .get(&to.to_string())
            .ok_or(PersonRequestError::NotFound)?;
        preview.push(message!(
            messages,
            "goal-offer-restore-preview",
            person = Value::Text(name.clone())
        ));
    }
    if withdraw {
        preview.push(message!(messages, "goal-offer-withdraw-preview"));
    }
    Ok(preview)
}

async fn restorable_owner(
    write: &Write<'_>,
    caller: &Caller,
    (goal, row, relay): (&space_goal::Model, &request::Model, &relay::Model),
) -> Result<Option<Uuid>, PersonRequestError> {
    let acceptance = relay.operation == "accept_goal"
        && goal.state == "active"
        && Some(goal.owner_person_id) == row.decided_by
        && goal.passed_at == row.decided_at
        && goal.passed_cause.as_deref() == Some("accepted");
    let restore = if acceptance {
        let roster = goal_departure_roster(
            write.state(),
            write.transaction(),
            &caller.tenant_id,
            &[goal.space_id],
            (None, None),
        )
        .await?;
        let previous = row
            .values
            .as_ref()
            .and_then(|v| v["previous_owner"].as_str())
            .and_then(stored_id);
        Some(
            match previous.filter(|id| {
                roster
                    .iter()
                    .any(|m| m.account_id == *id && m.role != "viewer")
            }) {
                Some(id) => id,
                None => goal_successor(&roster, goal.space_id, None)?,
            },
        )
    } else {
        None
    };
    Ok(restore)
}

pub(in crate::domain) async fn reopen_offer(
    write: &mut Write<'_>,
    mut row: request::Model,
    actor: Uuid,
) -> Result<request::Model, PersonRequestError> {
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.goal_id.ok_or(PersonRequestError::NotFound)?.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if goal.state != "active" {
        return Ok(row);
    }
    let offer_voided = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .voided_for_requests(row.tenant_id, &[row.id])
        .await?
        .iter()
        .any(|relay| relay.operation == "offer_goal");
    if offer_voided
        || open_ownerships(write, &goal)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .any(|other| other.id != row.id)
        || goal.owner_person_id == actor
    {
        row.status = "withdrawn".into();
        row.waits_on = None;
        crate::StoredReason::set_request(
            &if offer_voided {
                crate::StoredReason::coded(
                    "request_withdrawn.goal_offer",
                    message!(messages, "request-withdrawn-goal-offer"),
                )
            } else {
                crate::StoredReason::coded(
                    "request_withdrawn.goal_offer_superseded",
                    message!(messages, "request-withdrawn-goal-offer-superseded"),
                )
            },
            &mut row,
        );
    } else {
        apply_due_void(&mut row, actor);
    }
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?)
}
