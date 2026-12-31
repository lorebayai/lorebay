use std::collections::BTreeMap;

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{goal_key, require_state};
use super::health;
use super::pursuit::{PursuitTarget, enter, latest_row, named_agents};
use super::read::render;
use super::words::api_time;
use super::{GoalError, GoalVerifier, GoalWrite};
use crate::domain::people::people_with_former;
use crate::domain::stored::require_stored_id;
use crate::entity::{space_goal, space_goal_verifier};
use crate::operation::object_refs;
use crate::repository::{GoalRepository, GoalVerifierRepository, MemberRepository, unique_uuids};
use crate::{Caller, LibraryState, PersonRef, SpaceRole, Write, WriteOperation, messages};

/// Records the calling agent as one of an active goal's verifying agents.
pub async fn join_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
) -> Result<GoalWrite, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::JoinGoal).await?;
    require_state(write, &row).await?;
    let agent = require_stored_id(caller.agent()?)?;
    if latest_row(write, row.id)
        .await?
        .is_some_and(|pursuit| pursuit.ended_at.is_none() && pursuit.agent_id == agent)
    {
        return Err(GoalError::RoleHeld(message!(
            messages,
            "goal-role-held-pursue",
            goal = MessageValue::Text(goal_key(&row)),
        )));
    }
    let row = if verifies(write, row.id, agent).await? {
        write.finish_without_record();
        row
    } else {
        add_verifier(write, caller, &row, agent).await?
    };
    render(
        (write.transaction(), write.state(), caller),
        row,
        &space,
        None,
    )
    .await
}

/// Whether the agent has joined the goal as verifying.
pub(super) async fn verifies(
    write: &Write<'_>,
    goal: Uuid,
    agent: Uuid,
) -> Result<bool, GoalError> {
    Ok(GoalVerifierRepository::builder()
        .connection(write.transaction())
        .build()
        .find(goal, agent)
        .await?
        .is_some())
}

/// The goal's verifying agents that can still write in its space.
pub(super) async fn verifiers(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    cache: Option<&super::cache::GoalCache>,
) -> Result<Vec<GoalVerifier>, GoalError> {
    let mut rows = GoalVerifierRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if let Some(cache) = cache {
        cache.retain_writing_verifiers(&mut rows);
    } else {
        retain_writers(tx, goal.space_id, &mut rows).await?;
    }
    let tenant = &caller.tenant_id;
    let agents: Vec<_> = rows.iter().map(|row| row.agent_id).collect();
    let agents = match cache {
        Some(cache) => cache.named_agents_in_memory(Some(caller), &agents)?,
        None => named_agents((tx, state), tenant, &[goal.space_id], &agents, Some(caller)).await?,
    };
    let sponsors: Vec<_> = rows.iter().map(|row| row.sponsor_person_id).collect();
    let sponsors: Vec<_> = unique_uuids(&sponsors)
        .iter()
        .map(Uuid::to_string)
        .collect();
    let sponsors = match cache {
        Some(cache) => cache.people_with_former(tx, tenant, &sponsors).await?,
        None => people_with_former(tx, tenant, &sponsors).await?,
    };
    rows.into_iter()
        .map(|row| {
            let (name, former) = sponsors
                .get(&row.sponsor_person_id.to_string())
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing verifier sponsor"))?;
            Ok(GoalVerifier {
                agent: agents
                    .get(&row.agent_id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("Missing verifying agent"))?,
                sponsor: PersonRef {
                    id: row.sponsor_person_id,
                    name,
                    former,
                },
                since: api_time(row.created_at),
            })
        })
        .collect()
}

/// Keeps the agents whose own and sponsor's memberships are both active and above Viewer.
async fn retain_writers(
    tx: &DatabaseTransaction,
    space: Uuid,
    rows: &mut Vec<space_goal_verifier::Model>,
) -> Result<(), GoalError> {
    let repository = MemberRepository::builder().connection(tx).build();
    let agents: Vec<_> = rows.iter().map(|row| row.agent_id).collect();
    let agents = repository.active_for_agents(&[space], &agents).await?;
    let sponsors: Vec<_> = rows.iter().map(|row| row.sponsor_person_id).collect();
    let sponsors = repository
        .active_sponsors_in_spaces(&[space], &unique_uuids(&sponsors))
        .await?;
    let viewer = SpaceRole::Viewer.as_str();
    rows.retain(|row| {
        agents
            .iter()
            .any(|member| member.agent_id == Some(row.agent_id) && member.role != viewer)
            && sponsors
                .iter()
                .any(|member| member.account_id == row.sponsor_person_id && member.role != viewer)
    });
    Ok(())
}

/// Stores the verifier and raises the goal's revision; its health doesn't change.
async fn add_verifier(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    agent: Uuid,
) -> Result<space_goal::Model, GoalError> {
    let now = health::now(write)?.fixed_offset();
    GoalVerifierRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_verifier::ActiveModel {
            goal_id: Set(row.id),
            agent_id: Set(agent),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            sponsor_person_id: Set(require_stored_id(caller.person_id())?),
            created_at: Set(now),
        })
        .await?;
    let mut active = row.clone().into_active_model();
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now);
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    write.record_metadata(
        WriteOperation::JoinGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        BTreeMap::from([("agent_id".into(), json!(agent))]),
    );
    Ok(updated)
}
