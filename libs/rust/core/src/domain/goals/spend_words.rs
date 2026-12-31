use crate::domain::notification_reads::format_month_day;
use crate::domain::people::people_with_former;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::iter;
use std::slice::from_ref;

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::health_inputs::RuleInputs;
use super::pursuit::named_agents;
use super::read::doing_now_age;
use super::words::{api_time, budget};
use super::{
    GoalAmount, GoalError, GoalLastSpend, GoalPursuer, GoalSpend, GoalSpendBounds, GoalSpendFigure,
    GoalSpendWords, GoalStoppedSpend,
};
use crate::domain::agent_names::{agent_names, qualifies_for_caller};
use crate::domain::agent_prompts::stop_prompt_line;
use crate::domain::stored::require_stored_id;
use crate::entity::{space_goal, space_goal_spend_report, space_goal_terms, space_task};
use crate::repository::{TaskRepository, unique_uuids};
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
    (names, pursuer, inputs): (&super::words::Names, Option<&GoalPursuer>, &RuleInputs),
) -> Result<GoalSpend, GoalError> {
    let pursuers = pursuer
        .cloned()
        .map(|pursuer| (row.id, pursuer))
        .into_iter()
        .collect();
    reads(
        at,
        from_ref(row),
        from_ref(terms),
        (names, &pursuers, inputs),
    )
    .await?
    .remove(&row.id)
    .ok_or_else(|| anyhow::anyhow!("Missing goal spend").into())
}

pub(super) async fn read_cached(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: &super::cache::GoalCache,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    (names, pursuer, inputs): (&super::words::Names, Option<&GoalPursuer>, &RuleInputs),
) -> Result<GoalSpend, GoalError> {
    let pursuers: HashMap<Uuid, GoalPursuer> = pursuer
        .cloned()
        .map(|pursuer| (row.id, pursuer))
        .into_iter()
        .collect();
    let (_, reports) = (&inputs.tasks[..], &inputs.reports[..]);
    let sponsor_ids: Vec<_> = reports
        .iter()
        .map(|r| r.sponsor_person_id.to_string())
        .collect();
    let sponsors = cache
        .people_with_former(tx, &caller.tenant_id, &sponsor_ids)
        .await?;
    let agent_ids = unique_uuids(&reports.iter().map(|r| r.agent_id).collect::<Vec<_>>());
    let agents = cache.named_agents_in_memory(Some(caller), &agent_ids)?;
    let raw: Vec<_> = cache
        .spend_reports
        .iter()
        .filter(|r| r.period_number.is_some())
        .cloned()
        .collect();
    let bare_names =
        (qualifies_for_caller(caller) && !pursuers.is_empty()).then(|| cache.agent_names());
    let prompts = sponsored_live_prompts(tx, caller, &pursuers).await?;
    assemble_spend(
        (state, caller),
        from_ref(terms),
        (&inputs.tasks, reports, &raw),
        (names, &pursuers, &agents, &sponsors),
        (&bare_names, &prompts),
    )?
    .remove(&row.id)
    .ok_or_else(|| anyhow::anyhow!("Missing goal spend").into())
}

pub(super) async fn reads(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    rows: &[space_goal::Model],
    terms: &[space_goal_terms::Model],
    (names, pursuers, inputs): (
        &super::words::Names,
        &HashMap<Uuid, GoalPursuer>,
        &RuleInputs,
    ),
) -> Result<HashMap<Uuid, GoalSpend>, GoalError> {
    let spaces = unique_uuids(&rows.iter().map(|row| row.space_id).collect::<Vec<_>>());
    let (tasks, reports) = (&inputs.tasks[..], &inputs.reports[..]);
    let sponsors = people_with_former(
        tx,
        &caller.tenant_id,
        &reports
            .iter()
            .map(|r| r.sponsor_person_id.to_string())
            .collect::<Vec<_>>(),
    )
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
    let raw = crate::repository::GoalSpendReportRepository::builder()
        .connection(tx)
        .build()
        .period_reports(
            require_stored_id(&caller.tenant_id)?,
            &rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            None,
        )
        .await?;
    let (bare_names, prompts) = bounds_context(tx, caller, &spaces, pursuers).await?;
    assemble_spend(
        (state, caller),
        terms,
        (tasks, reports, &raw),
        (names, pursuers, &agents, &sponsors),
        (&bare_names, &prompts),
    )
}

fn assemble_spend(
    (state, caller): (&LibraryState, &Caller),
    terms: &[space_goal_terms::Model],
    (tasks, reports, raw): (
        &[space_task::Model],
        &[space_goal_spend_report::Model],
        &[space_goal_spend_report::Model],
    ),
    (names, pursuers, agents, sponsors): (
        &super::words::Names,
        &HashMap<Uuid, GoalPursuer>,
        &HashMap<Uuid, super::GoalAgent>,
        &super::words::Names,
    ),
    (bare_names, prompts): (&Option<HashMap<Uuid, String>>, &HashMap<Uuid, i64>),
) -> Result<HashMap<Uuid, GoalSpend>, GoalError> {
    let mut figures = figures(state, reports, agents)?;
    terms
        .iter()
        .map(|terms| {
            let mut spend = render(
                budget(terms, names)?,
                figures.remove(&terms.goal_id).unwrap_or_default(),
            );
            apply_coverage(
                state,
                terms,
                &mut spend,
                (tasks, reports),
                (pursuers.get(&terms.goal_id), agents, sponsors),
            )?;
            add_unsplit_words(&mut spend, terms, reports, raw);
            spend.bounds = pursuers.get(&terms.goal_id).map(|pursuer| {
                let agent_name = bare_names
                    .as_ref()
                    .and_then(|names| names.get(&pursuer.agent.id))
                    .map_or(pursuer.agent.name.as_str(), String::as_str);
                bounds(caller, pursuer, prompts, agent_name)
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
    let prompts = sponsored_live_prompts(tx, caller, pursuers).await?;
    Ok((bare_names, prompts))
}

async fn sponsored_live_prompts(
    tx: &DatabaseTransaction,
    caller: &Caller,
    pursuers: &HashMap<Uuid, GoalPursuer>,
) -> Result<HashMap<Uuid, i64>, GoalError> {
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
    if sponsored.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .latest_live_numbers_for_agents(
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(caller.person_id())?,
            &sponsored,
        )
        .await?)
}

fn figures(
    state: &LibraryState,
    reports: &[space_goal_spend_report::Model],
    agents: &HashMap<Uuid, super::GoalAgent>,
) -> Result<HashMap<Uuid, Vec<GoalSpendFigure>>, GoalError> {
    let mut figures = HashMap::<_, Vec<_>>::new();
    for row in reports.iter().filter(|r| r.unsplit_amount.is_none()) {
        let agent = agents
            .get(&row.agent_id)
            .ok_or_else(|| anyhow::anyhow!("Missing spend agent"))?;
        let figure = figure(
            state,
            row,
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
    let (tasks, reports) =
        super::health_inputs::spend_inputs((tx, write.state()), goals, write.state().read_time())
            .await?;
    let mut inputs = RuleInputs::default();
    inputs.tasks = tasks;
    inputs.reports = reports;
    let mut spends = reads(
        (tx, write.state(), caller),
        goals,
        terms,
        (&names, &pursuers, &inputs),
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

fn stopped(
    state: &LibraryState,
    row: &space_goal_spend_report::Model,
    agents: &HashMap<Uuid, super::GoalAgent>,
    sponsors: &super::words::Names,
) -> Result<GoalStoppedSpend, GoalError> {
    let named = agents
        .get(&row.agent_id)
        .ok_or_else(|| anyhow::anyhow!("Missing spend agent"))?;
    let agent = PersonRef {
        id: named.id,
        name: named.name.clone(),
        former: false,
    };
    let sponsor = super::words::person(sponsors, row.sponsor_person_id)?;
    let words = message!(
        messages,
        "goal-spend-reports-stopped",
        days = MessageValue::Count((state.read_time() - row.as_of.to_utc()).num_days()),
        agent = MessageValue::Text(agent.name.clone()),
        date = MessageValue::Text(format_month_day(row.as_of)),
        sponsor = MessageValue::Text(sponsor.name.clone())
    )
    .english();
    Ok(GoalStoppedSpend {
        agent,
        sponsor,
        last: GoalLastSpend {
            amount: row.unsplit_amount.unwrap_or(row.amount),
            unit: row.unit.clone(),
            as_of: api_time(row.as_of),
        },
        words,
    })
}

fn apply_coverage(
    state: &LibraryState,
    terms: &space_goal_terms::Model,
    spend: &mut GoalSpend,
    (tasks, coverage_reports): (&[space_task::Model], &[space_goal_spend_report::Model]),
    (pursuer, agents, sponsors): (
        Option<&GoalPursuer>,
        &HashMap<Uuid, super::GoalAgent>,
        &super::words::Names,
    ),
) -> Result<(), GoalError> {
    if let Some(unit) = terms.budget_unit.as_deref() {
        let (covered, missing, _) = super::health_inputs::coverage(
            (tasks, coverage_reports),
            (terms.goal_id, pursuer.map(|p| p.agent.id), unit),
            (
                state.read_time(),
                state.settings().core.tasks.goal_spend_fresh_for,
            ),
        );
        spend.coverage = Some(covered);
        if !covered && spend.total.is_some() {
            spend.words = message!(
                messages,
                "goal-spend-partly-reported",
                total = MessageValue::Text(spend.words.clone())
            )
            .english();
        }
        spend.stopped = coverage_reports
            .iter()
            .filter(|r| {
                r.goal_id == terms.goal_id
                    && r.unit_key == unit.to_lowercase()
                    && missing.contains(&r.agent_id)
            })
            .map(|r| stopped(state, r, agents, sponsors))
            .collect::<Result<_, _>>()?;
    }
    Ok(())
}

fn add_unsplit_words(
    spend: &mut GoalSpend,
    terms: &space_goal_terms::Model,
    reports: &[space_goal_spend_report::Model],
    raw: &[space_goal_spend_report::Model],
) {
    if let Some(period) = &terms.period {
        for report in reports
            .iter()
            .filter(|r| r.goal_id == terms.goal_id && r.unsplit_amount.is_some())
        {
            spend.words.push_str(" · ");
            spend
                .words
                .push_str(&super::standing_reads::unsplit_words(raw, report, period));
        }
    }
}
