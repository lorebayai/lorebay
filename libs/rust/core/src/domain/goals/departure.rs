use std::collections::{BTreeMap, HashSet};
use std::iter::once;
use std::slice::from_ref;

use anyhow::Context;
use serde_json::json;
use uuid::Uuid;

use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_routing::{PlannedRoster, preview_recipients};
use crate::domain::stored::stored_time;
use crate::entity::{member, space_goal};
use crate::members::goal_departure_roster;
use crate::operation::object_refs;
use crate::repository::GoalRepository;
use crate::{GOAL_OWNER_CHANGED, PassingGoalPreview, SpaceAccessError, Write, WriteOperation};

pub(crate) async fn pass_ineligible_goals(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    (person, departing): (Uuid, Option<Uuid>),
    (cause, removing_lead): (&str, Option<Uuid>),
) -> Result<(), SpaceAccessError> {
    let roster = goal_departure_roster(
        write.state(),
        write.transaction(),
        tenant,
        spaces,
        (departing, None),
    )
    .await?;
    let eligible: HashSet<_> = roster
        .iter()
        .filter(|member| member.account_id == person && member.role != "viewer")
        .map(|member| member.space_id)
        .collect();
    let spaces: Vec<_> = spaces
        .iter()
        .copied()
        .filter(|space| !eligible.contains(space))
        .collect();
    let rows = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .owned_in_spaces(&spaces, from_ref(&person))
        .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut groups = BTreeMap::<Uuid, Vec<Uuid>>::new();
    let mut transfers = Vec::with_capacity(rows.len());
    for row in rows {
        let to = goal_successor(&roster, row.space_id, removing_lead)?;
        groups.entry(to).or_default().push(row.id);
        transfers.push((row, to));
    }
    let now = stored_time(write.now_millis()?)?;
    for (&to, ids) in &groups {
        GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .pass_owner(ids, (to, person), cause, now)
            .await?;
    }
    let operation = write
        .current_operation()
        .context("Missing write operation")?;
    record_goal_transfers(write, (operation, tenant, cause), person, &transfers);
    Ok(())
}

/// Lists the person's goals and who would take them, refusing as the change itself would.
pub(crate) async fn preview_passing_goals(
    write: &Write<'_>,
    tenant: &str,
    space: Uuid,
    (person, removing_lead): (Uuid, Option<Uuid>),
    change: PlannedRoster<'_>,
) -> Result<Vec<PassingGoalPreview>, SpaceAccessError> {
    let transaction = write.transaction();
    let planned = (None, Some((person, change)));
    let roster =
        goal_departure_roster(write.state(), transaction, tenant, &[space], planned).await?;
    if roster
        .iter()
        .any(|member| member.account_id == person && member.role != "viewer")
    {
        return Ok(Vec::new());
    }
    let goals = GoalRepository::builder()
        .connection(transaction)
        .build()
        .owned_in_spaces(&[space], from_ref(&person))
        .await?;
    if goals.is_empty() {
        return Ok(Vec::new());
    }
    let to = goal_successor(&roster, space, removing_lead)?;
    let recipient = preview_recipients(transaction, tenant, once(to))
        .await?
        .remove(&to)
        .context("Missing goal successor")?;
    Ok(goals
        .into_iter()
        .map(|goal| PassingGoalPreview {
            goal_id: goal.id.to_string(),
            key: format_key(KeyKind::Goal, goal.number),
            title: goal.title,
            recipient: recipient.clone(),
        })
        .collect())
}

fn record_goal_transfers(
    write: &mut Write<'_>,
    (operation, tenant, cause): (WriteOperation, &str, &str),
    person: Uuid,
    transfers: &[(space_goal::Model, Uuid)],
) {
    for (row, to) in transfers {
        write.record_kind_metadata(
            operation,
            GOAL_OWNER_CHANGED,
            tenant,
            (
                vec![object_refs("goal", row.id, Some(row.space_id))],
                [
                    ("from".into(), json!(person)),
                    ("to".into(), json!(to)),
                    ("cause".into(), json!(cause)),
                    ("key".into(), json!(format_key(KeyKind::Goal, row.number))),
                ]
                .into(),
            ),
        );
    }
}

pub(crate) fn goal_successor(
    roster: &[member::Model],
    space: Uuid,
    preferred_owner: Option<Uuid>,
) -> Result<Uuid, SpaceAccessError> {
    preferred_owner
        .or_else(|| {
            roster
                .iter()
                .find(|member| member.space_id == space && member.role == "owner")
                .map(|member| member.account_id)
        })
        .ok_or(SpaceAccessError::GoalOwnerRequired)
}
