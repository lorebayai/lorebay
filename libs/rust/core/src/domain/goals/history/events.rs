use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_messages::{Catalogs, Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::chapters::Chapter;
use super::super::check_state::NOT_CHECKED;
use super::super::periods::StandingClock;
use super::super::spend::period_reports;
use super::super::standing_reads::unsplit_words;
use super::super::{GoalAmount, GoalError, compute_diff};
use super::{GoalChapterEvent, Names, api_time};
use crate::domain::request_reads::waiting_notice_parts;
use crate::entity::{
    space_goal, space_goal_finding, space_goal_period, space_goal_plan, space_goal_plan_item,
    space_goal_pursuit, space_goal_round, space_goal_spend_report, space_goal_terms,
    space_goal_update, space_person_request,
};
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPlanItemRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRoundRepository, GoalSpendReportRepository, GoalUpdateRepository,
    PersonRequestRepository,
};
use crate::{PersonRequestStatus, ServerWordsInput, StoredReason, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Records {
    plans: Vec<space_goal_plan::Model>,
    items: Vec<space_goal_plan_item::Model>,
    terms: Vec<space_goal_terms::Model>,
    findings: Vec<space_goal_finding::Model>,
    pursuits: Vec<space_goal_pursuit::Model>,
    updates: Vec<space_goal_update::Model>,
    spend: Vec<space_goal_spend_report::Model>,
    pub(super) rounds: Vec<space_goal_round::Model>,
    checks: HashMap<Uuid, i64>,
    standing: Option<StandingClock>,
    blocks: Vec<space_person_request::Model>,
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
        let checks = check_numbers(tx, goal.id).await?;
        let blocks = PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .block_history_through((goal.tenant_id, goal.id), through, now)
            .await?;
        Ok(Self {
            standing,
            plans,
            items,
            terms,
            findings,
            pursuits,
            updates,
            spend,
            rounds,
            checks,
            blocks,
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
            .chain(self.blocks.iter().flat_map(|r| {
                [Some(r.requested_by), r.waits_on, r.decided_by]
                    .into_iter()
                    .flatten()
            }))
            .map(|id| id.to_string())
            .collect()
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
        self.update_events(chapter, names, &mut events);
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

    fn update_events(&self, chapter: &Chapter, names: &Names, events: &mut Vec<GoalChapterEvent>) {
        for row in &self.updates {
            let Some(period) = chapter.periods.iter().find(|p| p.id == row.period_id) else {
                continue;
            };
            let late = period.ended_at.is_some_and(|end| row.created_at > end);
            events.push(event(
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
            ));
        }
    }

    fn block_events(
        &self,
        chapter: &Chapter,
        names: &Names,
        catalogs: &Catalogs,
        events: &mut Vec<GoalChapterEvent>,
    ) {
        for row in &self.blocks {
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

    pub fn spend(&self, chapter: &Chapter) -> Vec<GoalAmount> {
        let mut totals: BTreeMap<String, GoalAmount> = BTreeMap::new();
        for row in self
            .chapter_spend(chapter)
            .iter()
            .filter(|r| r.unsplit_amount.is_none())
        {
            totals
                .entry(row.unit_key.clone())
                .or_insert_with(|| GoalAmount {
                    amount: 0.0,
                    unit: row.unit.clone(),
                })
                .amount += row.amount;
        }
        totals.into_values().collect()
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
