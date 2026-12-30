use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder};
use serde_json::{Value, json};
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use crate::entity::{
    space_goal as goal, space_goal_finding as finding, space_goal_term_check as check,
    space_goal_terms as terms, space_goal_update as update,
};
use crate::messages;
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalTermCheckRepository, GoalTermsRepository,
};

macro_rules! msg {
    ($id:literal $(, $name:ident = $value:expr)* $(,)?) => {
        message!(messages, $id $(, $name = MsgValue::Text(($value).into()))*).english()
    };
}

pub(super) async fn goal_content(
    tx: &DatabaseTransaction,
    row: &goal::Model,
    key: &str,
) -> Result<(Vec<u8>, String)> {
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .history_through(row.tenant_id, row.id, None)
        .await?;
    let findings = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .history_through(row.tenant_id, row.id, None)
        .await?;
    let updates = update::Entity::find()
        .filter(update::Column::GoalId.eq(row.id))
        .order_by_asc(update::Column::CreatedAt)
        .order_by_asc(update::Column::Id)
        .all(tx)
        .await?;
    let keys = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(row.id)
        .await?
        .into_iter()
        .map(|row| (row.id, format_key(KeyKind::Check, row.number)))
        .collect();

    let state = msg!("export-goal-state", state = &row.state);
    let mut markdown = format!("# {key} {}\n\n{state}\n", row.title);
    if let Some(reason) = &row.drop_reason {
        writeln!(markdown, "\n{reason}")?;
    }
    let mut versions = Vec::with_capacity(terms.len());
    let checks = GoalTermCheckRepository::builder().connection(tx).build();
    for version in terms {
        let wordings = checks.at_version(row.id, version.version).await?;
        write_terms(&mut markdown, &version, &wordings, &keys)?;
        versions.push(terms_data(&version, &wordings, &keys));
    }
    write_findings(&mut markdown, &findings, &keys)?;
    write_updates(&mut markdown, &updates)?;
    let data = json!({
        "goal": goal_data(row, key),
        "terms": versions,
        "findings": findings.iter().map(finding_data).collect::<Vec<_>>(),
        "updates": updates.iter().map(update_data).collect::<Vec<_>>(),
    });
    Ok((serde_json::to_vec_pretty(&data)?, markdown))
}

fn goal_data(row: &goal::Model, key: &str) -> Value {
    json!({
        "id": row.id,
        "key": key,
        "space_id": row.space_id,
        "title": row.title,
        "state": row.state,
        "kind": row.kind,
        "owner_id": row.owner_person_id,
        "terms_version": row.terms_version,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "finished_at": row.finished_at,
        "finished_by": row.finished_by_person_id,
        "drop_reason": row.drop_reason,
    })
}

fn terms_data(
    row: &terms::Model,
    wordings: &[check::Model],
    keys: &HashMap<Uuid, String>,
) -> Value {
    let checks: Vec<_> = wordings
        .iter()
        .map(|check| check_data(check, keys))
        .collect();
    json!({
        "version": row.version,
        "title": row.title,
        "outcome": row.outcome,
        "constraints": row.constraints,
        "checks": checks,
        "deadline": row.deadline,
        "period": row.period,
        "cadence": row.cadence,
        "budget_amount": row.budget_amount,
        "budget_unit": row.budget_unit,
        "budget_words": row.budget_words,
        "gates": row.gates,
        "made_by": row.made_by_person_id,
        "made_at": row.made_at,
        "made_channel": row.made_channel,
    })
}

fn check_data(row: &check::Model, keys: &HashMap<Uuid, String>) -> Value {
    json!({
        "id": row.check_id,
        "key": keys.get(&row.check_id),
        "wording": row.wording,
        "wording_version": row.wording_version,
        "evidence_needed": row.evidence_needed,
        "kind": row.kind,
        "target_name": row.target_name,
        "target_unit": row.target_unit,
        "target_direction": row.target_direction,
        "target_baseline": row.target_baseline,
        "target_value": row.target_value,
        "decider_id": row.decider_person_id,
    })
}

fn finding_data(row: &finding::Model) -> Value {
    json!({
        "id": row.id,
        "check_id": row.check_id,
        "wording_version": row.wording_version,
        "person_id": row.person_id,
        "agent_id": row.agent_id,
        "verdict": row.verdict,
        "independent": row.independent,
        "sets_state": row.sets_state,
        "reading_value": row.reading_value,
        "reading_unit": row.reading_unit,
        "evidence_link": row.evidence_link,
        "evidence_note": row.evidence_note,
        "evidence_file_id": row.evidence_file_id,
        "evidence_version_id": row.evidence_version_id,
        "created_at": row.created_at,
    })
}

fn update_data(row: &update::Model) -> Value {
    json!({
        "id": row.id,
        "headline": row.headline,
        "health": row.health,
        "agent_id": row.agent_id,
        "sponsor_id": row.sponsor_person_id,
        "plan": row.plan,
        "verified": row.verified,
        "remaining": row.remaining,
        "next": row.next,
        "done": row.done,
        "stopped": row.stopped_reason,
        "created_at": row.created_at,
    })
}

fn goal_words(text: &Value) -> String {
    text["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            part["quoted"]
                .as_str()
                .or_else(|| part["inferred"].as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_terms(
    md: &mut String,
    row: &terms::Model,
    wordings: &[check::Model],
    keys: &HashMap<Uuid, String>,
) -> Result<()> {
    let heading = msg!("export-goal-terms", version = row.version.to_string());
    writeln!(md, "\n{heading}\n\n{}", goal_words(&row.outcome))?;
    if let Some(constraints) = &row.constraints {
        writeln!(
            md,
            "\n{}",
            msg!("export-goal-constraints", words = goal_words(constraints))
        )?;
    }
    if let Some(deadline) = &row.deadline {
        writeln!(md, "\n{}", msg!("export-goal-deadline", date = deadline))?;
    }
    if !wordings.is_empty() {
        writeln!(md, "\n{}\n", msg!("export-goal-checks"))?;
        for check in wordings {
            let key = keys.get(&check.check_id).map_or("", String::as_str);
            writeln!(md, "- {key} {}", goal_words(&check.wording))?;
        }
    }
    Ok(())
}

fn write_findings(
    md: &mut String,
    rows: &[finding::Model],
    keys: &HashMap<Uuid, String>,
) -> Result<()> {
    if !rows.is_empty() {
        writeln!(md, "\n{}\n", msg!("export-goal-findings"))?;
    }
    for row in rows {
        let key = keys.get(&row.check_id).map_or("", String::as_str);
        let at = row.created_at.to_rfc3339();
        write!(md, "- {key} · {} · {at}", row.verdict)?;
        for evidence in [&row.evidence_note, &row.evidence_link]
            .into_iter()
            .flatten()
        {
            write!(md, " · {evidence}")?;
        }
        writeln!(md)?;
    }
    Ok(())
}

fn write_updates(md: &mut String, rows: &[update::Model]) -> Result<()> {
    if !rows.is_empty() {
        writeln!(md, "\n{}\n", msg!("export-goal-updates"))?;
    }
    for row in rows {
        let at = row.created_at.to_rfc3339();
        writeln!(md, "### {}\n\n{} · {at}", row.headline, row.health)?;
        for words in [&row.plan, &row.remaining, &row.next, &row.stopped_reason]
            .into_iter()
            .flatten()
        {
            writeln!(md, "\n{words}")?;
        }
        writeln!(md)?;
    }
    Ok(())
}
