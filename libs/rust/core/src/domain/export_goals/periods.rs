use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use uuid::Uuid;

use super::GoalExportBatch;
use crate::entity::space_goal_period as period;
use crate::messages;
use crate::repository::GoalPeriodRepository;

pub(super) async fn load(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<period::Model>> {
    Ok(GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals_in_tenant(tenant, goals)
        .await?)
}

impl GoalExportBatch {
    pub(super) fn period_data(&self, row: &period::Model) -> Value {
        json!({
            "id": row.id,
            "number": row.number,
            "starts_at": row.starts_at,
            "due_at": row.due_at,
            "missing_at": row.missing_at,
            "zone": row.zone,
            "due_day": row.due_day,
            "outcome": row.outcome,
            "result": row.result,
            "ended_at": row.ended_at,
            "finish_state": row.finish_state,
            "finished_by_person_id": row.finished_by_person_id,
            "finish_reason": row.finish_reason,
            "health": row.health,
            "health_reason": row.health_reason,
            "created_at": row.created_at,
        })
    }

    pub(super) fn write_periods(&self, md: &mut String, rows: &[period::Model]) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-periods"))?;
        }
        for row in rows {
            let outcome = row.outcome.as_deref().unwrap_or("open");
            let label = msg!("export-goal-period-outcome", outcome = outcome);
            let heading = msg!(
                "export-goal-period-heading",
                number = row.number.to_string()
            );
            writeln!(md, "- {heading} · {label}")?;
            let window = msg!(
                "export-goal-period-window",
                starts = row.starts_at.to_rfc3339(),
                due = row.due_at.to_rfc3339(),
                missing = row.missing_at.to_rfc3339(),
                zone = &row.zone,
            );
            writeln!(md, "  - {window}")?;
            self.write_period_end(md, row)?;
            self.write_period_result(md, row)?;
            self.write_period_health(md, row)?;
        }
        Ok(())
    }

    fn write_period_end(&self, md: &mut String, row: &period::Model) -> Result<()> {
        if let Some(at) = row.ended_at {
            let line = match (&row.finish_state, row.finished_by_person_id) {
                (Some(state), Some(person)) => msg!(
                    "export-goal-period-ended-by",
                    at = at.to_rfc3339(),
                    state = state,
                    person = self.person(person),
                ),
                (Some(state), None) => msg!(
                    "export-goal-period-ended-state",
                    at = at.to_rfc3339(),
                    state = state,
                ),
                (None, _) => msg!("export-goal-period-ended", at = at.to_rfc3339()),
            };
            writeln!(md, "  - {line}")?;
        }
        if let Some(reason) = &row.finish_reason {
            writeln!(
                md,
                "  - {}",
                msg!(
                    "export-goal-period-reason",
                    text = reason.replace('\n', "\n    ")
                )
            )?;
        }
        Ok(())
    }

    fn write_period_result(&self, md: &mut String, row: &period::Model) -> Result<()> {
        if let Some(result) = &row.result {
            let label = msg!("export-goal-period-result-label", result = result);
            writeln!(
                md,
                "  - {}",
                msg!("export-goal-period-result", result = label)
            )?;
        }
        Ok(())
    }

    fn write_period_health(&self, md: &mut String, row: &period::Model) -> Result<()> {
        if let Some(health) = &row.health {
            writeln!(
                md,
                "  - {}",
                msg!(
                    "export-goal-period-health",
                    health = health.replace('_', " ")
                )
            )?;
        }
        if let Some(reason) = &row.health_reason {
            writeln!(
                md,
                "  - {}",
                msg!(
                    "export-goal-period-health-reason",
                    text = reason.replace('\n', "\n    ")
                )
            )?;
        }
        Ok(())
    }
}
