use std::collections::HashMap;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::health::{HealthRule, reason_rule};
use super::health_inputs::RuleInputs;
use super::{GoalError, words};
use crate::domain::people::people_with_former;
use crate::domain::request_reads::conceals_request_details;
use crate::entity::{space_goal, space_goal_period, space_goal_pursuit, space_goal_terms};
use crate::repository::{GoalTermsRepository, unique_uuids};
use crate::{Caller, LibraryState};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct HealthRead {
    pub ready: bool,
    reasons: HashMap<HealthRule, String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ReasonContext<'a> {
    pub goal: &'a space_goal::Model,
    pub terms: &'a space_goal_terms::Model,
    pub inputs: &'a RuleInputs,
    pub pursuit: Option<&'a space_goal_pursuit::Model>,
    pub agent: &'a str,
    pub people: &'a words::Names,
    pub now: DateTime<Utc>,
    pub redacted: bool,
}

impl HealthRead {
    pub(super) fn reason(&self, rule: &HealthRule) -> String {
        self.reasons.get(rule).cloned().unwrap_or_default()
    }

    pub(super) fn reason_index(
        &self,
        rules: &[HealthRule],
        row: &space_goal::Model,
    ) -> Option<usize> {
        reason_rule(rules, row.health.as_deref(), self.ready)
    }
}

pub(super) async fn load(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, Option<&Caller>),
    goals: &[space_goal::Model],
    inputs: &RuleInputs,
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, HealthRead>, GoalError> {
    if goals.is_empty() {
        return Ok(HashMap::new());
    }
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(
            &goals
                .iter()
                .map(|g| (g.id, g.terms_version))
                .collect::<Vec<_>>(),
        )
        .await?;
    load_with_terms((tx, state, caller), goals, inputs, &terms, now).await
}

pub(super) async fn load_with_terms(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, Option<&Caller>),
    goals: &[space_goal::Model],
    inputs: &RuleInputs,
    terms: &[space_goal_terms::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, HealthRead>, GoalError> {
    load_with_readers((tx, state, caller, caller), goals, inputs, terms, now).await
}

async fn load_with_readers(
    (tx, state, caller, name_reader): (
        &DatabaseTransaction,
        &LibraryState,
        Option<&Caller>,
        Option<&Caller>,
    ),
    goals: &[space_goal::Model],
    inputs: &RuleInputs,
    terms: &[space_goal_terms::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, HealthRead>, GoalError> {
    let ids = unique_uuids(&goals.iter().map(|g| g.id).collect::<Vec<_>>());
    let periods = super::periods::health_rows(tx, &ids, now).await?;
    let pursuits = super::pursuit::latest_at(tx, &ids, now).await?;
    let (agents, people) =
        reason_names((tx, state, name_reader), goals, (&pursuits, inputs)).await?;
    let redacted = match caller {
        Some(caller) => conceals_request_details(state, tx, caller).await?,
        None => true,
    };
    assemble_reads(
        (state, now),
        goals,
        inputs,
        terms,
        (&periods, &pursuits, &agents, &people, redacted),
    )
}

pub(super) fn load_from_cache(
    (state, caller): (&LibraryState, Option<&Caller>),
    goal: &space_goal::Model,
    inputs: &RuleInputs,
    cache: &super::cache::GoalCache,
    qualify_for_caller: bool,
) -> Result<HashMap<Uuid, HealthRead>, GoalError> {
    let now = cache.read_time;
    let terms = cache
        .terms_at(goal.terms_version)
        .ok_or(GoalError::NotFound)?;
    let standing_first = cache.standing_clock_at(now).map(|c| c.first_number);
    let periods: Vec<_> = cache
        .periods
        .iter()
        .filter(|p| standing_first.is_none_or(|first| p.number >= first))
        .cloned()
        .collect();
    let pursuits: Vec<_> = cache.latest_pursuit_at(now).into_iter().collect();
    let agent_ids: Vec<_> = pursuits.iter().map(|p| p.agent_id).collect();
    let reader = qualify_for_caller.then_some(caller).flatten();
    let agents = cache.named_agents_in_memory(reader, &agent_ids)?;
    let redacted = match caller {
        Some(_) => cache.conceals_request_details,
        None => true,
    };
    assemble_reads(
        (state, now),
        from_ref(goal),
        inputs,
        from_ref(terms),
        (&periods, &pursuits, &agents, &cache.people, redacted),
    )
}

fn assemble_reads(
    (state, now): (&LibraryState, DateTime<Utc>),
    goals: &[space_goal::Model],
    inputs: &RuleInputs,
    terms: &[space_goal_terms::Model],
    (periods, pursuits, agents, people, redacted): (
        &[space_goal_period::Model],
        &[space_goal_pursuit::Model],
        &HashMap<Uuid, super::GoalAgent>,
        &words::Names,
        bool,
    ),
) -> Result<HashMap<Uuid, HealthRead>, GoalError> {
    let mut reads = HashMap::new();
    for goal in goals {
        let terms = terms
            .iter()
            .find(|t| t.goal_id == goal.id)
            .ok_or(GoalError::NotFound)?;
        let pursuit = pursuits
            .iter()
            .find(|p| p.goal_id == goal.id && p.ended_at.is_none());
        let agent = pursuit
            .and_then(|p| agents.get(&p.agent_id))
            .map_or("", |a| a.name.as_str());
        let context = ReasonContext {
            goal,
            terms,
            inputs,
            pursuit,
            agent,
            people,
            now,
            redacted,
        };
        let ready = ready_at(periods, goal, now);
        let reasons = render_reasons(&context, &state.settings().core.tasks)?;
        reads.insert(goal.id, HealthRead { ready, reasons });
    }
    Ok(reads)
}

fn render_reasons(
    context: &ReasonContext<'_>,
    settings: &crate::TaskSettings,
) -> Result<HashMap<HealthRule, String>, GoalError> {
    let rules: Vec<HealthRule> = context
        .goal
        .health_rules
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default();
    let reasons = rules
        .into_iter()
        .map(|rule| (rule, words::health_rule_reason(rule, context, settings)))
        .collect();
    Ok(reasons)
}

async fn reason_names(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, Option<&Caller>),
    goals: &[space_goal::Model],
    (pursuits, inputs): (&[space_goal_pursuit::Model], &RuleInputs),
) -> Result<(HashMap<Uuid, super::GoalAgent>, words::Names), GoalError> {
    let Some(first) = goals.first() else {
        return Ok((HashMap::new(), HashMap::new()));
    };
    let spaces = unique_uuids(&goals.iter().map(|g| g.space_id).collect::<Vec<_>>());
    let agents = super::pursuit::named_agents(
        (tx, state),
        &first.tenant_id.to_string(),
        &spaces,
        &pursuits.iter().map(|p| p.agent_id).collect::<Vec<_>>(),
        caller,
    )
    .await?;
    let people = people_with_former(
        tx,
        &first.tenant_id.to_string(),
        &inputs
            .questions
            .iter()
            .filter_map(|q| q.waits_on.map(|id| id.to_string()))
            .collect::<Vec<_>>(),
    )
    .await?;
    Ok((agents, people))
}

fn ready_at(
    periods: &[space_goal_period::Model],
    goal: &space_goal::Model,
    now: DateTime<Utc>,
) -> bool {
    let periods: Vec<_> = periods
        .iter()
        .filter(|p| p.goal_id == goal.id)
        .cloned()
        .collect();
    super::periods::active_periods(&periods, goal.active_since.to_utc())
        .first()
        .is_some_and(|p| p.due_at <= now)
}
