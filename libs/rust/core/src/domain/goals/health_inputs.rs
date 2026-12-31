use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice::from_ref;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::health::{Derived, HealthRule};
use crate::domain::request_reminders::question_wait_ms;
use crate::domain::task_snapshot;
use crate::entity::{
    space_goal, space_goal_pursuit, space_goal_spend_report, space_goal_terms,
    space_person_request, space_request_hold, space_task,
};
use crate::repository::{
    CheckStanding, GoalPlanRepository, GoalRepository, GoalSpendReportRepository,
    PersonRequestRepository, RequestHoldRepository, TaskRepository, app_hold_episodes,
    unique_uuids,
};
use crate::{LibraryState, TaskSettings};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RuleInputs {
    #[builder(default = None)]
    pub(super) as_of: Option<DateTime<Utc>>,
    pub periods: HashMap<Uuid, super::periods::StandingClock>,
    pub tasks: Vec<space_task::Model>,
    pub reports: Vec<space_goal_spend_report::Model>,
    pub questions: Vec<space_person_request::Model>,
    waits: HashMap<Uuid, (f64, f64)>,
    hold_due: Vec<(Uuid, DateTime<Utc>)>,
    pub serving: Vec<(Uuid, Uuid, i64)>,
    records: HashMap<(Uuid, Uuid), DateTime<Utc>>,
}

impl RuleInputs {
    pub(super) async fn load(
        (tx, state): (&DatabaseTransaction, &LibraryState),
        goals: &[space_goal::Model],
    ) -> Result<Self, DbErr> {
        Self::load_with((tx, state), goals, state.read_time(), false).await
    }

    pub(super) async fn load_live(
        (tx, state): (&DatabaseTransaction, &LibraryState),
        goals: &[space_goal::Model],
        now: DateTime<Utc>,
    ) -> Result<Self, DbErr> {
        Self::load_with((tx, state), goals, now, false).await
    }

    pub(super) async fn load_at(
        (tx, state): (&DatabaseTransaction, &LibraryState),
        goals: &[space_goal::Model],
        now: DateTime<Utc>,
    ) -> Result<Self, DbErr> {
        Self::load_with((tx, state), goals, now, true).await
    }

    pub(super) async fn load_cached(
        (tx, state): (&DatabaseTransaction, &LibraryState),
        goal: &space_goal::Model,
        cache: &super::cache::GoalCache,
    ) -> Result<Self, DbErr> {
        let now = cache.read_time;
        let standing = cache.standing_clock_at(now);
        let mut reports = latest_spend_reports(&cache.spend_reports);
        if let Some(clock) = &standing {
            reports.retain(|r| r.goal_id != goal.id);
            reports.extend(super::spend::period_reports(
                &cache.spend_reports,
                goal.id,
                clock.number(&clock.current),
            ));
        }
        let questions: Vec<_> = cache
            .effective_requests
            .iter()
            .filter(|r| r.kind == "question" && r.status == "pending")
            .cloned()
            .collect();
        let goal_slice = from_ref(goal);
        let waits = question_times((tx, state), goal_slice, &questions, (now, None)).await?;
        let hold_due = hold_due_from(
            cache.holds.iter().filter_map(|h| {
                (h.state == "held")
                    .then(|| cache.picks.get(&h.id).map(|e| (h, e.deadline())))
                    .flatten()
            }),
            &cache.raw_requests,
            &cache.tasks,
            (now, cache.db_now),
        );
        let (serving, records) = goal_rule_metadata(tx, goal.tenant_id, goal_slice, None).await?;
        let periods = standing.into_iter().map(|c| (goal.id, c)).collect();
        Ok(Self {
            as_of: None,
            periods,
            tasks: cache.tasks.clone(),
            reports,
            questions,
            waits,
            serving,
            records,
            hold_due,
        })
    }

    async fn load_with(
        (tx, state): (&DatabaseTransaction, &LibraryState),
        goals: &[space_goal::Model],
        now: DateTime<Utc>,
        historical: bool,
    ) -> Result<Self, DbErr> {
        let Some(first) = goals.first() else {
            return Ok(Self::default());
        };
        let ids = unique_uuids(&goals.iter().map(|g| g.id).collect::<Vec<_>>());
        let (tasks, reports) = spend_inputs_with((tx, state), goals, now, historical).await?;
        let (questions, waits, hold_due) =
            load_questions((tx, state), goals, &tasks, (now, historical.then_some(now))).await?;
        let (serving, records) = goal_rule_metadata(
            tx,
            first.tenant_id,
            goals,
            historical.then_some(now.fixed_offset()),
        )
        .await?;
        Ok(Self {
            as_of: historical.then_some(now),
            periods: super::periods::standing_clocks(tx, &ids, now).await?,
            tasks,
            reports,
            questions,
            waits,
            serving,
            records,
            hold_due,
        })
    }

    pub(super) fn newest(&self, goal: Uuid, pursuit: &space_goal_pursuit::Model) -> DateTime<Utc> {
        let mut newest = pursuit.started_at.to_utc();
        newest = newest.max(
            self.records
                .get(&(goal, pursuit.agent_id))
                .copied()
                .unwrap_or(newest),
        );
        for task in self.tasks.iter().filter(|t| t.goal_id == Some(goal)) {
            if task.agent_id == Some(pursuit.agent_id)
                && self
                    .as_of
                    .is_none_or(|at| task.last_holder_write_at.to_utc() <= at)
            {
                newest = newest.max(task.last_holder_write_at.to_utc());
            }
            if task.state_changed_agent_id == Some(pursuit.agent_id)
                && self
                    .as_of
                    .is_none_or(|at| task.state_changed_at.to_utc() <= at)
            {
                newest = newest.max(task.state_changed_at.to_utc());
            }
        }
        newest
    }

    pub(super) fn wait(&self, id: Uuid) -> (f64, f64) {
        self.waits.get(&id).copied().unwrap_or_default()
    }

    pub(super) fn apply(
        &self,
        (goal, terms, pursuit): (
            &space_goal::Model,
            &space_goal_terms::Model,
            Option<&space_goal_pursuit::Model>,
        ),
        standings: &[CheckStanding],
        (now, settings): (DateTime<Utc>, &TaskSettings),
        derived: &mut Derived,
    ) {
        if goal.state != "active" {
            return;
        }
        let mut pending: Vec<_> = self
            .hold_due
            .iter()
            .filter(|(id, _)| *id == goal.id)
            .map(|(_, at)| *at)
            .collect();
        self.apply_span(
            (goal, terms, pursuit),
            standings,
            (now, settings),
            (derived, &mut pending),
        );
        if let Some(pursuit) = pursuit.filter(|p| p.ended_at.is_none()) {
            let due = self.newest(goal.id, pursuit) + settings.goal_silent_after;
            if now >= due {
                derived.rules.push(HealthRule::SilentPursuer);
            } else {
                pending.push(due);
            }
        }
        for question in self.questions.iter().filter(|q| {
            q.from_task_id.is_none() && q.goal_id == Some(goal.id)
                || self
                    .tasks
                    .iter()
                    .any(|t| Some(t.id) == q.from_task_id && t.goal_id == Some(goal.id))
        }) {
            let (elapsed, typical) = self.wait(question.id);
            let threshold = (2.0 * typical).max(settings.goal_question_wait.as_millis() as f64);
            if elapsed > threshold {
                derived.rules.push(HealthRule::QuestionWaiting {
                    request: question.id,
                });
            } else {
                pending.push(
                    now + chrono::Duration::milliseconds((threshold - elapsed).ceil() as i64 + 1),
                );
            }
        }
        derived
            .rules
            .extend(self.failures(goal.id, standings, settings.goal_failures_in_row));
        derived.due_at = derived
            .due_at
            .into_iter()
            .chain(pending.into_iter().filter(|at| *at > now))
            .min();
    }

    fn apply_span(
        &self,
        (goal, terms, pursuit): (
            &space_goal::Model,
            &space_goal_terms::Model,
            Option<&space_goal_pursuit::Model>,
        ),
        standings: &[CheckStanding],
        (now, settings): (DateTime<Utc>, &TaskSettings),
        (derived, pending): (&mut Derived, &mut Vec<DateTime<Utc>>),
    ) {
        let period = self.periods.get(&goal.id);
        let start = period.map_or(goal.active_since.to_utc(), |c| c.current.starts_at.to_utc());
        if let Some(span) = period
            .map(|c| c.current.due_at.to_utc() - start)
            .or_else(|| span(goal, terms))
        {
            if goal.kind != "standing"
                && let Some(late) = share_time(start, span, f64::from(settings.goal_late_share))
                && standings.iter().all(|s| s.state != "passed")
            {
                if now >= late {
                    derived.rules.push(HealthRule::NoCheckPassed);
                } else {
                    pending.push(late);
                }
            }
            if let Some((budget, unit)) = terms
                .budget_amount
                .zip(terms.budget_unit.as_deref())
                .filter(|(b, _)| *b > 0.0)
            {
                let (covered, _, expires) = coverage_at(
                    (&self.tasks, &self.reports),
                    (goal.id, pursuit.map(|p| p.agent_id), unit),
                    (now, settings.goal_spend_fresh_for, self.as_of),
                );
                let total: f64 = self
                    .reports
                    .iter()
                    .filter(|r| r.goal_id == goal.id && r.unit_key == unit.to_lowercase())
                    .map(|r| r.amount)
                    .sum();
                let catches_up = share_time(
                    start,
                    span,
                    total / budget * 100.0 - f64::from(settings.goal_spend_margin),
                );
                if covered && catches_up.is_none_or(|at| now < at) {
                    derived.rules.push(HealthRule::SpendAhead);
                    pending.extend(catches_up);
                    pending.extend(expires);
                }
            }
        }
    }

    fn failures(&self, goal: Uuid, standings: &[CheckStanding], count: usize) -> Vec<HealthRule> {
        let mut tasks: Vec<_> = self
            .tasks
            .iter()
            .filter(|t| {
                t.goal_id == Some(goal)
                    && matches!(t.state.as_str(), "done" | "failed")
                    && self
                        .as_of
                        .is_none_or(|at| t.ended_at.is_none_or(|end| end <= at))
            })
            .collect();
        tasks.sort_by_key(|t| Reverse((t.ended_at, t.id)));
        let numbers: BTreeSet<_> = self
            .serving
            .iter()
            .filter(|(id, goal_id, _)| *goal_id == goal && tasks.iter().any(|t| t.id == *id))
            .map(|(_, _, n)| *n)
            .collect();
        numbers
            .into_iter()
            .filter(|n| {
                !standings
                    .iter()
                    .any(|s| s.number == *n && s.state == "passed")
            })
            .filter(|n| {
                let recent: Vec<_> = tasks
                    .iter()
                    .filter(|t| self.serving.contains(&(t.id, goal, *n)))
                    .take(count)
                    .collect();
                recent.len() == count && recent.iter().all(|t| t.state == "failed")
            })
            .map(|number| HealthRule::FailedInRow { number })
            .collect()
    }
}

pub(super) fn span(
    goal: &space_goal::Model,
    terms: &space_goal_terms::Model,
) -> Option<chrono::Duration> {
    let end = chrono::NaiveDate::parse_from_str(terms.deadline.as_deref()?, "%Y-%m-%d")
        .ok()?
        .succ_opt()?
        .and_hms_opt(0, 0, 0)?
        .and_utc();
    let span = end - goal.active_since.to_utc();
    (span > chrono::Duration::zero()).then_some(span)
}

fn share_time(start: DateTime<Utc>, span: chrono::Duration, share: f64) -> Option<DateTime<Utc>> {
    let millis = (span.num_milliseconds() as f64 * share / 100.0).ceil() as i64;
    start.checked_add_signed(chrono::Duration::try_milliseconds(millis)?)
}

pub(super) async fn spend_inputs(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
) -> Result<(Vec<space_task::Model>, Vec<space_goal_spend_report::Model>), DbErr> {
    spend_inputs_with((tx, state), goals, now, false).await
}

async fn spend_inputs_with(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
    historical: bool,
) -> Result<(Vec<space_task::Model>, Vec<space_goal_spend_report::Model>), DbErr> {
    let Some(first) = goals.first() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let ids = unique_uuids(&goals.iter().map(|g| g.id).collect::<Vec<_>>());
    let snapshot = if historical {
        None
    } else {
        Some(
            task_snapshot::for_goals(
                tx,
                (first.tenant_id, &ids),
                crate::live_database_now(tx).await?,
                state.settings().core.tasks.claim_lease,
            )
            .await?,
        )
    };
    let mut tasks = TaskRepository::builder()
        .connection(tx)
        .snapshot(snapshot)
        .build()
        .under_goals(first.tenant_id, &ids)
        .await?;
    if historical {
        tasks.retain(|t| t.created_at <= now);
    }
    let repo = GoalSpendReportRepository::builder().connection(tx).build();
    let mut reports = repo.latest_for(first.tenant_id, &ids).await?;
    let clocks = super::periods::standing_clocks(tx, &ids, now).await?;
    let periodic = repo
        .period_reports(
            first.tenant_id,
            &ids,
            historical.then_some(now.fixed_offset()),
        )
        .await?;
    for (id, clock) in clocks {
        reports.retain(|r| r.goal_id != id);
        reports.extend(super::spend::period_reports(
            &periodic,
            id,
            clock.number(&clock.current),
        ));
    }
    Ok((tasks, reports))
}

pub(super) fn coverage(
    (tasks, reports): (&[space_task::Model], &[space_goal_spend_report::Model]),
    (goal, pursuer, unit): (Uuid, Option<Uuid>, &str),
    (now, fresh): (DateTime<Utc>, Duration),
) -> (bool, BTreeSet<Uuid>, Option<DateTime<Utc>>) {
    coverage_at((tasks, reports), (goal, pursuer, unit), (now, fresh, None))
}

fn coverage_at(
    (tasks, reports): (&[space_task::Model], &[space_goal_spend_report::Model]),
    (goal, pursuer, unit): (Uuid, Option<Uuid>, &str),
    (now, fresh, as_of): (DateTime<Utc>, Duration, Option<DateTime<Utc>>),
) -> (bool, BTreeSet<Uuid>, Option<DateTime<Utc>>) {
    let mut required = BTreeMap::<Uuid, DateTime<Utc>>::new();
    for task in tasks.iter().filter(|t| {
        t.goal_id == Some(goal)
            && match as_of {
                Some(at) => {
                    t.started_at.is_some_and(|s| s <= at) && t.ended_at.is_none_or(|end| end > at)
                }
                None => t.state == "working",
            }
    }) {
        let agent = match as_of {
            Some(_) => task.agent_id,
            None => task.holder,
        };
        if let Some(agent) = agent
            && let Some(started) = task.started_at
        {
            required
                .entry(agent)
                .and_modify(|at| *at = (*at).min(started.to_utc()))
                .or_insert(started.to_utc());
        }
    }
    if let Some(agent) = pursuer {
        required.insert(agent, now - fresh);
    }
    let mut missing = BTreeSet::new();
    let mut due = Vec::new();
    for (agent, started) in required {
        let report = reports.iter().find(|r| {
            r.goal_id == goal && r.agent_id == agent && r.unit_key == unit.to_lowercase()
        });
        let expires = report.map_or(started, |r| r.as_of.to_utc().max(started)) + fresh;
        if started + fresh <= now && report.is_none_or(|r| r.as_of.to_utc() + fresh <= now) {
            missing.insert(agent);
        } else if expires > now {
            due.push(expires);
        }
    }
    let unsplit = reports.iter().any(|r| {
        r.goal_id == goal && r.unit_key == unit.to_lowercase() && r.unsplit_amount.is_some()
    });
    (
        missing.is_empty() && !unsplit,
        missing,
        due.into_iter().min(),
    )
}

async fn load_questions(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goals: &[space_goal::Model],
    tasks: &[space_task::Model],
    (now, through): (DateTime<Utc>, Option<DateTime<Utc>>),
) -> Result<
    (
        Vec<space_person_request::Model>,
        HashMap<Uuid, (f64, f64)>,
        Vec<(Uuid, DateTime<Utc>)>,
    ),
    DbErr,
> {
    let Some(first) = goals.first() else {
        return Ok((Vec::new(), HashMap::new(), Vec::new()));
    };
    let ids = unique_uuids(&goals.iter().map(|g| g.id).collect::<Vec<_>>());
    let repo = PersonRequestRepository::builder().connection(tx).build();
    if let Some(at) = through {
        let questions = repo
            .open_questions_on_goals_at(first.tenant_id, &ids, at)
            .await?;
        let waits = question_times((tx, state), goals, &questions, (now, through)).await?;
        return Ok((questions, waits, Vec::new()));
    }
    let db_now = crate::live_database_now(tx).await?;
    let mut questions = repo
        .open_questions_on_goals(first.tenant_id, &ids, db_now)
        .await?;
    let requests = repo.on_goals(first.tenant_id, &ids).await?;
    let holds = RequestHoldRepository::builder().connection(tx).build();
    let holds = holds
        .active_for_requests(&requests.iter().map(|r| r.id).collect::<Vec<_>>())
        .await?;
    let resolved = RequestHoldRepository::builder()
        .connection(tx)
        .build()
        .resolve(holds.into_values().collect(), db_now)
        .await?;
    for question in &mut questions {
        if let Some(pick) = resolved.iter().find(|p| {
            p.hold.request_id == question.id
                && p.hold.kind == "not_me"
                && p.effective.expired_at().is_some()
        }) {
            question.waits_on = question.waits_on.or(Some(pick.hold.holder_person_id));
        }
    }
    let waits = question_times((tx, state), goals, &questions, (now, through)).await?;
    let hold_due = hold_due_from(
        resolved.iter().map(|p| (&p.hold, p.effective.deadline())),
        &requests,
        tasks,
        (state.read_time(), db_now),
    );
    Ok((questions, waits, hold_due))
}

fn hold_due_from<'a>(
    holds: impl Iterator<Item = (&'a space_request_hold::Model, DateTime<Utc>)>,
    requests: &[space_person_request::Model],
    tasks: &[space_task::Model],
    (read_time, db_now): (DateTime<Utc>, DateTime<Utc>),
) -> Vec<(Uuid, DateTime<Utc>)> {
    holds
        .filter_map(|(hold, deadline)| {
            let request = requests.iter().find(|r| r.id == hold.request_id)?;
            let goal = if let Some(task) = request.from_task_id {
                tasks.iter().find(|t| t.id == task)?.goal_id
            } else {
                request.goal_id
            };
            Some((goal?, read_time + (deadline - db_now)))
        })
        .collect()
}

fn latest_spend_reports(
    reports: &[space_goal_spend_report::Model],
) -> Vec<space_goal_spend_report::Model> {
    let mut latest = HashMap::<(Uuid, &str), &space_goal_spend_report::Model>::new();
    for report in reports {
        let key = (report.agent_id, report.unit_key.as_str());
        let slot = latest.entry(key).or_insert(report);
        if (report.as_of, report.created_at, report.id) > (slot.as_of, slot.created_at, slot.id) {
            *slot = report;
        }
    }
    let mut out: Vec<_> = latest.into_values().cloned().collect();
    out.sort_by(|a, b| {
        a.agent_id
            .cmp(&b.agent_id)
            .then_with(|| a.unit.cmp(&b.unit))
    });
    out
}

async fn goal_rule_metadata(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goals: &[space_goal::Model],
    as_of: Option<chrono::DateTime<chrono::FixedOffset>>,
) -> Result<(Vec<(Uuid, Uuid, i64)>, HashMap<(Uuid, Uuid), DateTime<Utc>>), DbErr> {
    let ids = unique_uuids(&goals.iter().map(|g| g.id).collect::<Vec<_>>());
    let terms: Vec<_> = goals.iter().map(|g| (g.id, g.terms_version)).collect();
    let serving = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .serving_checks(tenant_id, &terms, as_of)
        .await?;
    let records = GoalRepository::builder()
        .connection(tx)
        .build()
        .agent_records(tenant_id, &ids, as_of)
        .await?
        .into_iter()
        .map(|(g, a, at)| ((g, a), at.to_utc()))
        .collect();
    Ok((serving, records))
}

async fn question_times(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    goals: &[space_goal::Model],
    questions: &[space_person_request::Model],
    (now, through): (DateTime<Utc>, Option<DateTime<Utc>>),
) -> Result<HashMap<Uuid, (f64, f64)>, DbErr> {
    if questions.is_empty() {
        return Ok(HashMap::new());
    }
    let Some(first) = goals.first() else {
        return Ok(HashMap::new());
    };
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let spaces = unique_uuids(&goals.iter().map(|g| g.space_id).collect::<Vec<_>>());
    let settings = &state.settings().core.requests;
    let typical = repo
        .typical_question_waits(
            (first.tenant_id, &spaces),
            (now - settings.typical_wait_history, through),
            i64::from(settings.typical_wait_samples),
        )
        .await?;
    let since = questions
        .iter()
        .map(|q| q.created_at.to_utc())
        .min()
        .unwrap_or(now);
    let episodes =
        app_hold_episodes(tx, goals.iter().map(|g| (g.tenant_id, g.space_id)), since).await?;
    let waits = questions
        .iter()
        .filter_map(|q| {
            let space = q.space_id?;
            let elapsed = question_wait_ms(q.created_at, now, episodes.get(&space)?);
            let typical = typical
                .get(&space)
                .copied()
                .unwrap_or(settings.typical_wait_until_known.as_millis() as f64);
            Some((q.id, (elapsed, typical)))
        })
        .collect();
    Ok(waits)
}
