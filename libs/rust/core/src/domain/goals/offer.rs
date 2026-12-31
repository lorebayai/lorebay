use std::collections::{BTreeMap, HashMap, HashSet};

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change::require_state;
use super::confirm::{
    decided, goal_relay_error, lock_decided_goal, resolve, stale_request_error, withdrawn,
};
use super::input::deciding_person;
use super::pursuit::PursuitTarget;
use super::read::render;
use super::{DeciderRefusal, GoalError, GoalWrite, confirmation, requests};
use crate::domain::id::primary_key;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::request_decide::{HoldAction, settle_or_take_back, withdraw_offer_rows};
use crate::domain::request_relays::{RelayAct, RelayContext, RelayTarget, relay_context};
use crate::domain::request_routing::pass_goal_owner_requests;
use crate::domain::short_links::{LinkKind, reserve_link_token};
use crate::domain::space_access::{AuthorizedSpace, WRITE_ROLES, check_space_membership};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{space, space_goal, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    GoalRepository, MemberRepository, PersonRequestRepository, SpaceRepository,
};
use crate::{
    Caller, GOAL_OFFER_DECLINED, GOAL_OFFERED, GOAL_OWNER_CHANGED, SpaceRole, Write,
    WriteOperation, messages,
};

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalOffer {
    /// A non-Viewer person of the space, by ID or username.
    pub to: String,
    pub quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalAccept {
    pub request: Option<String>,
    pub quote: Option<String>,
}

/// Offers an active goal without changing its owner until acceptance.
pub async fn offer_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalOffer,
) -> Result<GoalWrite, GoalError> {
    let (space, row) = lock_decided_goal(write, caller, target, WriteOperation::OfferGoal).await?;
    open_offer(write, caller, (&space, &row), input).await?;
    render(
        (write.transaction(), write.state(), caller),
        row,
        &space,
        None,
    )
    .await
}

/// Opens Ownership offers inside an already-locked space write without taking new locks.
pub(crate) async fn offer_goals_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    offers: &[(Uuid, Uuid)],
) -> Result<(), GoalError> {
    if offers.is_empty() {
        return Ok(());
    }
    super::confirm::reject_person_quote(caller, None)?;
    let space = check_space_membership(
        write.access(),
        caller,
        &space_id.to_string(),
        WRITE_ROLES,
        false,
    )
    .await?;
    let (sorted, goal_ids) = sort_unique_offer_goals(offers)?;
    let goals = load_and_check_offer_goals(write, caller, &space, &goal_ids).await?;
    validate_offer_recipients(write.transaction(), caller, &space, &sorted).await?;
    for &(goal_id, to) in &sorted {
        if to == goals[&goal_id].owner_person_id {
            return Err(GoalError::OfferNotAllowed(message!(
                messages,
                "goal-offer-already-owner"
            )));
        }
    }
    ensure_no_open_ownerships(write, &goal_ids, &sorted).await?;
    let prepared = sorted
        .into_iter()
        .map(|(goal_id, to)| PreparedOffer {
            goal: &goals[&goal_id],
            to,
            quote: None,
        })
        .collect();
    open_offers(write, caller, &space, prepared).await
}

fn sort_unique_offer_goals(
    offers: &[(Uuid, Uuid)],
) -> Result<(Vec<(Uuid, Uuid)>, Vec<Uuid>), GoalError> {
    let mut sorted = offers.to_vec();
    sorted.sort_by_key(|(goal_id, _)| *goal_id);
    let mut seen = HashSet::with_capacity(sorted.len());
    let mut goal_ids = Vec::with_capacity(sorted.len());
    for &(goal_id, _) in &sorted {
        if !seen.insert(goal_id) {
            return Err(GoalError::OfferNotAllowed(message!(
                messages,
                "goal-offer-already-open"
            )));
        }
        goal_ids.push(goal_id);
    }
    Ok((sorted, goal_ids))
}

async fn load_and_check_offer_goals(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    goal_ids: &[Uuid],
) -> Result<HashMap<Uuid, space_goal::Model>, GoalError> {
    let goals = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(goal_ids)
        .await?
        .into_iter()
        .map(|goal| (goal.id, goal))
        .collect::<HashMap<_, _>>();
    for &goal_id in goal_ids {
        let goal = goals
            .get(&goal_id)
            .filter(|goal| goal.space_id == space.space.id)
            .ok_or(GoalError::NotFound)?;
        require_offerer(caller, space, goal)?;
        require_state(write, goal).await?;
    }
    Ok(goals)
}

async fn validate_offer_recipients(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    offers: &[(Uuid, Uuid)],
) -> Result<(), GoalError> {
    let roster = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_space(&caller.tenant_id, &space.space.id.to_string())
        .await?;
    let roles: HashMap<Uuid, &str> = roster
        .iter()
        .map(|row| (row.account_id, row.role.as_str()))
        .collect();
    let mut agents: Option<HashSet<Uuid>> = None;
    let mut checked = HashSet::new();
    for &(_, to) in offers {
        if !checked.insert(to) {
            continue;
        }
        match roles.get(&to).copied() {
            Some("viewer") => {
                return Err(GoalError::OfferNotAllowed(message!(
                    messages,
                    "goal-offer-non-viewer",
                    space = MessageValue::Text(space.space.name.clone())
                )));
            }
            Some(_) => {}
            None => {
                let space_agents = match &agents {
                    Some(set) => set,
                    None => {
                        let set = MemberRepository::builder()
                            .connection(tx)
                            .build()
                            .agents_in_spaces(&[space.space.id])
                            .await?
                            .into_iter()
                            .filter_map(|row| row.agent_id)
                            .collect();
                        agents.insert(set)
                    }
                };
                if space_agents.contains(&to) {
                    return Err(GoalError::OfferNotAllowed(message!(
                        messages,
                        "goal-offer-person-only"
                    )));
                }
                return Err(GoalError::OfferNotAllowed(message!(
                    messages,
                    "goal-offer-member-only",
                    space = MessageValue::Text(space.space.name.clone())
                )));
            }
        }
    }
    Ok(())
}

async fn ensure_no_open_ownerships(
    write: &Write<'_>,
    goal_ids: &[Uuid],
    sorted: &[(Uuid, Uuid)],
) -> Result<(), GoalError> {
    let now = super::health::now(write)?;
    let reopened =
        super::reopened_gates(write.transaction(), super::GateScope::Goals(goal_ids), now).await?;
    let open_goals: HashSet<Uuid> = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_for_goals(goal_ids, now, &reopened)
        .await?
        .into_iter()
        .filter(|row| row.kind == "ownership")
        .filter_map(|row| row.goal_id)
        .collect();
    for &(goal_id, _) in sorted {
        if open_goals.contains(&goal_id) {
            return Err(GoalError::OfferNotAllowed(message!(
                messages,
                "goal-offer-already-open"
            )));
        }
    }
    Ok(())
}

pub(super) fn require_offerer(
    caller: &Caller,
    space: &AuthorizedSpace,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    if stored_id(caller.person_id()) == Some(goal.owner_person_id)
        || matches!(space.role, SpaceRole::Owner | SpaceRole::Admin)
    {
        Ok(())
    } else {
        Err(GoalError::RoleNotAllowed(message!(
            messages,
            "goal-offer-owner-only"
        )))
    }
}

struct PreparedOffer<'a> {
    goal: &'a space_goal::Model,
    to: Uuid,
    quote: Option<String>,
}

pub(super) async fn open_offer(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    input: GoalOffer,
) -> Result<(), GoalError> {
    require_offerer(caller, space, goal)?;
    require_state(write, goal).await?;
    super::confirm::reject_person_quote(caller, input.quote.as_deref())?;
    let to = offer_recipient(write, caller, (space, goal), &input.to).await?;
    open_offers(
        write,
        caller,
        space,
        vec![PreparedOffer {
            goal,
            to,
            quote: input.quote,
        }],
    )
    .await
}

async fn open_offers(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    offers: Vec<PreparedOffer<'_>>,
) -> Result<(), GoalError> {
    if offers.is_empty() {
        return Ok(());
    }
    let requests = build_ownership_requests(write, caller, space, &offers).await?;
    let mut relays = Vec::with_capacity(offers.len());
    for (offer, request) in offers.into_iter().zip(&requests) {
        let relay = if caller.is_agent() {
            let target = RelayTarget::Goal {
                goal: offer.goal,
                request: Some(request),
            };
            relay_context(write, caller, target, (offer.quote, RelayAct::OfferGoal))
                .await
                .map_err(goal_relay_error)?
        } else {
            // Person callers cannot attach a quote (checked by reject_person_quote)
            // and a brand-new uninserted request cannot have a voided relay click.
            None
        };
        relays.push((offer.goal, relay));
    }
    confirmation::open_many(write, caller, &requests).await?;
    for ((goal, relay), request) in relays.into_iter().zip(&requests) {
        record_offer(write, caller, (goal, request), relay.as_ref()).await?;
    }
    Ok(())
}

async fn build_ownership_requests(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    offers: &[PreparedOffer<'_>],
) -> Result<Vec<space_person_request::Model>, GoalError> {
    let count = i64::try_from(offers.len()).map_err(|_| anyhow::anyhow!("Too many goal offers"))?;
    let first_number = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .take_numbers(
            &space.space.id.to_string(),
            space::Column::NextPersonRequestNumber,
            count,
        )
        .await?;
    let requested_by = require_stored_id(caller.person_id())?;
    let now = stored_time(write.now_millis()?)?;
    let tries = write.state().settings().core.short_link_tries;
    let mut requests = Vec::with_capacity(offers.len());
    for (index, offer) in offers.iter().enumerate() {
        let offset = i64::try_from(index).map_err(|_| anyhow::anyhow!("Too many goal offers"))?;
        // Random link tokens are reserved one row at a time because each reservation
        // retries on short_links unique-key collision.
        let link_token = reserve_link_token(write.transaction(), LinkKind::Request, tries).await?;
        let mut request = confirmation::new_request_model(
            offer.goal,
            offer.goal.revision,
            confirmation::RequestOpening::builder()
                .id(primary_key())
                .number(first_number + offset)
                .link_token(link_token)
                .requested_by(requested_by)
                .requester_agent_id(None)
                .created_at(now)
                .build(),
        );
        request.kind = "ownership".into();
        request.waits_on = Some(offer.to);
        request.prompt = Some(offer.goal.title.clone());
        requests.push(request);
    }
    Ok(requests)
}

async fn record_offer(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, &space_person_request::Model),
    relay: Option<&RelayContext>,
) -> Result<(), GoalError> {
    let target = RelayTarget::Goal {
        goal,
        request: Some(request),
    };
    let decision = primary_key();
    let mut metadata = [
        ("request".into(), json!(request.id)),
        ("to".into(), json!(request.waits_on)),
    ]
    .into_iter()
    .collect::<BTreeMap<_, _>>();
    if let Some(relay) = relay {
        relay
            .record(
                write,
                caller,
                target,
                (None, decision, RelayAct::OfferGoal, None, None),
            )
            .await
            .map_err(goal_relay_error)?;
        metadata.insert("decision".into(), json!(decision));
        metadata.insert("recorded_for".into(), json!(request.requested_by));
    }
    write.record_kind_metadata(
        write
            .current_operation()
            .ok_or_else(|| anyhow::anyhow!("Missing offer operation"))?,
        GOAL_OFFERED,
        &caller.tenant_id,
        (vec![goal_refs(goal)], metadata),
    );
    Ok(())
}

fn goal_refs(goal: &space_goal::Model) -> crate::Refs {
    let mut refs = object_refs("goal", goal.id, Some(goal.space_id));
    if let Some(record) = refs.record.as_mut() {
        record.key = Some(super::change::goal_key(goal));
    }
    refs
}

async fn offer_recipient(
    write: &Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    reference: &str,
) -> Result<Uuid, GoalError> {
    let to = deciding_person(write.transaction(), caller, space, Some(reference))
        .await
        .map_err(|error| match error {
            GoalError::DeciderNotAllowed(refusal) => GoalError::OfferNotAllowed(match refusal {
                DeciderRefusal::Agent => message!(messages, "goal-offer-person-only"),
                DeciderRefusal::NotMember { space } => message!(
                    messages,
                    "goal-offer-member-only",
                    space = MessageValue::Text(space)
                ),
                DeciderRefusal::Viewer { space } => message!(
                    messages,
                    "goal-offer-non-viewer",
                    space = MessageValue::Text(space)
                ),
            }),
            other => other,
        })?;
    if to == goal.owner_person_id {
        return Err(GoalError::OfferNotAllowed(message!(
            messages,
            "goal-offer-already-owner"
        )));
    }
    if open_ownership(write, goal).await?.is_some() {
        return Err(GoalError::OfferNotAllowed(message!(
            messages,
            "goal-offer-already-open"
        )));
    }
    Ok(to)
}

/// Accepts the offer waiting on the caller, preserving checks and the current due time.
pub async fn accept_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalAccept,
) -> Result<GoalWrite, GoalError> {
    let (space, goal) =
        lock_decided_goal(write, caller, target, WriteOperation::AcceptGoal).await?;
    if space.role == SpaceRole::Viewer {
        return Err(GoalError::OfferNotAllowed(message!(
            messages,
            "goal-offer-viewer"
        )));
    }
    super::lock_gate_approval_tasks(write.transaction(), goal.id).await?;
    let request = requests::find_waiting(
        write,
        caller,
        &goal,
        ("ownership", input.request.as_deref()),
    )
    .await?;
    decide_offer(
        write,
        caller,
        (&space, &goal, request),
        (true, None, input.quote),
    )
    .await
}

pub(super) async fn declining_request(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (reference, version): (Option<&str>, Option<i64>),
) -> Result<Option<space_person_request::Model>, GoalError> {
    if reference.is_none()
        && version.is_some()
        && stored_id(caller.person_id()) == Some(goal.owner_person_id)
    {
        return Ok(None);
    }
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let row = if let Some(reference) = reference {
        repo.locked(
            &goal.space_id.to_string(),
            ItemRef::parse(KeyKind::Request, reference),
        )
        .await?
        .filter(|r| r.goal_id == Some(goal.id))
    } else {
        let own = repo
            .decision_for_goal(
                goal.id,
                require_stored_id(caller.person_id())?,
                &["goal_proposal", "goal_change", "ownership"],
            )
            .await?;
        match own {
            Some(row) if row.kind == "ownership" => Some(row),
            _ if stored_id(caller.person_id()) != Some(goal.owner_person_id) => {
                open_ownership(write, goal).await?
            }
            _ => None,
        }
    };
    let Some(row) = row.filter(|r| r.kind == "ownership") else {
        return Ok(None);
    };
    Ok(repo
        .locked(&goal.space_id.to_string(), ItemRef::Id(&row.id.to_string()))
        .await?)
}

pub(super) async fn decide_offer(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal, mut request): (
        &AuthorizedSpace,
        &space_goal::Model,
        space_person_request::Model,
    ),
    (accept, reason, quote): (bool, Option<String>, Option<String>),
) -> Result<GoalWrite, GoalError> {
    super::block::require_decider(write, caller, &request).await?;
    let now = super::health::now(write)?;
    settle_or_take_back(write, &mut request, now, HoldAction::Keep)
        .await
        .map_err(goal_relay_error)?;
    let (decision, act) = if accept {
        ("accept_goal", RelayAct::AcceptGoal)
    } else {
        ("decline_goal", RelayAct::DeclineGoal)
    };
    check_decision(
        write,
        caller,
        (space, goal, &request),
        (decision, reason.as_deref()),
    )
    .await?;
    super::confirm::reject_person_quote(caller, quote.as_deref())?;
    let target = RelayTarget::Goal {
        goal,
        request: Some(&request),
    };
    let relay = relay_context(write, caller, target, (quote, act))
        .await
        .map_err(goal_relay_error)?;
    if request.status == "resolved" {
        write.finish_without_record();
        return render(
            (write.transaction(), write.state(), caller),
            goal.clone(),
            space,
            None,
        )
        .await;
    }
    commit_decision(
        write,
        caller,
        (goal, request),
        (accept, reason),
        relay.as_ref(),
    )
    .await?;
    let row = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&goal.id.to_string())
        .await?
        .ok_or(GoalError::NotFound)?;
    render(
        (write.transaction(), write.state(), caller),
        row,
        space,
        None,
    )
    .await
}

async fn commit_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, mut request): (&space_goal::Model, space_person_request::Model),
    (accept, reason): (bool, Option<String>),
    relay: Option<&RelayContext>,
) -> Result<(), GoalError> {
    let to = require_stored_id(caller.person_id())?;
    let (offerer, owner) = (request.requested_by, goal.owner_person_id);
    if accept {
        request.values = Some(json!({"previous_owner": owner}));
        transfer_owner(write, goal, to, "accepted").await?;
    }
    resolve(
        write,
        caller,
        (goal, request),
        (
            if accept {
                "accept_goal"
            } else {
                "decline_goal"
            },
            reason,
            if accept {
                RelayAct::AcceptGoal
            } else {
                RelayAct::DeclineGoal
            },
        ),
        (relay, false),
    )
    .await?;
    if !accept {
        write.record_kind_metadata(
            WriteOperation::DeclineGoal,
            GOAL_OFFER_DECLINED,
            &caller.tenant_id,
            (
                vec![goal_refs(goal)],
                [("recipients".into(), json!([offerer, owner]))].into(),
            ),
        );
    }
    Ok(())
}

async fn check_decision(
    write: &Write<'_>,
    caller: &Caller,
    (space, goal, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
    (decision, reason): (&str, Option<&str>),
) -> Result<(), GoalError> {
    if request.status == "pending" {
        require_state(write, goal).await?;
        if space.role == SpaceRole::Viewer {
            return Err(GoalError::OfferNotAllowed(message!(
                messages,
                "goal-offer-viewer"
            )));
        }
    } else if request.status != "resolved"
        || request.resolution_decision.as_deref() != Some(decision)
        || request.resolution_text.as_deref() != reason
    {
        return Err(match request.status.as_str() {
            "stale" => stale_request_error(write, "the request", request),
            "withdrawn" => withdrawn(write, caller, request).await?,
            _ => decided(write, caller, request).await?,
        });
    }
    Ok(())
}

pub(super) async fn open_ownerships(
    write: &Write<'_>,
    goal: &space_goal::Model,
) -> Result<Vec<space_person_request::Model>, GoalError> {
    let now = super::health::now(write)?;
    let reopened = super::reopened_gates(
        write.transaction(),
        super::GateScope::Goals(&[goal.id]),
        now,
    )
    .await?;
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_on_goal(goal.id, now, &reopened)
        .await?
        .into_iter()
        .filter(|row| row.kind == "ownership")
        .collect())
}

pub(super) async fn open_ownership(
    write: &Write<'_>,
    goal: &space_goal::Model,
) -> Result<Option<space_person_request::Model>, GoalError> {
    Ok(requests::first_pending(open_ownerships(write, goal).await?))
}

pub(super) async fn transfer_owner(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
    to: Uuid,
    cause: &str,
) -> Result<(), GoalError> {
    let now = stored_time(write.now_millis()?)?;
    GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .pass_owner(&[goal.id], (to, goal.owner_person_id), cause, now)
        .await?;
    pass_goal_owner_requests(write, goal, to).await?;
    write.record_kind_metadata(
        write
            .current_operation()
            .ok_or_else(|| anyhow::anyhow!("Missing owner transfer operation"))?,
        GOAL_OWNER_CHANGED,
        &goal.tenant_id.to_string(),
        (
            vec![goal_refs(goal)],
            [
                ("from".into(), json!(goal.owner_person_id)),
                ("to".into(), json!(to)),
                ("cause".into(), json!(cause)),
            ]
            .into(),
        ),
    );
    Ok(())
}

mod not_me;
pub(in crate::domain) use not_me::{not_me_offer, reopen_offer};

pub(in crate::domain) async fn withdraw_owned_offers(
    write: &mut Write<'_>,
    goals: &[Uuid],
) -> anyhow::Result<()> {
    let now = super::health::now(write)?;
    let reopened =
        super::reopened_gates(write.transaction(), super::GateScope::Goals(goals), now).await?;
    let rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_for_goals(goals, now, &reopened)
        .await?;
    let owners = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(goals)
        .await?
        .into_iter()
        .map(|g| (g.id, g))
        .collect::<HashMap<_, _>>();
    for row in rows.into_iter().filter(|r| r.kind == "ownership") {
        if let Some(goal) = row.goal_id.and_then(|id| owners.get(&id))
            && row.waits_on == Some(goal.owner_person_id)
        {
            withdraw_offer(
                write,
                &row,
                crate::StoredReason::coded(
                    "request_withdrawn.goal_offer_owner",
                    message!(
                        messages,
                        "request-withdrawn-goal-offer-owner",
                        goal = MessageValue::Text(super::change::goal_key(goal))
                    ),
                ),
            )
            .await?;
        }
    }
    Ok(())
}

pub(super) async fn withdraw_offer(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    reason: crate::StoredReason,
) -> anyhow::Result<()> {
    withdraw_offer_rows(
        write,
        &row.tenant_id.to_string(),
        vec![(row.clone(), reason)],
        "goal_offer",
        super::health::now(write)?,
    )
    .await?;
    Ok(())
}
