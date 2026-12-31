use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::{
    GoalError, NewGoalUpdate, NewRoundFound, cache::GoalCache, check_state::Board, compute_diff,
    words,
};
use super::{
    Chapter, GoalOutlineChapter, GoalOutlineContent as Content, GoalOutlineRound, GoalOutlineTasks,
    Objects, Read, Records, history, map_work_counts, work_counts_for_periods,
};
use crate::DecisionItem;
use crate::domain::goals::history::Names;
use crate::entity::{
    space_goal_check, space_goal_period, space_goal_round, space_goal_term_check, space_task,
};
use crate::repository::{GoalRoundDecisionRepository, GoalRoundFoundRepository};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Checks {
    worded: Vec<space_goal_term_check::Model>,
    identities: Vec<space_goal_check::Model>,
    board: Board,
    names: words::Names,
}

impl Checks {
    async fn load_with_cache(
        read: &Read<'_>,
        records: &Records,
        cache: &GoalCache,
    ) -> Result<Self, GoalError> {
        let c = &read.cursor;
        let tx = c.handle.transaction();
        let worded = cache.term_checks.clone();
        let identities = cache.identities.clone();
        let mut board = Board::load_with_cache(
            (tx, c.state, (!read.text).then_some(c.caller)),
            (read.goal, &read.space.space.name),
            (&worded, read.goal.terms_version, Vec::new()),
            &records.findings,
            cache,
        )
        .await?;
        if read.text {
            let names = cache.agent_names_for("");
            board.qualify_agents_with(&names)?;
        }
        let ids = words::name_ids(
            (from_ref(read.goal), records.findings.iter()),
            &records.terms,
            &worded,
        );
        let names = cache
            .people_with_former(tx, &c.caller.tenant_id, &ids)
            .await?;
        Ok(Self {
            worded,
            identities,
            board,
            names,
        })
    }

    fn board_at(&self, chapter: &Chapter, records: &Records, version: i64, shown: usize) -> Board {
        chapter.end.map_or_else(
            || self.board.clone(),
            |end| {
                self.board.at(
                    &records.findings,
                    (standing_start(chapter, records), end),
                    version,
                    shown,
                )
            },
        )
    }

    fn heading(
        &self,
        read: &Read<'_>,
        chapter: &Chapter,
        records: &Records,
        counts: &GoalOutlineTasks,
    ) -> Result<GoalOutlineChapter, GoalError> {
        let terms = records
            .terms
            .iter()
            .filter(|t| chapter.end.is_none_or(|at| t.made_at <= at))
            .max_by_key(|t| t.version);
        let version = terms.map_or(read.goal.terms_version, |t| t.version);
        let snapshot = self.board_at(
            chapter,
            records,
            version,
            read.cursor.state.settings().core.check_findings_shown.get() as usize,
        );
        let worded = self
            .worded
            .iter()
            .filter(|r| r.version == version)
            .cloned()
            .collect::<Vec<_>>();
        let checks = words::checks(&self.identities, &worded, &self.names, &snapshot)?;
        Ok(GoalOutlineChapter {
            heading: history::heading(chapter, records)?,
            checks,
            tasks: counts.clone(),
            count: 0,
        })
    }
}

pub(super) async fn load_with_cache(
    read: &Read<'_>,
    chapters: &[Chapter],
    records: &Records,
    cache: &GoalCache,
) -> Result<(Objects, BTreeMap<i64, GoalOutlineChapter>), GoalError> {
    let tx = read.cursor.handle.transaction();
    let checks = Checks::load_with_cache(read, records, cache).await?;
    let names = Names::load_with_cache(tx, read.goal, (records, chapters), cache).await?;
    let rounds = rounds(read, records, &names).await?;
    let live_counts = map_work_counts(live_state_counts(&cache.tasks));
    let standing_periods: HashMap<i64, Uuid> = chapters
        .iter()
        .filter_map(|chapter| {
            let end = chapter.end?;
            standing_start(chapter, records)?;
            let period = chapter
                .periods
                .iter()
                .find(|p| standing_period_end(p) == end)?;
            Some((chapter.number, period.id))
        })
        .collect();
    let period_ids: Vec<_> = standing_periods.values().copied().collect();
    let standing_counts =
        work_counts_for_periods(tx, read.goal.tenant_id, read.goal.id, &period_ids).await?;
    let mut objects = Objects::new();
    let mut headings = BTreeMap::new();
    for chapter in chapters {
        let counts = chapter_counts(
            chapter,
            &live_counts,
            standing_periods
                .get(&chapter.number)
                .map(|id| standing_counts.get(id).cloned().unwrap_or_default()),
        );
        headings.insert(
            chapter.number,
            checks.heading(read, chapter, records, &counts)?,
        );
        chapter_objects(
            read,
            chapter,
            records,
            (&names, &rounds, &checks),
            &mut objects,
        )?;
    }
    Ok((objects, headings))
}

fn live_state_counts(tasks: &[space_task::Model]) -> Vec<(String, i64)> {
    let mut counts = HashMap::<&str, i64>::new();
    for task in tasks {
        *counts.entry(task.state.as_str()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(state, total)| (state.to_owned(), total))
        .collect()
}

fn standing_period_end(period: &space_goal_period::Model) -> DateTime<FixedOffset> {
    period
        .ended_at
        .filter(|_| period.outcome.as_deref() == Some("ended"))
        .map_or(period.due_at, |end| period.due_at.min(end))
}

fn chapter_counts(
    chapter: &Chapter,
    live: &GoalOutlineTasks,
    standing: Option<GoalOutlineTasks>,
) -> GoalOutlineTasks {
    if chapter.end.is_none() {
        return live.clone();
    }
    if let Some(counts) = standing {
        return counts;
    }
    chapter
        .periods
        .iter()
        .rev()
        .find(|p| p.tasks_done.is_some())
        .map(|p| GoalOutlineTasks {
            done: p.tasks_done.unwrap_or_default(),
            failed: p.tasks_failed.unwrap_or_default(),
            open: p.tasks_open.unwrap_or_default(),
        })
        .unwrap_or_default()
}

fn standing_start(chapter: &Chapter, records: &Records) -> Option<DateTime<FixedOffset>> {
    let period = chapter.periods.first()?;
    records
        .terms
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

fn chapter_objects(
    read: &Read<'_>,
    chapter: &Chapter,
    records: &Records,
    (names, rounds, checks): (&Names, &HashMap<Uuid, GoalOutlineRound>, &Checks),
    objects: &mut Objects,
) -> Result<(), GoalError> {
    for event in records.events(
        chapter,
        read.goal,
        names,
        (&read.cursor.state.settings().catalogs, None),
    ) {
        if !matches!(
            event.kind.as_str(),
            "round"
                | "plan_revision"
                | "check_changed"
                | "update"
                | "blocked"
                | "unblocked"
                | "offered"
                | "owner_changed"
                | "offer_declined"
        ) {
            push(
                objects,
                chapter,
                (event.at.0.timestamp_millis(), event.id),
                Content::Event(Box::new(event)),
            );
        }
    }
    for row in records
        .rounds
        .iter()
        .filter(|r| chapter.contains(r.created_at))
    {
        if let Some(round) = rounds.get(&row.id) {
            push(
                objects,
                chapter,
                (row.created_at.timestamp_millis(), row.id),
                Content::Round(Box::new(round.clone())),
            );
        }
    }
    let snapshot = checks.board_at(chapter, records, i64::MAX, usize::MAX);
    for row in records
        .findings
        .iter()
        .filter(|r| chapter.contains(r.created_at))
    {
        push(
            objects,
            chapter,
            (row.created_at.timestamp_millis(), row.id),
            Content::Finding(Box::new(snapshot.finding(row, &checks.names)?)),
        );
    }
    plans(records, chapter, objects);
    updates(records, chapter, objects, names)?;
    Ok(())
}

async fn rounds(
    read: &Read<'_>,
    records: &Records,
    names: &Names,
) -> Result<HashMap<Uuid, GoalOutlineRound>, GoalError> {
    let tx = read.cursor.handle.transaction();
    let ids = records.rounds.iter().map(|r| r.id).collect::<Vec<_>>();
    let decisions = GoalRoundDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_rounds(read.goal.tenant_id, &ids)
        .await?;
    let found = GoalRoundFoundRepository::builder()
        .connection(tx)
        .build()
        .for_rounds(read.goal.tenant_id, &ids)
        .await?;
    Ok(records
        .rounds
        .iter()
        .map(|row: &space_goal_round::Model| {
            let decisions = decisions
                .iter()
                .filter(|d| d.round_id == row.id)
                .map(|d| {
                    (
                        format!("D-{}", d.number),
                        DecisionItem {
                            choice: d.choice.clone(),
                            reason: d.reason.clone(),
                            alternatives_ruled_out: d.alternatives_ruled_out.clone(),
                            dead_ends: d.dead_ends.clone(),
                            checkpoint: None,
                        },
                    )
                })
                .collect();
            let found = found
                .iter()
                .filter(|f| f.round_id == row.id)
                .map(|f| NewRoundFound {
                    words: f.words.clone(),
                    evidence_link: f.evidence_link.clone(),
                })
                .collect();
            (
                row.id,
                GoalOutlineRound {
                    number: row.number,
                    headline: row.headline.clone(),
                    plan_read_back: row.plan_read_back.clone(),
                    by: names.actor(row.person_id, Some(row.agent_id)),
                    decisions,
                    found,
                },
            )
        })
        .collect())
}

fn plans(records: &Records, chapter: &Chapter, objects: &mut Objects) {
    for row in records
        .plans
        .iter()
        .filter(|r| chapter.contains(r.created_at))
    {
        let before = records.plans.iter().find(|p| p.number == row.base);
        let items = |id| {
            records
                .items
                .iter()
                .filter(|i| Some(i.plan_id) == id)
                .cloned()
                .collect::<Vec<_>>()
        };
        let diff = compute_diff(
            (row.base, &items(before.map(|p| p.id))),
            &items(Some(row.id)),
        );
        push(
            objects,
            chapter,
            (row.created_at.timestamp_millis(), row.id),
            Content::PlanRevision {
                number: row.number,
                base: row.base,
                reason: row.reason.clone(),
                round_cap: row.round_cap,
                diff,
            },
        );
    }
}

fn updates(
    records: &Records,
    chapter: &Chapter,
    objects: &mut Objects,
    names: &Names,
) -> Result<(), GoalError> {
    for row in &records.updates {
        let Some(period) = chapter.periods.iter().find(|p| p.id == row.period_id) else {
            continue;
        };
        let report = NewGoalUpdate {
            headline: Some(row.headline.clone()),
            health: Some(words::enum_value(&row.health)?),
            plan: row.plan.clone(),
            verified: serde_json::from_value(row.verified.clone()).map_err(anyhow::Error::from)?,
            remaining: row.remaining.clone(),
            next: row.next.clone(),
            done: row.done,
            stopped: row.stopped_reason.clone(),
            ..NewGoalUpdate::default()
        };
        push(
            objects,
            chapter,
            (row.created_at.timestamp_millis(), row.id),
            Content::Update {
                report: Box::new(report),
                spend_report_id: row.spend_report_id,
                by: names.actor(row.sponsor_person_id, Some(row.agent_id)),
                added_after_close: period.ended_at.is_some_and(|at| row.created_at > at),
            },
        );
    }
    Ok(())
}

pub(super) fn push(
    objects: &mut Objects,
    chapter: &Chapter,
    (at, id): (i64, Uuid),
    content: Content,
) {
    objects.insert((chapter.number, content.order() as u8, at, id), content);
}
