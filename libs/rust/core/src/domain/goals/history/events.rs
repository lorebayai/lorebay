use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_messages::{Catalogs, Value as MessageValue, message};
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, ExprTrait, JoinType, QueryFilter,
    QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::chapters::Chapter;
use super::super::check_state::NOT_CHECKED;
use super::super::periods::StandingClock;
use super::super::spend::period_reports;
use super::super::standing_reads::{
    period_over_budget, period_spend_amounts, sum_amounts, unsplit_words,
};
use super::super::{GoalAmount, GoalError, compute_diff};
use super::{GoalChapterEvent, Names, api_time};
use crate::domain::request_reads::waiting_notice_parts;
use crate::domain::stored::stored_id;
use crate::entity::{
    space_goal, space_goal_finding, space_goal_period, space_goal_plan, space_goal_plan_item,
    space_goal_pursuit, space_goal_round, space_goal_spend_report, space_goal_term_check,
    space_goal_terms, space_goal_update, space_person_request, space_task, space_task_result,
};
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPlanItemRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRoundRepository, GoalSpendReportRepository, GoalTermCheckRepository,
    GoalUpdateRepository, PersonRequestRepository,
};
use crate::{PersonRequestStatus, ServerWordsInput, StoredReason, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain::goals) struct Records {
    pub(in crate::domain::goals) plans: Vec<space_goal_plan::Model>,
    pub(in crate::domain::goals) items: Vec<space_goal_plan_item::Model>,
    pub(in crate::domain::goals) terms: Vec<space_goal_terms::Model>,
    pub(in crate::domain::goals) term_checks: Vec<space_goal_term_check::Model>,
    pub(in crate::domain::goals) findings: Vec<space_goal_finding::Model>,
    pub(in crate::domain::goals) pursuits: Vec<space_goal_pursuit::Model>,
    pub(in crate::domain::goals) updates: Vec<space_goal_update::Model>,
    spend: Vec<space_goal_spend_report::Model>,
    pub(in crate::domain::goals) rounds: Vec<space_goal_round::Model>,
    pub(in crate::domain::goals) checks: HashMap<Uuid, i64>,
    pub(in crate::domain::goals) standing: Option<StandingClock>,
    requests: Vec<space_person_request::Model>,
    task_failures: Vec<DateTime<FixedOffset>>,
    result_failures: Vec<DateTime<FixedOffset>>,
}

impl Records {
    pub async fn load(
        tx: &DatabaseTransaction,
        (goal, terms): (&space_goal::Model, Vec<space_goal_terms::Model>),
        chapters: &[Chapter],
        now: DateTime<Utc>,
    ) -> Result<Self, GoalError> {
        let through = chapters.first().and_then(|c| c.end);
        let after = chapters.last().and_then(|c| c.after);
        let rounds = GoalRoundRepository::builder()
            .connection(tx)
            .build()
            .history_between((goal.tenant_id, goal.id), (after, through))
            .await?;
        let plans = GoalPlanRepository::builder()
            .connection(tx)
            .build()
            .history_through(goal.tenant_id, goal.id, through)
            .await?;
        let items = GoalPlanItemRepository::builder()
            .connection(tx)
            .build()
            .for_plans(goal.tenant_id, &history_plan_ids(&plans, chapters))
            .await?;
        let findings = GoalFindingRepository::builder()
            .connection(tx)
            .build()
            .history_through(goal.tenant_id, goal.id, through)
            .await?;
        let pursuits = GoalPursuitRepository::builder()
            .connection(tx)
            .build()
            .history_through((goal.tenant_id, goal.id), through)
            .await?;
        let updates = history_updates(tx, goal, chapters).await?;
        let (spend, standing) = load_spend(tx, goal, through).await?;
        let term_checks = GoalTermCheckRepository::builder()
            .connection(tx)
            .build()
            .for_goals(goal.tenant_id, &[goal.id])
            .await?;
        let checks = check_numbers(tx, goal.id).await?;
        let requests = PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .goal_request_history_through((goal.tenant_id, goal.id), through, now)
            .await?;
        let (task_failures, result_failures) = load_failures(tx, goal).await?;
        Ok(Self {
            standing,
            plans,
            items,
            terms,
            term_checks,
            findings,
            pursuits,
            updates,
            spend,
            rounds,
            checks,
            requests,
            task_failures,
            result_failures,
        })
    }

    pub async fn load_with_cache(
        tx: &DatabaseTransaction,
        goal: &space_goal::Model,
        chapters: &[Chapter],
        cache: &super::super::cache::GoalCache,
    ) -> Result<Self, GoalError> {
        let through = chapters.first().and_then(|c| c.end);
        let after = chapters.last().and_then(|c| c.after);
        let rounds = GoalRoundRepository::builder()
            .connection(tx)
            .build()
            .history_between((goal.tenant_id, goal.id), (after, through))
            .await?;
        let plans = cached_until(&cache.plans, through, |p| p.created_at);
        let items = GoalPlanItemRepository::builder()
            .connection(tx)
            .build()
            .for_plans(goal.tenant_id, &history_plan_ids(&plans, chapters))
            .await?;
        let period_ids: HashSet<_> = chapters
            .iter()
            .flat_map(|c| c.periods.iter().map(|p| p.id))
            .collect();
        let spend_through = (goal.kind != "standing").then_some(through).flatten();
        let mut spend = cached_until(&cache.spend_reports, spend_through, |r| r.created_at);
        spend.sort_by_key(|a| (a.created_at, a.id));
        let (task_failures, result_failures) = load_failures(tx, goal).await?;
        Ok(Self {
            standing: cache.standing_clock_at(goal.updated_at.to_utc()),
            plans,
            items,
            terms: cache.terms.clone(),
            term_checks: cache.term_checks.clone(),
            findings: cached_until(&cache.findings, through, |f| f.created_at),
            pursuits: cached_until(&cache.pursuits, through, |p| p.started_at),
            updates: cache
                .updates
                .iter()
                .filter(|u| period_ids.contains(&u.period_id))
                .cloned()
                .collect(),
            spend,
            rounds,
            checks: cache.identities.iter().map(|c| (c.id, c.number)).collect(),
            requests: cached_history_requests(cache, through),
            task_failures,
            result_failures,
        })
    }

    pub fn people(&self) -> Vec<String> {
        self.terms
            .iter()
            .map(|r| r.made_by_person_id)
            .chain(self.findings.iter().map(|r| r.person_id))
            .chain(self.plans.iter().map(|r| r.person_id))
            .chain(self.pursuits.iter().map(|r| r.sponsor_person_id))
            .chain(self.updates.iter().map(|r| r.sponsor_person_id))
            .chain(self.rounds.iter().map(|r| r.person_id))
            .chain(self.spend.iter().map(|r| r.sponsor_person_id))
            .chain(self.requests.iter().flat_map(|r| {
                [
                    Some(r.requested_by),
                    r.waits_on,
                    r.decided_by,
                    r.values
                        .as_ref()
                        .and_then(|v| v["previous_owner"].as_str())
                        .and_then(stored_id),
                ]
                .into_iter()
                .flatten()
            }))
            .map(|id| id.to_string())
            .collect()
    }

    pub fn has_failure(&self, chapter: &Chapter) -> bool {
        self.findings.iter().any(|finding| {
            chapter.contains(finding.created_at)
                && finding.verdict == "failed"
                && finding.sets_state
        }) || self.task_failures.iter().any(|at| chapter.contains(*at))
            || self.result_failures.iter().any(|at| chapter.contains(*at))
    }

    pub fn closing_headline(&self, period: &space_goal_period::Model) -> Option<String> {
        self.updates
            .iter()
            .filter(|u| {
                u.period_id == period.id && period.ended_at.is_some_and(|end| u.created_at <= end)
            })
            .min_by_key(|u| (u.created_at, u.id))
            .map(|u| u.headline.clone())
    }

    pub fn events(
        &self,
        chapter: &Chapter,
        goal: &space_goal::Model,
        names: &Names,
        presentation: (&Catalogs, Option<&ServerWordsInput>),
    ) -> Vec<GoalChapterEvent> {
        let mut events = Vec::new();
        for row in self
            .rounds
            .iter()
            .filter(|r| chapter.contains(r.created_at))
        {
            events.push(event(
                "round",
                (row.id, row.created_at),
                names.actor(row.person_id, Some(row.agent_id)),
                message!(
                    messages,
                    "goal-history-round",
                    number = count(row.number),
                    headline = text(&row.headline)
                )
                .english(),
            ));
        }
        self.plan_events(chapter, names, &mut events);
        self.check_events(chapter, names, &mut events);
        self.terms_events(chapter, names, &mut events);
        self.pursuit_events(chapter, goal, names, &mut events);
        self.update_events(chapter, goal, names, &mut events);
        self.spend_events(chapter, names, &mut events);
        period_result_events(chapter, &mut events);
        self.block_events(chapter, names, presentation.0, &mut events);
        if let Some(period) = chapter
            .periods
            .iter()
            .find(|p| p.finish_state.is_some() && p.ended_at.is_some_and(|at| chapter.contains(at)))
        {
            finish_event(period, goal, names, &mut events);
        }
        events.sort_by(|a, b| (&a.at.0, &a.id, &a.kind).cmp(&(&b.at.0, &b.id, &b.kind)));
        for event in &mut events {
            event.chapter = chapter.number;
            if let Some(words) = presentation.1
                && matches!(event.kind.as_str(), "blocked" | "unblocked")
            {
                let status = if event.kind == "blocked" {
                    PersonRequestStatus::Pending
                } else {
                    PersonRequestStatus::Resolved
                };
                event.words = waiting_notice_parts((&event.id.to_string(), None), words, status).0;
                event.by.clear();
            }
        }
        events
    }

    fn plan_events(&self, chapter: &Chapter, names: &Names, events: &mut Vec<GoalChapterEvent>) {
        for row in self.plans.iter().filter(|r| chapter.contains(r.created_at)) {
            let base = self.plans.iter().find(|p| p.number == row.base);
            let diff = self.diff(base, Some(row));
            events.push(event(
                "plan_revision",
                (row.id, row.created_at),
                names.actor(row.person_id, Some(row.agent_id)),
                message!(
                    messages,
                    "goal-history-plan",
                    number = count(row.number),
                    reason = text(&row.reason),
                    diff = text(&diff)
                )
                .english(),
            ));
        }
    }

    fn check_events(&self, chapter: &Chapter, names: &Names, events: &mut Vec<GoalChapterEvent>) {
        let mut previous = HashMap::new();
        for row in &self.findings {
            let before = previous
                .insert((row.check_id, row.wording_version), row.state.as_str())
                .unwrap_or(NOT_CHECKED);
            if before == row.state || !chapter.contains(row.created_at) {
                continue;
            }
            let number = self.checks.get(&row.check_id).copied().unwrap_or_default();
            let actor = names.actor(row.person_id, row.agent_id);
            events.push(event(
                "check_changed",
                (row.id, row.created_at),
                actor.clone(),
                message!(
                    messages,
                    "goal-history-check",
                    number = count(number),
                    before = text(before),
                    after = text(&row.state),
                    actor = text(&actor)
                )
                .english(),
            ));
        }
    }

    fn terms_events(&self, chapter: &Chapter, names: &Names, events: &mut Vec<GoalChapterEvent>) {
        let previous_end = chapter.previous_finish.as_deref();
        for (index, row) in self
            .terms
            .iter()
            .filter(|r| chapter.contains(r.made_at))
            .enumerate()
        {
            let actor = names.person(row.made_by_person_id);
            events.push(event(
                "terms_version",
                (row.id, row.made_at),
                actor.clone(),
                message!(
                    messages,
                    "goal-history-terms",
                    number = count(row.version),
                    actor = text(&actor),
                    channel = text(&row.made_channel)
                )
                .english(),
            ));
            if index != 0 {
                continue;
            }
            let (kind, words) = match previous_end {
                Some("proposed") => (
                    "approved_again",
                    message!(
                        messages,
                        "goal-history-approved-again",
                        actor = text(&actor)
                    )
                    .english(),
                ),
                Some("achieved" | "dropped") => (
                    "reopened",
                    message!(messages, "goal-history-reopened", actor = text(&actor)).english(),
                ),
                _ => continue,
            };
            events.push(event(kind, (row.id, row.made_at), actor, words));
        }
    }

    fn pursuit_events(
        &self,
        chapter: &Chapter,
        goal: &space_goal::Model,
        names: &Names,
        events: &mut Vec<GoalChapterEvent>,
    ) {
        for row in &self.pursuits {
            let actor = names.actor(row.sponsor_person_id, Some(row.agent_id));
            if chapter.contains(row.started_at) {
                let previous = self
                    .pursuits
                    .iter()
                    .filter(|p| {
                        p.id != row.id && p.ended_at.is_some_and(|end| end <= row.started_at)
                    })
                    .max_by_key(|p| (p.ended_at, p.id));
                let words = previous.map_or_else(
                    || {
                        message!(
                            messages,
                            "goal-history-pursuit-started",
                            actor = text(&actor)
                        )
                        .english()
                    },
                    |p| {
                        message!(
                            messages,
                            "goal-history-takeover",
                            actor = text(&actor),
                            previous = text(&names.actor(p.sponsor_person_id, Some(p.agent_id)))
                        )
                        .english()
                    },
                );
                events.push(event(
                    "pursuit_started",
                    (row.id, row.started_at),
                    actor.clone(),
                    words,
                ));
            }
            if let Some(end) = row.ended_at.filter(|at| chapter.contains(*at)) {
                events.push(pursuit_stop_event(row, (goal, end), actor));
            }
        }
    }

    fn update_events(
        &self,
        chapter: &Chapter,
        goal: &space_goal::Model,
        names: &Names,
        events: &mut Vec<GoalChapterEvent>,
    ) {
        for row in &self.updates {
            let Some(period) = chapter.periods.iter().find(|p| p.id == row.period_id) else {
                continue;
            };
            let late = period.ended_at.is_some_and(|end| row.created_at > end);
            let from = self
                .standing
                .as_ref()
                .is_some_and(|s| period.number >= s.first_number)
                .then_some(period.starts_at);
            let (checks_passed, checks_total) = super::super::check_state::counts_at(
                (goal, row.created_at, from),
                &self.terms,
                &self.term_checks,
                &self.findings,
            );
            let mut item = event(
                "update",
                (row.id, row.created_at),
                names.actor(row.sponsor_person_id, Some(row.agent_id)),
                message!(
                    messages,
                    "goal-history-update",
                    headline = text(&row.headline),
                    health = text(&row.health),
                    done = text(if row.done { "done" } else { "open" }),
                    late = text(if late { "late" } else { "on_time" })
                )
                .english(),
            );
            item.checks_passed = Some(checks_passed);
            item.checks_total = Some(checks_total);
            events.push(item);
        }
    }

    fn block_events(
        &self,
        chapter: &Chapter,
        names: &Names,
        catalogs: &Catalogs,
        events: &mut Vec<GoalChapterEvent>,
    ) {
        for row in &self.requests {
            if row.kind == "ownership" {
                ownership_events(row, chapter, names, events);
                continue;
            }
            if chapter.contains(row.created_at) {
                let on = row
                    .waits_on
                    .or(row.decided_by.filter(|_| row.status == "resolved"));
                events.push(event(
                    "blocked",
                    (row.id, row.created_at),
                    names.actor(row.requested_by, row.requester_agent_id),
                    message!(
                        messages,
                        "goal-history-blocked",
                        named = text(if on.is_some() { "yes" } else { "no" }),
                        person = text(&on.map(|id| names.person(id)).unwrap_or_default()),
                        needs = text(row.prompt.as_deref().unwrap_or_default())
                    )
                    .english(),
                ));
            }
            if !matches!(row.status.as_str(), "resolved" | "withdrawn") {
                continue;
            }
            let Some(at) = row.decided_at.filter(|at| chapter.contains(*at)) else {
                continue;
            };
            let actor = row
                .decided_by
                .map(|id| names.person(id))
                .unwrap_or_default();
            let words = if row.status == "resolved" {
                message!(
                    messages,
                    "goal-history-unblocked",
                    actor = text(&actor),
                    answer = text(row.resolution_text.as_deref().unwrap_or_default())
                )
                .english()
            } else {
                let reason = StoredReason::request(row).map(|r| r.message(catalogs).english());
                message!(
                    messages,
                    "goal-history-block-withdrawn",
                    present = text(if reason.is_some() { "yes" } else { "no" }),
                    reason = text(reason.as_deref().unwrap_or_default())
                )
                .english()
            };
            events.push(event("unblocked", (row.id, at), actor, words));
        }
    }

    pub fn plan_change(&self, chapter: &Chapter) -> String {
        let before = chapter.after.and_then(|at| self.plan_at(Some(at)));
        let after = self.plan_at(chapter.end);
        let diff = self.diff(before, after);
        message!(messages, "goal-history-plan-change", diff = text(&diff)).english()
    }

    fn plan_at(&self, at: Option<DateTime<FixedOffset>>) -> Option<&space_goal_plan::Model> {
        self.plans
            .iter()
            .filter(|p| at.is_none_or(|at| p.created_at <= at))
            .max_by_key(|p| p.number)
    }

    fn diff(
        &self,
        before: Option<&space_goal_plan::Model>,
        after: Option<&space_goal_plan::Model>,
    ) -> String {
        let items = |plan: Option<&space_goal_plan::Model>| {
            self.items
                .iter()
                .filter(|item| plan.is_some_and(|plan| plan.id == item.plan_id))
                .cloned()
                .collect::<Vec<_>>()
        };
        compute_diff(
            (before.map_or(0, |p| p.number), &items(before)),
            &items(after),
        )
        .words
    }

    pub fn standing_start(&self, chapter: &Chapter) -> Option<DateTime<FixedOffset>> {
        let period = chapter.periods.first()?;
        self.terms
            .iter()
            .any(|terms| {
                terms.period.is_some()
                    && if terms.version == 1 {
                        period.starts_at >= terms.made_at
                    } else {
                        period.starts_at > terms.made_at
                    }
            })
            .then_some(period.starts_at)
    }

    pub fn standing_period<'a>(
        &self,
        chapter: &'a Chapter,
    ) -> Option<&'a space_goal_period::Model> {
        let end = chapter.end?;
        self.standing_start(chapter)?;
        chapter
            .periods
            .iter()
            .find(|p| standing_period_end(p) == end)
    }

    pub fn standing_terms(&self, chapter: &Chapter) -> Option<&space_goal_terms::Model> {
        self.terms
            .iter()
            .filter(|t| chapter.end.is_none_or(|at| t.made_at <= at))
            .max_by_key(|t| t.version)
    }

    pub fn period_result(&self, chapter: &Chapter) -> Option<String> {
        let period = self.standing_period(chapter)?;
        period.result.as_deref().map(|result| {
            if period.outcome.as_deref() == Some("skipped") {
                "skipped".to_owned()
            } else {
                result.to_owned()
            }
        })
    }

    pub fn over_budget(&self, chapter: &Chapter, spend: &[GoalAmount]) -> Option<bool> {
        self.standing_start(chapter)?;
        period_over_budget(spend, self.standing_terms(chapter))
    }

    pub fn spend(&self, chapter: &Chapter) -> Vec<GoalAmount> {
        let reports = self.chapter_spend(chapter);
        if self.standing_start(chapter).is_some() {
            return period_spend_amounts(&reports);
        }
        sum_amounts(reports.iter().filter(|r| r.unsplit_amount.is_none()))
    }

    fn chapter_spend(&self, chapter: &Chapter) -> Vec<space_goal_spend_report::Model> {
        if let Some(clock) = self
            .standing
            .as_ref()
            .filter(|c| chapter.periods.iter().any(|p| p.number >= c.first_number))
        {
            return chapter
                .periods
                .iter()
                .filter(|p| p.number >= clock.first_number)
                .flat_map(|p| period_reports(&self.spend, p.goal_id, clock.number(p)))
                .collect();
        }
        let mut latest = BTreeMap::new();
        for row in self
            .spend
            .iter()
            .filter(|r| chapter.end.is_none_or(|end| r.created_at <= end))
        {
            let key = (row.agent_id, row.unit_key.clone());
            let previous: &mut &space_goal_spend_report::Model = latest.entry(key).or_insert(row);
            if (row.as_of, row.created_at, row.id)
                > (previous.as_of, previous.created_at, previous.id)
            {
                *previous = row;
            }
        }
        latest.into_values().cloned().collect()
    }

    fn spend_events(&self, chapter: &Chapter, names: &Names, events: &mut Vec<GoalChapterEvent>) {
        let Some(clock) = &self.standing else {
            return;
        };
        for row in self
            .chapter_spend(chapter)
            .iter()
            .filter(|r| r.unsplit_amount.is_some())
        {
            events.push(event(
                "spend_unsplit",
                (row.id, row.created_at),
                names.actor(row.sponsor_person_id, Some(row.agent_id)),
                unsplit_words(&self.spend, row, &clock.period),
            ));
        }
    }
}

fn standing_period_end(period: &space_goal_period::Model) -> DateTime<FixedOffset> {
    period
        .ended_at
        .filter(|_| period.outcome.as_deref() == Some("ended"))
        .map_or(period.due_at, |end| Ord::min(period.due_at, end))
}

async fn history_updates(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    chapters: &[Chapter],
) -> Result<Vec<space_goal_update::Model>, GoalError> {
    Ok(GoalUpdateRepository::builder()
        .connection(tx)
        .build()
        .for_periods(
            (goal.tenant_id, goal.id),
            &chapters
                .iter()
                .flat_map(|c| c.periods.iter().map(|p| p.id))
                .collect::<Vec<_>>(),
        )
        .await?)
}

fn ownership_events(
    row: &space_person_request::Model,
    chapter: &Chapter,
    names: &Names,
    events: &mut Vec<GoalChapterEvent>,
) {
    if chapter.contains(row.created_at) {
        let words = message!(
            messages,
            "goal-history-offered",
            offerer = text(&names.person(row.requested_by))
        )
        .english();
        events.push(event(
            "offered",
            (row.id, row.created_at),
            names.person(row.requested_by),
            words,
        ));
    }
    let Some(at) = row
        .decided_at
        .filter(|at| chapter.contains(*at) && row.status == "resolved")
    else {
        return;
    };
    let Some(actor) = row.decided_by else {
        return;
    };
    let name = names.person(actor);
    if row.resolution_decision.as_deref() == Some("accept_goal") {
        let previous = row
            .values
            .as_ref()
            .and_then(|v| v["previous_owner"].as_str())
            .and_then(stored_id)
            .map(|id| names.person(id))
            .unwrap_or_default();
        events.push(event(
            "owner_changed",
            (row.id, at),
            name.clone(),
            message!(
                messages,
                "goal-history-owner-changed",
                person = text(&name),
                previous = text(&previous)
            )
            .english(),
        ));
    } else if row.resolution_decision.as_deref() == Some("decline_goal") {
        events.push(event(
            "offer_declined",
            (row.id, at),
            name.clone(),
            message!(
                messages,
                "goal-history-offer-declined",
                person = text(&name)
            )
            .english(),
        ));
    }
}

fn history_plan_ids(plans: &[space_goal_plan::Model], chapters: &[Chapter]) -> Vec<Uuid> {
    let mut numbers = HashSet::new();
    for plan in plans
        .iter()
        .filter(|p| chapters.iter().any(|c| c.contains(p.created_at)))
    {
        numbers.extend([plan.number, plan.base]);
    }
    for chapter in chapters {
        for at in [chapter.after, chapter.end] {
            if let Some(plan) = plans
                .iter()
                .filter(|p| at.is_none_or(|at| p.created_at <= at))
                .max_by_key(|p| p.number)
            {
                numbers.insert(plan.number);
            }
        }
    }
    plans
        .iter()
        .filter(|p| numbers.contains(&p.number))
        .map(|p| p.id)
        .collect()
}

fn event(
    kind: &str,
    (id, at): (Uuid, DateTime<FixedOffset>),
    by: String,
    words: String,
) -> GoalChapterEvent {
    GoalChapterEvent {
        kind: kind.into(),
        id,
        chapter: 0,
        at: api_time(at),
        by,
        words,
        checks_passed: None,
        checks_total: None,
    }
}

fn period_result_events(chapter: &Chapter, events: &mut Vec<GoalChapterEvent>) {
    for period in chapter.periods.iter().filter(|p| p.result.is_some()) {
        events.push(event(
            "period_ended",
            (period.id, period.due_at),
            String::new(),
            message!(
                messages,
                "goal-standing-result",
                result = text(period.result.as_deref().unwrap_or_default())
            )
            .english(),
        ));
    }
}

fn finish_event(
    period: &space_goal_period::Model,
    goal: &space_goal::Model,
    names: &Names,
    events: &mut Vec<GoalChapterEvent>,
) {
    let (Some(state), Some(person), Some(at)) = (
        &period.finish_state,
        period.finished_by_person_id,
        period.ended_at,
    ) else {
        return;
    };
    let actor = names.person(person);
    let kind = if state == "proposed" {
        "returned_to_proposed"
    } else {
        state.as_str()
    };
    let words = message!(
        messages,
        "goal-history-finished",
        goal = text(&format!("G-{}", goal.number)),
        state = text(state),
        actor = text(&actor),
        reason = text(period.finish_reason.as_deref().unwrap_or_default())
    )
    .english();
    events.push(event(kind, (period.id, at), actor, words));
}

fn text(value: &str) -> MessageValue {
    MessageValue::Text(value.into())
}
fn count(value: i64) -> MessageValue {
    MessageValue::Count(value)
}

async fn check_numbers(
    tx: &DatabaseTransaction,
    goal: Uuid,
) -> Result<HashMap<Uuid, i64>, GoalError> {
    Ok(GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal)
        .await?
        .into_iter()
        .map(|check| (check.id, check.number))
        .collect())
}

type FailureRow = (
    Uuid,
    String,
    Option<DateTime<FixedOffset>>,
    DateTime<FixedOffset>,
    Option<i64>,
    Option<String>,
    Option<DateTime<FixedOffset>>,
    Option<DateTime<FixedOffset>>,
);

async fn load_failures(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
) -> Result<(Vec<DateTime<FixedOffset>>, Vec<DateTime<FixedOffset>>), GoalError> {
    let join = space_task::Relation::SpaceTaskResult
        .def()
        .on_condition(|left, right| {
            Condition::all()
                .add(
                    Expr::col((left, space_task::Column::TenantId))
                        .equals((right.clone(), space_task_result::Column::TenantId)),
                )
                .add(Expr::col((right.clone(), space_task_result::Column::CheckpointId)).is_null())
                .add(Expr::col((right, space_task_result::Column::Version)).gt(0))
        });
    let rows: Vec<FailureRow> = space_task::Entity::find()
        .select_only()
        .column(space_task::Column::Id)
        .column(space_task::Column::State)
        .column(space_task::Column::EndedAt)
        .column(space_task::Column::StateChangedAt)
        .column(space_task_result::Column::Version)
        .column(space_task_result::Column::ReviewState)
        .column(space_task_result::Column::ReviewChangedAt)
        .column(space_task_result::Column::CreatedAt)
        .join(JoinType::LeftJoin, join)
        .filter(space_task::Column::TenantId.eq(goal.tenant_id))
        .filter(space_task::Column::SpaceId.eq(goal.space_id))
        .filter(space_task::Column::GoalId.eq(goal.id))
        .filter(
            Condition::any()
                .add(space_task::Column::State.eq("failed"))
                .add(space_task_result::Column::ReviewState.is_in([
                    "accepted",
                    "changes_requested",
                    "declined",
                ])),
        )
        .into_tuple()
        .all(tx)
        .await?;
    let erased = erased_task_ids(tx, &rows).await?;
    Ok(split_failure_times(rows, &erased))
}

async fn erased_task_ids(
    tx: &DatabaseTransaction,
    rows: &[FailureRow],
) -> Result<HashSet<Uuid>, GoalError> {
    let scopes: Vec<Scope> = rows
        .iter()
        .map(|row| row.0)
        .collect::<HashSet<_>>()
        .into_iter()
        .map(|id| Scope {
            kind: ScopeKind::Record,
            id,
        })
        .collect();
    if scopes.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .map(|row| row.scope.id)
        .collect())
}

fn split_failure_times(
    rows: Vec<FailureRow>,
    erased: &HashSet<Uuid>,
) -> (Vec<DateTime<FixedOffset>>, Vec<DateTime<FixedOffset>>) {
    let mut max_accepted: HashMap<Uuid, i64> = HashMap::new();
    let mut failed_tasks = HashSet::new();
    let mut task_times = Vec::new();
    let mut pending_results = Vec::new();
    for (task_id, state, ended_at, changed_at, version, review, review_at, created_at) in rows {
        if erased.contains(&task_id) {
            continue;
        }
        if state == "failed" && failed_tasks.insert(task_id) {
            task_times.push(ended_at.unwrap_or(changed_at));
        }
        let Some(version) = version else { continue };
        match review.as_deref() {
            Some("accepted") => {
                max_accepted
                    .entry(task_id)
                    .and_modify(|max| *max = Ord::max(*max, version))
                    .or_insert(version);
            }
            Some("changes_requested" | "declined") => {
                if let Some(at) = review_at.or(created_at) {
                    pending_results.push((task_id, version, at));
                }
            }
            _ => {}
        }
    }
    let result_times = pending_results
        .into_iter()
        .filter(|(task_id, version, _)| max_accepted.get(task_id).is_none_or(|a| *a < *version))
        .map(|(_, _, at)| at)
        .collect();
    (task_times, result_times)
}

fn pursuit_stop_event(
    row: &space_goal_pursuit::Model,
    (goal, end): (&space_goal::Model, DateTime<FixedOffset>),
    actor: String,
) -> GoalChapterEvent {
    let active = !matches!(
        row.end_reason_code.as_deref(),
        Some(
            "work_end.goal_achieved"
                | "work_end.goal_dropped"
                | "work_end.goal_dropped_by_former_member"
                | "work_end.goal_returned_to_proposed"
        )
    );
    event(
        "pursuit_ended",
        (row.id, end),
        actor.clone(),
        message!(
            messages,
            "goal-history-pursuit-ended",
            actor = text(&actor),
            reason = text(row.end_reason.as_deref().unwrap_or_default()),
            goal = text(&format!("G-{}", goal.number)),
            state = text(if active { "active" } else { "ended" })
        )
        .english(),
    )
}

async fn load_spend(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    through: Option<DateTime<FixedOffset>>,
) -> Result<(Vec<space_goal_spend_report::Model>, Option<StandingClock>), GoalError> {
    let spend = GoalSpendReportRepository::builder()
        .connection(tx)
        .build()
        .history_through(
            goal.tenant_id,
            goal.id,
            if goal.kind == "standing" {
                None
            } else {
                through
            },
        )
        .await?;
    let standing = super::super::periods::standing_clocks(tx, &[goal.id], goal.updated_at.to_utc())
        .await?
        .remove(&goal.id);
    Ok((spend, standing))
}

fn cached_until<T: Clone>(
    rows: &[T],
    through: Option<DateTime<FixedOffset>>,
    at: impl Fn(&T) -> DateTime<FixedOffset>,
) -> Vec<T> {
    rows.iter()
        .filter(|row| through.is_none_or(|limit| at(row) <= limit))
        .cloned()
        .collect()
}

fn cached_history_requests(
    cache: &super::super::cache::GoalCache,
    through: Option<DateTime<FixedOffset>>,
) -> Vec<space_person_request::Model> {
    let raw: Vec<_> = cache
        .raw_requests
        .iter()
        .filter(|r| {
            r.goal_id == Some(cache.goal_id)
                && matches!(r.kind.as_str(), "blocked_goal" | "ownership")
                && through.is_none_or(|at| r.created_at <= at)
        })
        .cloned()
        .collect();
    let effective = cache.effective_matching(&raw);
    raw.into_iter()
        .zip(effective)
        .map(|(mut raw, eff)| {
            raw.status = eff.status;
            raw
        })
        .collect()
}
