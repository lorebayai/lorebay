use anyhow::Context;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use sea_orm::Set;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;

use super::{GoalError, GoalHealthValue};
use crate::domain::stored::stored_time;
use crate::entity::{space_goal, space_goal_terms};
use crate::operation::object_refs;
use crate::{GOAL_HEALTH_CHANGED, Write};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct HealthFacts<'a> {
    pub state: &'a str,
    pub deadline: Option<NaiveDate>,
    pub active_since: DateTime<Utc>,
    pub pursued: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Derived {
    pub rules: Vec<HealthRule>,
    pub due_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum HealthRule {
    NoPursuer,
    PastDeadline,
}

impl HealthRule {
    pub(super) const fn health(self) -> GoalHealthValue {
        match self {
            Self::NoPursuer => GoalHealthValue::AtRisk,
            Self::PastDeadline => GoalHealthValue::OffTrack,
        }
    }

    pub(super) fn reason(self, deadline: Option<NaiveDate>, today: NaiveDate, key: &str) -> String {
        match self {
            Self::NoPursuer => format!("No agent is working on {key}"),
            Self::PastDeadline => format!(
                "{} d past deadline",
                deadline.map_or(0, |date| (today - date).num_days())
            ),
        }
    }
}

pub(super) fn derive(facts: HealthFacts<'_>, today: NaiveDate, now: DateTime<Utc>) -> Derived {
    let mut rules = Vec::new();
    let mut pending = Vec::new();
    if facts.state == "active" {
        if let Some(deadline) = facts.deadline {
            if today > deadline {
                rules.push(HealthRule::PastDeadline);
            } else if let Some(midnight) = deadline
                .succ_opt()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
            {
                pending.push(midnight.and_utc());
            }
        }
        if !facts.pursued {
            let due = facts.active_since + Duration::hours(24);
            if now >= due {
                rules.push(HealthRule::NoPursuer);
            } else {
                pending.push(due);
            }
        }
    }
    Derived {
        rules,
        due_at: pending.into_iter().min(),
    }
}

pub(super) fn for_goal(
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    now: DateTime<Utc>,
) -> Derived {
    derive(
        HealthFacts {
            state: &row.state,
            deadline: terms
                .deadline
                .as_deref()
                .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()),
            active_since: row.active_since.with_timezone(&Utc),
            pursued: false,
        },
        now.date_naive(),
        now,
    )
}

impl Derived {
    pub(super) fn health(&self) -> Option<String> {
        self.rules.first().map(|rule| {
            match rule {
                HealthRule::NoPursuer => "at_risk",
                HealthRule::PastDeadline => "off_track",
            }
            .into()
        })
    }

    pub(super) fn rules_json(&self) -> Option<serde_json::Value> {
        (!self.rules.is_empty()).then(|| json!(self.rules))
    }

    pub(super) fn set(&self, row: &mut space_goal::ActiveModel) {
        row.health = Set(self.health());
        row.health_rules = Set(self.rules_json());
        row.health_due_at = Set(self.due_at.map(|at| at.fixed_offset()));
    }
}

pub(super) fn apply(
    write: &mut Write<'_>,
    before: &space_goal::Model,
    row: &mut space_goal::ActiveModel,
    derived: Derived,
) -> Result<bool, GoalError> {
    let health = derived.health();
    let changed = before.health != health || before.health_rules != derived.rules_json();
    derived.set(row);
    if before.health != health {
        let operation = write
            .current_operation()
            .context("Missing goal operation")?;
        write.record_kind_metadata(
            operation,
            GOAL_HEALTH_CHANGED,
            &before.tenant_id.to_string(),
            (
                vec![object_refs("goal", before.id, Some(before.space_id))],
                [
                    ("from".into(), json!(before.health)),
                    ("to".into(), json!(health)),
                ]
                .into(),
            ),
        );
    }
    Ok(changed)
}

pub(super) fn now(write: &Write<'_>) -> Result<DateTime<Utc>, GoalError> {
    Ok(stored_time(write.now_millis()?)?.with_timezone(&Utc))
}
