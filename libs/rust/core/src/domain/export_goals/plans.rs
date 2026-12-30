use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{GoalExportBatch, TaskRef};
use crate::entity::{
    space_goal_plan as plan, space_goal_plan_drop as plan_drop, space_goal_plan_item as item,
    space_goal_plan_item_check as item_check, space_goal_plan_milestone as milestone,
    space_goal_plan_milestone_check as milestone_check,
};
use crate::messages;
use crate::repository::{
    GoalPlanDropRepository, GoalPlanItemCheckRepository, GoalPlanItemRepository,
    GoalPlanMilestoneCheckRepository, GoalPlanMilestoneRepository, GoalPlanRepository,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ExportPlan {
    pub(super) row: plan::Model,
    #[builder(default = PlanContents::default())]
    pub(super) contents: PlanContents,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PlanContents {
    #[builder(default = Vec::new())]
    milestones: Vec<milestone::Model>,
    #[builder(default = Vec::new())]
    milestone_checks: Vec<milestone_check::Model>,
    #[builder(default = Vec::new())]
    pub(super) items: Vec<item::Model>,
    #[builder(default = Vec::new())]
    item_checks: Vec<item_check::Model>,
    #[builder(default = Vec::new())]
    pub(super) drops: Vec<plan_drop::Model>,
}

impl PlanContents {
    pub(super) fn task_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.items
            .iter()
            .flat_map(|item| [Some(item.task_id), item.follows_up_id])
            .flatten()
            .chain(self.drops.iter().map(|drop| drop.task_id))
    }

    pub(super) fn person_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.items.iter().map(|item| item.for_person_id)
    }
}

pub(super) async fn load(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<ExportPlan>> {
    let plans = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant, goals)
        .await?;
    if plans.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = plans.iter().map(|row| row.id).collect();
    let contents = load_contents(tx, tenant, &ids).await?;
    Ok(assemble(plans, contents))
}

async fn load_contents(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, PlanContents>> {
    let mut contents = HashMap::<Uuid, PlanContents>::new();
    for row in GoalPlanMilestoneRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant, ids)
        .await?
    {
        contents
            .entry(row.plan_id)
            .or_default()
            .milestones
            .push(row);
    }
    for row in GoalPlanMilestoneCheckRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant, ids)
        .await?
    {
        contents
            .entry(row.plan_id)
            .or_default()
            .milestone_checks
            .push(row);
    }
    for row in GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant, ids)
        .await?
    {
        contents.entry(row.plan_id).or_default().items.push(row);
    }
    for row in GoalPlanItemCheckRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant, ids)
        .await?
    {
        contents
            .entry(row.plan_id)
            .or_default()
            .item_checks
            .push(row);
    }
    for row in GoalPlanDropRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant, ids)
        .await?
    {
        contents.entry(row.plan_id).or_default().drops.push(row);
    }
    Ok(contents)
}

fn assemble(plans: Vec<plan::Model>, mut contents: HashMap<Uuid, PlanContents>) -> Vec<ExportPlan> {
    plans
        .into_iter()
        .map(|row| {
            let contents = contents.remove(&row.id).unwrap_or_default();
            ExportPlan::builder().row(row).contents(contents).build()
        })
        .collect()
}

pub(super) fn referenced_tasks(
    plans: &[ExportPlan],
    live: &HashMap<Uuid, TaskRef>,
) -> BTreeSet<Uuid> {
    plans
        .iter()
        .flat_map(|plan| plan.contents.task_ids())
        .filter_map(|id| live.get(&id).map(|task| task.task_id))
        .collect()
}

impl GoalExportBatch {
    pub(super) fn plan_data(&self, plan: &ExportPlan) -> Value {
        let row = &plan.row;
        let milestones: Vec<_> = plan
            .contents
            .milestones
            .iter()
            .map(|m| self.milestone_data(m, &plan.contents.milestone_checks))
            .collect();
        let items: Vec<_> = plan
            .contents
            .items
            .iter()
            .filter_map(|item| self.item_data(item, &plan.contents.item_checks))
            .collect();
        let drops: Vec<_> = plan
            .contents
            .drops
            .iter()
            .filter_map(|drop| self.drop_data(drop))
            .collect();
        json!({
            "id": row.id,
            "number": row.number,
            "base": row.base,
            "reason": row.reason,
            "round_cap": row.round_cap,
            "agent_id": row.agent_id,
            "agent_name": self.agent(row.agent_id),
            "person_id": row.person_id,
            "milestones": milestones,
            "items": items,
            "drops": drops,
            "created_at": row.created_at,
        })
    }

    fn milestone_data(&self, row: &milestone::Model, checks: &[milestone_check::Model]) -> Value {
        let checks: Vec<_> = checks
            .iter()
            .filter(|check| check.number == row.number)
            .map(|check| {
                json!({
                    "id": check.check_id,
                    "key": self.check_keys.get(&check.check_id),
                })
            })
            .collect();
        json!({
            "number": row.number,
            "position": row.position,
            "name": row.name,
            "checks": checks,
        })
    }

    fn item_data(&self, row: &item::Model, checks: &[item_check::Model]) -> Option<Value> {
        let task = self.tasks.get(&row.task_id)?;
        let follows_up = row
            .follows_up_id
            .and_then(|id| self.tasks.get(&id))
            .map(|task| json!({ "task": task.task, "key": task.key }));
        let checks: Vec<_> = checks
            .iter()
            .filter(|check| check.task_id == row.task_id)
            .map(|check| {
                json!({
                    "id": check.check_id,
                    "key": self.check_keys.get(&check.check_id),
                    "verifies": check.verifies,
                })
            })
            .collect();
        Some(json!({
            "position": row.position,
            "task": task.task,
            "key": task.key,
            "milestone_number": row.milestone_number,
            "for_person_id": row.for_person_id,
            "follows_up": follows_up,
            "brief": task.brief.as_deref().or(row.brief.as_deref()),
            "created": row.created,
            "checks": checks,
        }))
    }

    fn drop_data(&self, row: &plan_drop::Model) -> Option<Value> {
        let task = self.tasks.get(&row.task_id)?;
        Some(json!({
            "task": task.task,
            "key": task.key,
            "outcome": row.outcome,
        }))
    }

    pub(super) fn write_plans(&self, md: &mut String, plans: &[ExportPlan]) -> Result<()> {
        if !plans.is_empty() {
            writeln!(md, "\n{}", msg!("export-goal-plans"))?;
        }
        for plan in plans {
            let row = &plan.row;
            let heading = msg!("export-goal-plan", number = row.number.to_string());
            let author = self.author(row.person_id, Some(row.agent_id));
            let base = msg!("export-goal-plan-base", base = row.base.to_string());
            writeln!(
                md,
                "\n### {heading} · {}\n\n{author} · {base}",
                row.created_at.to_rfc3339(),
            )?;
            if let Some(cap) = row.round_cap {
                writeln!(
                    md,
                    "\n{}",
                    msg!("export-goal-plan-round-cap", cap = cap.to_string())
                )?;
            }
            writeln!(
                md,
                "\n{}",
                msg!("export-goal-plan-reason", text = &row.reason)
            )?;
            self.write_milestones(md, &plan.contents)?;
            self.write_items(md, &plan.contents)?;
            self.write_drops(md, &plan.contents.drops)?;
        }
        Ok(())
    }

    fn write_milestones(&self, md: &mut String, contents: &PlanContents) -> Result<()> {
        if !contents.milestones.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-plan-milestones"))?;
        }
        for row in &contents.milestones {
            let checks = self.join_check_keys(
                contents
                    .milestone_checks
                    .iter()
                    .filter(|check| check.number == row.number)
                    .map(|check| check.check_id),
            );
            let label = msg!(
                "export-goal-plan-milestone",
                number = row.number.to_string()
            );
            write!(md, "- {label} · {}", row.name)?;
            if !checks.is_empty() {
                write!(
                    md,
                    " ({})",
                    msg!("export-goal-plan-serves", checks = checks)
                )?;
            }
            writeln!(md)?;
        }
        Ok(())
    }

    fn write_items(&self, md: &mut String, contents: &PlanContents) -> Result<()> {
        let items: Vec<_> = contents
            .items
            .iter()
            .filter_map(|item| Some((item, self.tasks.get(&item.task_id)?)))
            .collect();
        if !items.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-plan-items"))?;
        }
        for (item, task) in items {
            let mut parts = vec![task.key.clone()];
            if let Some(number) = item.milestone_number {
                parts.push(msg!(
                    "export-goal-plan-milestone",
                    number = number.to_string()
                ));
            }
            parts.push(msg!(
                "export-goal-plan-for",
                person = self.person(item.for_person_id)
            ));
            writeln!(md, "- {}", parts.join(" · "))?;
            self.write_item_details(md, (item, task), &contents.item_checks)?;
        }
        Ok(())
    }

    fn write_item_details(
        &self,
        md: &mut String,
        (item, task): (&item::Model, &TaskRef),
        checks: &[item_check::Model],
    ) -> Result<()> {
        let (serves, verifies): (Vec<_>, Vec<_>) = checks
            .iter()
            .filter(|check| check.task_id == item.task_id)
            .partition(|check| !check.verifies);
        let serves = self.join_check_keys(serves.into_iter().map(|c| c.check_id));
        if !serves.is_empty() {
            writeln!(
                md,
                "  - {}",
                msg!("export-goal-plan-serves", checks = serves)
            )?;
        }
        let verifies = self.join_check_keys(verifies.into_iter().map(|c| c.check_id));
        if !verifies.is_empty() {
            writeln!(
                md,
                "  - {}",
                msg!("export-goal-plan-verifies", checks = verifies)
            )?;
        }
        if let Some(origin) = item.follows_up_id.and_then(|id| self.tasks.get(&id)) {
            writeln!(
                md,
                "  - {}",
                msg!("export-goal-plan-follows-up", key = &origin.key)
            )?;
        }
        if let Some(brief) = task.brief.as_deref().or(item.brief.as_deref()) {
            writeln!(md, "  - {}", brief.replace('\n', "\n    "))?;
        }
        Ok(())
    }

    fn write_drops(&self, md: &mut String, drops: &[plan_drop::Model]) -> Result<()> {
        let drops: Vec<_> = drops
            .iter()
            .filter_map(|drop| Some((drop, self.tasks.get(&drop.task_id)?)))
            .collect();
        if !drops.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-plan-drops"))?;
        }
        for (drop, task) in drops {
            let outcome = msg!("export-goal-plan-drop-outcome", outcome = &drop.outcome);
            writeln!(md, "- {} · {outcome}", task.key)?;
        }
        Ok(())
    }

    fn join_check_keys(&self, ids: impl Iterator<Item = Uuid>) -> String {
        ids.filter_map(|id| self.check_keys.get(&id).map(String::as_str))
            .collect::<Vec<_>>()
            .join(", ")
    }
}
