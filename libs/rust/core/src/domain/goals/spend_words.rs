use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::iter;
use std::slice::from_ref;

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::pursuit::named_agents;
use super::read::doing_now_age;
use super::words::{api_time, budget};
use super::{
    GoalAmount, GoalError, GoalPursuer, GoalSpend, GoalSpendBounds, GoalSpendFigure, GoalSpendWords,
};
use crate::domain::agent_names::{agent_names, qualifies_for_caller};
use crate::domain::agent_prompts::stop_prompt_line;
use crate::domain::stored::require_stored_id;
use crate::entity::{space_goal, space_goal_spend_report, space_goal_terms};
use crate::repository::{GoalSpendReportRepository, TaskRepository, unique_uuids};
use crate::{Caller, LibraryState, PersonRef, messages};

/// Preserves the amount's displayed precision, with USD as dollars and other units after it.
pub fn amount(amount: impl Display, unit: &str) -> String {
    if unit.eq_ignore_ascii_case("usd") {
        format!("${amount}")
    } else {
        format!("{amount} {unit}")
    }
}

pub(super) fn over_budget_words(total: f64, budget: f64, unit: &str) -> String {
    if budget == 0.0 {
        message!(
            messages,
            "goal-spend-zero-budget",
            total = MessageValue::Text(amount(total, unit)),
            budget = MessageValue::Text(amount(budget, unit))
        )
        .english()
    } else {
        message!(
            messages,
            "goal-spend-over-budget",
            percent = MessageValue::Text((total / budget * 100.0).ceil().to_string())
        )
        .english()
    }
}

pub(super) async fn read(
    at: (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    (names, pursuer): (&super::words::Names, Option<&GoalPursuer>),
) -> Result<GoalSpend, GoalError> {
    let pursuers = pursuer
        .cloned()
        .map(|pursuer| (row.id, pursuer))
        .into_iter()
        .collect();
    reads(at, from_ref(row), from_ref(terms), (names, &pursuers))
        .await?
        .remove(&row.id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal spend").into())
}

pub(super) async fn reads(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    rows: &[space_goal::Model],
    terms: &[space_goal_terms::Model],
    (names, pursuers): (&super::words::Names, &HashMap<Uuid, GoalPursuer>),
) -> Result<HashMap<Uuid, GoalSpend>, GoalError> {
    let ids = unique_uuids(&rows.iter().map(|row| row.id).collect::<Vec<_>>());
    let spaces = unique_uuids(&rows.iter().map(|row| row.space_id).collect::<Vec<_>>());
    let reports = GoalSpendReportRepository::builder()
        .connection(tx)
        .build()
        .latest_for(require_stored_id(&caller.tenant_id)?, &ids)
        .await?;
    let agents = unique_uuids(&reports.iter().map(|row| row.agent_id).collect::<Vec<_>>());
    let agents = named_agents(
        (tx, state),
        &caller.tenant_id,
        &spaces,
        &agents,
        Some(caller),
    )
    .await?;
    let mut figures = figures(state, reports, &agents)?;
    let (bare_names, prompts) = bounds_context(tx, caller, &spaces, pursuers).await?;
    terms
        .iter()
        .map(|terms| {
            let mut spend = render(
                budget(terms, names)?,
                figures.remove(&terms.goal_id).unwrap_or_default(),
            );
            spend.bounds = pursuers.get(&terms.goal_id).map(|pursuer| {
                let agent_name = bare_names
                    .as_ref()
                    .and_then(|names| names.get(&pursuer.agent.id))
                    .map_or(pursuer.agent.name.as_str(), String::as_str);
                bounds(caller, pursuer, &prompts, agent_name)
            });
            Ok((terms.goal_id, spend))
        })
        .collect()
}

async fn bounds_context(
    tx: &DatabaseTransaction,
    caller: &Caller,
    spaces: &[Uuid],
    pursuers: &HashMap<Uuid, GoalPursuer>,
) -> Result<(Option<HashMap<Uuid, String>>, HashMap<Uuid, i64>), GoalError> {
    let bare_names = if qualifies_for_caller(caller) && !pursuers.is_empty() {
        Some(agent_names(tx, spaces).await?)
    } else {
        None
    };
    let sponsored = if caller.is_agent() {
        Vec::new()
    } else {
        unique_uuids(
            &pursuers
                .values()
                .filter(|p| p.sponsor.id.to_string() == caller.person_id())
                .map(|p| p.agent.id)
                .collect::<Vec<_>>(),
        )
    };
    let prompts = if sponsored.is_empty() {
        HashMap::new()
    } else {
        TaskRepository::builder()
            .connection(tx)
            .build()
            .latest_live_numbers_for_agents(
                require_stored_id(&caller.tenant_id)?,
                require_stored_id(caller.person_id())?,
                &sponsored,
            )
            .await?
    };
    Ok((bare_names, prompts))
}

fn figures(
    state: &LibraryState,
    reports: Vec<space_goal_spend_report::Model>,
    agents: &HashMap<Uuid, super::GoalAgent>,
) -> Result<HashMap<Uuid, Vec<GoalSpendFigure>>, GoalError> {
    let mut figures = HashMap::<_, Vec<_>>::new();
    for row in reports {
        let agent = agents
            .get(&row.agent_id)
            .ok_or_else(|| anyhow::anyhow!("Missing spend agent"))?;
        let figure = figure(
            state,
            &row,
            PersonRef {
                id: agent.id,
                name: agent.name.clone(),
                former: false,
            },
        );
        figures.entry(row.goal_id).or_default().push(figure);
    }
    Ok(figures)
}

fn figure(
    state: &LibraryState,
    row: &space_goal_spend_report::Model,
    by: PersonRef,
) -> GoalSpendFigure {
    let words = message!(
        messages,
        "goal-spend-figure",
        amount = MessageValue::Text(amount(row.amount, &row.unit)),
        basis = MessageValue::Text(row.basis.replace('_', " ")),
        age = MessageValue::Text(doing_now_age(state.read_time(), row.as_of))
    )
    .english();
    GoalSpendFigure {
        by,
        amount: row.amount,
        unit: row.unit.clone(),
        basis: row.basis.clone(),
        as_of: api_time(row.as_of),
        words,
    }
}

fn render(budget: Option<super::GoalBudget>, figures: Vec<GoalSpendFigure>) -> GoalSpend {
    let mut units = BTreeMap::<String, (String, f64)>::new();
    for figure in &figures {
        let total = units
            .entry(figure.unit.to_lowercase())
            .or_insert((figure.unit.clone(), 0.0));
        total.1 += figure.amount;
    }
    let total = budget.as_ref().and_then(|b| {
        units
            .remove(&b.unit.to_lowercase())
            .map(|(_, amount)| GoalAmount {
                amount,
                unit: b.unit.clone(),
            })
    });
    let words = match (&budget, &total) {
        (Some(b), Some(total)) => message!(
            messages,
            "goal-spend-total",
            total = MessageValue::Text(amount(total.amount, &total.unit)),
            budget = MessageValue::Text(amount(b.amount, &b.unit))
        )
        .english(),
        (Some(b), None) => message!(
            messages,
            "goal-spend-nothing-budget",
            budget = MessageValue::Text(amount(b.amount, &b.unit))
        )
        .english(),
        (None, _) => {
            if units.is_empty() {
                message!(messages, "goal-spend-nothing").english()
            } else {
                units
                    .values()
                    .map(|(unit, total)| amount(*total, unit))
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
        }
    };
    let other_units = units
        .into_values()
        .map(|(unit, total)| GoalSpendWords {
            words: amount(total, &unit),
            amount: total,
            unit,
        })
        .collect();
    GoalSpend {
        budget,
        total,
        other_units,
        figures,
        coverage: None,
        stopped: Vec::new(),
        bounds: None,
        words,
    }
}

fn bounds(
    caller: &Caller,
    pursuer: &GoalPursuer,
    prompts: &HashMap<Uuid, i64>,
    agent_name: &str,
) -> GoalSpendBounds {
    let own = !caller.is_agent() && caller.person_id() == pursuer.sponsor.id.to_string();
    let vendor = if pursuer.agent.vendor.is_empty() {
        String::new()
    } else {
        message!(
            messages,
            "goal-spend-vendor",
            vendor = MessageValue::Text(pursuer.agent.vendor.clone())
        )
        .english()
    };
    let stop_route = if own {
        message!(
            messages,
            "goal-spend-stop-own",
            agent = MessageValue::Text(agent_name.to_owned()),
            vendor = MessageValue::Text(vendor)
        )
        .english()
    } else {
        message!(
            messages,
            "goal-spend-stop-other",
            sponsor = MessageValue::Text(pursuer.sponsor.name.clone()),
            agent = MessageValue::Text(agent_name.to_owned()),
            vendor = MessageValue::Text(vendor)
        )
        .english()
    };
    GoalSpendBounds {
        words: message!(messages, "goal-spend-bounds").english(),
        stop_route,
        stop_prompt: own.then(|| stop_prompt_line(prompts.get(&pursuer.agent.id).copied())),
    }
}

pub(super) async fn preview(
    write: &crate::Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<Vec<String>, GoalError> {
    let tx = write.transaction();
    let terms = crate::repository::GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let goals = from_ref(goal);
    let terms = from_ref(&terms);
    let names =
        super::words::names(tx, &caller.tenant_id, (goals, iter::empty()), terms, &[]).await?;
    let pursuers = super::pursuit::current_pursuers((tx, write.state()), caller, goals).await?;
    let mut spends = reads(
        (tx, write.state(), caller),
        goals,
        terms,
        (&names, &pursuers),
    )
    .await?;
    let spend = spends
        .remove(&goal.id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal spend"))?;
    let mut lines = vec![spend.words];
    if spend.budget.is_some() {
        lines.extend(spend.other_units.into_iter().map(|unit| unit.words));
    }
    lines.extend(
        spend
            .figures
            .into_iter()
            .map(|figure| format!("{} · {}", figure.by.name, figure.words)),
    );
    if let Some(bounds) = spend.bounds {
        lines.push(bounds.words);
        lines.push(bounds.stop_route);
    }
    Ok(lines)
}
