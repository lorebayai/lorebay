use chrono::{DateTime, FixedOffset, Utc};
use jiff::tz::TimeZone;
use typed_builder::TypedBuilder;

use super::{GoalError, periods};
use crate::entity::{space_goal, space_goal_period, space_goal_terms};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Chapter {
    pub number: i64,
    pub periods: Vec<space_goal_period::Model>,
    pub after: Option<DateTime<FixedOffset>>,
    pub end: Option<DateTime<FixedOffset>>,
    pub previous_finish: Option<String>,
}

impl Chapter {
    pub fn contains(&self, at: DateTime<FixedOffset>) -> bool {
        self.after.is_none_or(|after| at > after) && self.end.is_none_or(|end| at <= end)
    }
}

pub(super) fn chapters(
    goal: &space_goal::Model,
    rows: &[space_goal_period::Model],
    terms: &space_goal_terms::Model,
    owner_zone: &str,
    (now, standing_first): (DateTime<Utc>, Option<i64>),
) -> Result<Vec<Chapter>, GoalError> {
    let mut chapters: Vec<Chapter> = Vec::new();
    let (mut start, mut after) = (0, None);
    let mut previous_finish = None;
    for (index, row) in rows.iter().enumerate() {
        let standing = standing_first.is_some_and(|first| row.number >= first);
        if standing && row.outcome.as_deref() != Some("ended") && row.due_at > now {
            continue;
        }
        if !standing && !matches!(row.outcome.as_deref(), Some("closed" | "missing" | "ended")) {
            continue;
        }
        let Some(end) = (if standing {
            Some(
                row.ended_at
                    .filter(|_| row.outcome.as_deref() == Some("ended"))
                    .map_or(row.due_at, |end| row.due_at.min(end)),
            )
        } else {
            row.ended_at
        }) else {
            continue;
        };
        if after.is_some_and(|after| end <= after) {
            if let Some(chapter) = chapters.last_mut() {
                chapter.periods.extend_from_slice(&rows[start..=index]);
            }
        } else {
            chapters.push(Chapter {
                number: i64::try_from(chapters.len()).map_err(anyhow::Error::from)? + 1,
                periods: rows[start..=index].to_vec(),
                after,
                end: Some(end),
                previous_finish: previous_finish.clone(),
            });
        }
        start = index + 1;
        after = Some(end);
        previous_finish = row.finish_state.clone();
    }
    if goal.state == "active" {
        let mut periods = rows[start..].to_vec();
        if !periods.iter().any(|p| p.outcome.is_none())
            && let Some(last) = rows.last()
        {
            periods.push(next_period(last, terms, owner_zone)?);
        }
        if !periods.is_empty() {
            chapters.push(Chapter {
                number: i64::try_from(chapters.len()).map_err(anyhow::Error::from)? + 1,
                periods,
                after,
                end: None,
                previous_finish,
            });
        }
    }
    Ok(chapters)
}

fn next_period(
    last: &space_goal_period::Model,
    terms: &space_goal_terms::Model,
    owner_zone: &str,
) -> Result<space_goal_period::Model, GoalError> {
    let mut next = last.clone();
    next.id = uuid::Uuid::nil();
    next.number += 1;
    next.starts_at = last.due_at + chrono::Duration::milliseconds(1);
    next.due_at = periods::next_due_at(
        last,
        &terms.cadence,
        TimeZone::get(owner_zone).map_err(anyhow::Error::from)?,
    )?;
    next.zone = owner_zone.into();
    next.outcome = None;
    next.ended_at = None;
    next.result = None;
    next.tasks_done = None;
    next.tasks_failed = None;
    next.tasks_open = None;
    Ok(next)
}
