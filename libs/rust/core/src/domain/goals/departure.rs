use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::slice::from_ref;

use anyhow::Context;
use serde_json::json;
use uuid::Uuid;

use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_routing::{PlannedRoster, preview_recipients};
use crate::domain::stored::stored_time;
use crate::entity::{member, space_goal};
use crate::members::{goal_departure_roster, goal_departure_roster_in};
use crate::operation::object_refs;
use crate::repository::GoalRepository;
use crate::{GOAL_OWNER_CHANGED, PassingGoalPreview, SpaceAccessError, Write, WriteOperation};

pub(crate) async fn pass_ineligible_goals(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    (person, departing): (Uuid, Option<Uuid>),
    (cause, removing_lead): (&str, Option<Uuid>),
) -> Result<Vec<(Uuid, Uuid, String, Uuid)>, SpaceAccessError> {
    pass_ineligible_goals_with_targets(
        write,
        tenant,
        spaces,
        (person, departing),
        (cause, removing_lead, &BTreeMap::new()),
    )
    .await
}

pub(crate) async fn pass_ineligible_goals_with_targets(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    (person, departing): (Uuid, Option<Uuid>),
    (cause, removing_lead, targets): (&str, Option<Uuid>, &BTreeMap<Uuid, Uuid>),
) -> Result<Vec<(Uuid, Uuid, String, Uuid)>, SpaceAccessError> {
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
        return Ok(Vec::new());
    }
    let mut transfers = Vec::with_capacity(rows.len());
    for row in rows {
        let to = match targets.get(&row.id).copied() {
            Some(to) => to,
            None => goal_successor(&roster, row.space_id, removing_lead)?,
        };
        transfers.push((row, to));
    }
    apply_goal_transfers(write, tenant, (person, cause), transfers).await
}

async fn apply_goal_transfers(
    write: &mut Write<'_>,
    tenant: &str,
    (person, cause): (Uuid, &str),
    transfers: Vec<(space_goal::Model, Uuid)>,
) -> Result<Vec<(Uuid, Uuid, String, Uuid)>, SpaceAccessError> {
    let mut groups = BTreeMap::<Uuid, Vec<Uuid>>::new();
    for (row, to) in &transfers {
        groups.entry(*to).or_default().push(row.id);
    }
    let now = stored_time(write.now_millis()?)?;
    for (&to, ids) in &groups {
        GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .pass_owner(ids, (to, person), cause, now)
            .await?;
    }
    super::offer::withdraw_owned_offers(
        write,
        &transfers.iter().map(|(row, _)| row.id).collect::<Vec<_>>(),
    )
    .await?;
    let operation = write
        .current_operation()
        .context("Missing write operation")?;
    record_goal_transfers(write, (operation, tenant, cause), person, &transfers);
    Ok(transfers
        .into_iter()
        .map(|(row, to)| {
            (
                row.space_id,
                row.id,
                format_key(KeyKind::Goal, row.number),
                to,
            )
        })
        .collect())
}

/// Lists the person's goals and who would take them, refusing as the change itself would.
pub(crate) async fn preview_passing_goals(
    write: &Write<'_>,
    tenant: &str,
    space: Uuid,
    (person, removing_lead): (Uuid, Option<Uuid>),
    change: PlannedRoster<'_>,
) -> Result<Vec<PassingGoalPreview>, SpaceAccessError> {
    preview_passing_goals_with_targets(
        write,
        tenant,
        space,
        (person, removing_lead, &BTreeMap::new()),
        change,
    )
    .await
}

pub(crate) async fn preview_passing_goals_with_targets(
    write: &Write<'_>,
    tenant: &str,
    space: Uuid,
    (person, removing_lead, targets): (Uuid, Option<Uuid>, &BTreeMap<Uuid, Uuid>),
    change: PlannedRoster<'_>,
) -> Result<Vec<PassingGoalPreview>, SpaceAccessError> {
    let transaction = write.transaction();
    let planned = (None, Some((person, change)));
    let roster = goal_departure_roster_in(write, tenant, &[space], planned).await?;
    if roster
        .iter()
        .any(|member| member.account_id == person && member.role != "viewer")
    {
        return Ok(Vec::new());
    }
    let repository = GoalRepository::builder().connection(transaction).build();
    let goals = if write.is_preview() {
        repository
            .owned_in_spaces_read(&[space], from_ref(&person))
            .await?
    } else {
        repository
            .owned_in_spaces(&[space], from_ref(&person))
            .await?
    };
    if goals.is_empty() {
        return Ok(Vec::new());
    }
    let mut planned_goals = Vec::with_capacity(goals.len());
    let mut recipient_ids = BTreeSet::new();
    for goal in goals {
        let to = match targets.get(&goal.id).copied() {
            Some(to) => to,
            None => goal_successor(&roster, space, removing_lead)?,
        };
        recipient_ids.insert(to);
        planned_goals.push((goal, to));
    }
    let recipients = preview_recipients(transaction, tenant, recipient_ids.into_iter()).await?;
    planned_goals
        .into_iter()
        .map(|(goal, to)| {
            let recipient = recipients
                .get(&to)
                .cloned()
                .context("Missing goal successor")?;
            Ok(PassingGoalPreview {
                goal_id: goal.id.to_string(),
                key: format_key(KeyKind::Goal, goal.number),
                title: goal.title,
                recipient,
            })
        })
        .collect()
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
