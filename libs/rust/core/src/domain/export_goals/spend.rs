use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use uuid::Uuid;

use super::GoalExportBatch;
use super::rounds::ExportRound;
use crate::entity::space_goal_spend_report as spend;
use crate::messages;
use crate::repository::GoalSpendReportRepository;

pub(super) async fn load(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<spend::Model>> {
    Ok(GoalSpendReportRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?)
}

impl GoalExportBatch {
    pub(super) fn spend_data(&self, row: &spend::Model) -> Value {
        json!({
            "id": row.id,
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "sponsor_person_id": row.sponsor_person_id,
            "amount": row.amount,
            "period_number": row.period_number,
            "period_amount": row.period_amount,
            "unsplit_amount": row.unsplit_amount,
            "unit": row.unit,
            "basis": row.basis,
            "as_of": row.as_of,
            "round_id": row.round_id,
            "checkpoint_id": row.checkpoint_id,
            "created_at": row.created_at,
        })
    }

    pub(super) fn write_spend_reports(
        &self,
        md: &mut String,
        rows: &[spend::Model],
        rounds: &[ExportRound],
    ) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-spend"))?;
        }
        for row in rows {
            let basis = msg!("export-goal-spend-basis", basis = &row.basis);
            let author = self.author(row.sponsor_person_id, Some(row.agent_id));
            let line = msg!(
                "export-goal-spend-entry",
                amount = row.amount.to_string(),
                unit = &row.unit,
                basis = basis,
                as_of = row.as_of.to_rfc3339(),
                author = author,
            );
            writeln!(md, "- {line}")?;
            writeln!(
                md,
                "  - {}",
                msg!(
                    "export-goal-spend-recorded",
                    at = row.created_at.to_rfc3339()
                )
            )?;
            write_spend_period(md, row)?;
            if let Some(round_id) = row.round_id {
                let text = rounds
                    .iter()
                    .find(|round| round.row.id == round_id)
                    .map_or_else(
                        || msg!("export-goal-spend-round-id", id = round_id.to_string()),
                        |round| msg!("export-goal-round", number = round.row.number.to_string()),
                    );
                writeln!(md, "  - {text}")?;
            }
            if let Some(checkpoint_id) = row.checkpoint_id {
                writeln!(
                    md,
                    "  - {}",
                    msg!(
                        "export-goal-spend-checkpoint",
                        id = checkpoint_id.to_string()
                    )
                )?;
            }
        }
        Ok(())
    }
}

fn write_spend_period(md: &mut String, row: &spend::Model) -> Result<()> {
    if let Some(period) = row.period_number {
        writeln!(
            md,
            "  - {}",
            msg!("export-goal-spend-period", number = period.to_string())
        )?;
    }
    if let Some(amount) = row.period_amount {
        writeln!(
            md,
            "  - {}",
            msg!(
                "export-goal-spend-period-amount",
                amount = amount.to_string(),
                unit = &row.unit,
            )
        )?;
    }
    if let Some(amount) = row.unsplit_amount {
        writeln!(
            md,
            "  - {}",
            msg!(
                "export-goal-spend-unsplit-amount",
                amount = amount.to_string(),
                unit = &row.unit,
            )
        )?;
    }
    Ok(())
}
