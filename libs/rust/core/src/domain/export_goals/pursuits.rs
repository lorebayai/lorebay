use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Catalogs, Value as MsgValue, message};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use uuid::Uuid;

use super::GoalExportBatch;
use crate::StoredReason;
use crate::entity::{space_goal_pursuit as pursuit, space_goal_verifier as verifier};
use crate::messages;
use crate::repository::{GoalPursuitRepository, GoalVerifierRepository};

pub(super) async fn load_pursuits(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<pursuit::Model>> {
    Ok(GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .for_goals_in_tenant(tenant, goals)
        .await?)
}

pub(super) async fn load_verifiers(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<verifier::Model>> {
    Ok(GoalVerifierRepository::builder()
        .connection(tx)
        .build()
        .for_goals_in_tenant(tenant, goals)
        .await?)
}

fn end_reason(row: &pursuit::Model, catalogs: &Catalogs) -> Option<String> {
    StoredReason::pursuit(row).map(|reason| reason.message(catalogs).english())
}

impl GoalExportBatch {
    pub(super) fn pursuit_data(&self, row: &pursuit::Model, catalogs: &Catalogs) -> Value {
        json!({
            "id": row.id,
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "sponsor_person_id": row.sponsor_person_id,
            "started_at": row.started_at,
            "ended_at": row.ended_at,
            "end_reason": end_reason(row, catalogs),
            "end_reason_code": row.end_reason_code,
            "end_reason_values": row.end_reason_values,
            "goal_mode": row.goal_mode,
            "goal_mode_bound_at": row.goal_mode_bound_at,
        })
    }

    pub(super) fn write_pursuits(
        &self,
        md: &mut String,
        rows: &[pursuit::Model],
        catalogs: &Catalogs,
    ) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-pursuits"))?;
        }
        for row in rows {
            let author = self.author(row.sponsor_person_id, Some(row.agent_id));
            let started = row.started_at.to_rfc3339();
            let line = match row.ended_at {
                Some(ended) => msg!(
                    "export-goal-pursuit-ended",
                    author = author,
                    started = started,
                    ended = ended.to_rfc3339(),
                ),
                None => msg!(
                    "export-goal-pursuit-active",
                    author = author,
                    started = started,
                ),
            };
            writeln!(md, "- {line}")?;
            if let Some(reason) = end_reason(row, catalogs) {
                writeln!(
                    md,
                    "  - {}",
                    msg!(
                        "export-goal-pursuit-end-reason",
                        reason = reason.replace('\n', "\n    "),
                    )
                )?;
            }
            if let Some((mode, at)) = row.goal_mode.as_ref().zip(row.goal_mode_bound_at) {
                writeln!(
                    md,
                    "  - {}",
                    msg!(
                        "export-goal-pursuit-mode",
                        mode = mode,
                        at = at.to_rfc3339()
                    )
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn verifier_data(&self, row: &verifier::Model) -> Value {
        json!({
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "sponsor_person_id": row.sponsor_person_id,
            "created_at": row.created_at,
        })
    }

    pub(super) fn write_verifiers(&self, md: &mut String, rows: &[verifier::Model]) -> Result<()> {
        if !rows.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-verifiers"))?;
        }
        for row in rows {
            let author = self.author(row.sponsor_person_id, Some(row.agent_id));
            writeln!(
                md,
                "- {}",
                msg!(
                    "export-goal-verifier",
                    author = author,
                    at = row.created_at.to_rfc3339(),
                )
            )?;
        }
        Ok(())
    }
}
