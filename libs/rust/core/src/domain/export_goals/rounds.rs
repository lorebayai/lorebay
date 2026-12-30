use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::GoalExportBatch;
use crate::domain::key::{KeyKind, format_key};
use crate::entity::{
    space_goal_round as round, space_goal_round_decision as decision,
    space_goal_round_found as found,
};
use crate::messages;
use crate::repository::{
    GoalRoundDecisionRepository, GoalRoundFoundRepository, GoalRoundRepository,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ExportRound {
    pub(super) row: round::Model,
    #[builder(default = RoundContents::default())]
    contents: RoundContents,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RoundContents {
    #[builder(default = Vec::new())]
    found: Vec<found::Model>,
    #[builder(default = Vec::new())]
    decisions: Vec<decision::Model>,
}

pub(super) async fn load(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<ExportRound>> {
    let rounds = GoalRoundRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?;
    let ids: Vec<_> = rounds.iter().map(|row| row.id).collect();
    let mut contents = HashMap::<Uuid, RoundContents>::new();
    for row in GoalRoundFoundRepository::builder()
        .connection(tx)
        .build()
        .for_rounds(tenant, &ids)
        .await?
    {
        contents.entry(row.round_id).or_default().found.push(row);
    }
    for row in GoalRoundDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_rounds(tenant, &ids)
        .await?
    {
        contents
            .entry(row.round_id)
            .or_default()
            .decisions
            .push(row);
    }
    Ok(rounds
        .into_iter()
        .map(|row| ExportRound {
            contents: contents.remove(&row.id).unwrap_or_default(),
            row,
        })
        .collect())
}

impl GoalExportBatch {
    pub(super) fn round_data(&self, round: &ExportRound) -> Value {
        let row = &round.row;
        let found: Vec<_> = round
            .contents
            .found
            .iter()
            .map(|row| json!({ "words": row.words, "evidence_link": row.evidence_link }))
            .collect();
        let decisions: Vec<_> = round.contents.decisions.iter().map(decision_data).collect();
        json!({
            "id": row.id,
            "number": row.number,
            "pursuit_id": row.pursuit_id,
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "person_id": row.person_id,
            "headline": row.headline,
            "plan_read_back": row.plan_read_back,
            "found": found,
            "decisions": decisions,
            "created_at": row.created_at,
        })
    }

    pub(super) fn write_rounds(&self, md: &mut String, rounds: &[ExportRound]) -> Result<()> {
        if !rounds.is_empty() {
            writeln!(md, "\n{}", msg!("export-goal-rounds"))?;
        }
        for round in rounds {
            let row = &round.row;
            let heading = msg!("export-goal-round", number = row.number.to_string());
            let author = self.author(row.person_id, Some(row.agent_id));
            writeln!(
                md,
                "\n### {heading} · {}\n\n{author} · {}",
                row.headline,
                row.created_at.to_rfc3339(),
            )?;
            if let Some(text) = &row.plan_read_back {
                writeln!(md, "\n{}", msg!("export-goal-round-plan", text = text))?;
            }
            write_discoveries(md, &round.contents.found)?;
            write_decisions(md, &round.contents.decisions)?;
        }
        Ok(())
    }
}

fn decision_data(row: &decision::Model) -> Value {
    json!({
        "key": format_key(KeyKind::Decision, row.number),
        "choice": row.choice,
        "reason": row.reason,
        "alternatives_ruled_out": row.alternatives_ruled_out,
        "dead_ends": row.dead_ends,
    })
}

fn write_discoveries(md: &mut String, rows: &[found::Model]) -> Result<()> {
    if !rows.is_empty() {
        writeln!(md, "\n{}\n", msg!("export-goal-round-found"))?;
    }
    for row in rows {
        writeln!(md, "- {}", row.words.replace('\n', "\n  "))?;
        if let Some(link) = &row.evidence_link {
            writeln!(
                md,
                "  - {}",
                msg!("export-goal-round-evidence", link = link)
            )?;
        }
    }
    Ok(())
}

fn write_decisions(md: &mut String, rows: &[decision::Model]) -> Result<()> {
    if !rows.is_empty() {
        writeln!(md, "\n{}\n", msg!("export-goal-round-decisions"))?;
    }
    for row in rows {
        let key = format_key(KeyKind::Decision, row.number);
        writeln!(md, "- {key} · {}", row.choice.replace('\n', "\n  "))?;
        let lines = [
            row.reason.as_ref().map(|text| {
                msg!(
                    "export-task-decision-reason",
                    text = text.replace('\n', "\n    ")
                )
            }),
            row.alternatives_ruled_out.as_ref().map(|text| {
                msg!(
                    "export-task-decision-alternatives",
                    text = text.replace('\n', "\n    ")
                )
            }),
            row.dead_ends.as_ref().map(|text| {
                msg!(
                    "export-task-decision-dead-ends",
                    text = text.replace('\n', "\n    ")
                )
            }),
        ];
        for line in lines.into_iter().flatten() {
            writeln!(md, "  - {line}")?;
        }
    }
    Ok(())
}
