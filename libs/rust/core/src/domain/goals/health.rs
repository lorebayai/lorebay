use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, NaiveDate, Utc};
use sea_orm::Set;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;

use super::check_state::FAILED;
use super::{GoalError, GoalHealthValue};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::stored::stored_time;
use crate::entity::{space_goal, space_goal_pursuit, space_goal_terms};
use crate::repository::CheckStanding;
use crate::{GOAL_HEALTH_CHANGED, RecordRef, Refs, Write, WriteOperation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct HealthFacts<'a> {
    pub state: &'a str,
    pub deadline: Option<NaiveDate>,
    /// Since when nobody has pursued the goal, or none while an agent does.
    pub unpursued_since: Option<DateTime<Utc>>,
    /// The goal's checks that a finding has set, in check order.
    pub standings: &'a [CheckStanding],
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Derived {
    pub rules: Vec<HealthRule>,
    pub due_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum HealthRule {
    CheckFailed { number: i64, at: DateTime<Utc> },
    NoPursuer,
    PastDeadline,
}

impl HealthRule {
    pub(super) const fn health(self) -> GoalHealthValue {
        match self {
            Self::NoPursuer => GoalHealthValue::AtRisk,
            Self::CheckFailed { .. } | Self::PastDeadline => GoalHealthValue::OffTrack,
        }
    }

    pub(super) fn reason(self, deadline: Option<NaiveDate>, today: NaiveDate, key: &str) -> String {
        match self {
            Self::CheckFailed { number, at } => format!(
                "{} failed · {}",
                format_key(KeyKind::Check, number),
                format_month_day(at.fixed_offset())
            ),
            Self::NoPursuer => format!("No agent is working on {key}"),
            Self::PastDeadline => format!(
                "{} d past deadline",
                deadline.map_or(0, |date| (today - date).num_days())
            ),
        }
    }
}

pub(super) fn derive(
    facts: HealthFacts<'_>,
    today: NaiveDate,
    (now, stalled_after): (DateTime<Utc>, Duration),
) -> Derived {
    let mut rules = Vec::new();
    let mut pending = Vec::new();
    if facts.state == "active" {
        rules.extend(
            facts
                .standings
                .iter()
                .filter(|check| check.state == FAILED)
                .map(|check| HealthRule::CheckFailed {
                    number: check.number,
                    at: check.at.with_timezone(&Utc),
                }),
        );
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
        if let Some(since) = facts.unpursued_since {
            let due = since + stalled_after;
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

/// Derives a goal's health; `standings` are those of this goal at `terms`.
pub(super) fn for_goal(
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    (latest, waiting): (Option<&space_goal_pursuit::Model>, bool),
    standings: &[CheckStanding],
    (now, stalled_after): (DateTime<Utc>, Duration),
) -> Derived {
    let active_since = row.active_since.with_timezone(&Utc);
    let unpursued_since = match latest {
        None => Some(active_since),
        Some(pursuit) => pursuit
            .ended_at
            .map(|ended| ended.with_timezone(&Utc).max(active_since)),
    };
    derive(
        HealthFacts {
            state: &row.state,
            deadline: terms
                .deadline
                .as_deref()
                .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()),
            // A goal that waits for its owner needs no agent.
            unpursued_since: unpursued_since.filter(|_| !waiting),
            standings,
        },
        now.date_naive(),
        (now, stalled_after),
    )
}

impl Derived {
    pub(super) fn health(&self) -> Option<String> {
        self.rules.first().map(|rule| {
            match rule {
                HealthRule::NoPursuer => "at_risk",
                HealthRule::CheckFailed { .. } | HealthRule::PastDeadline => "off_track",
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
        record_change(write, operation, before, &derived);
    }
    Ok(changed)
}

/// Records a goal's new health under an operation.
pub(super) fn record_change(
    write: &mut Write<'_>,
    operation: WriteOperation,
    before: &space_goal::Model,
    derived: &Derived,
) {
    let refs = Refs::builder()
        .space_id(Some(before.space_id))
        .record(Some(
            RecordRef::builder()
                .kind("goal")
                .id(before.id)
                .key(format_key(KeyKind::Goal, before.number))
                .build(),
        ))
        .build();
    let mut metadata = BTreeMap::from([
        ("from".into(), json!(before.health)),
        ("to".into(), json!(derived.health())),
    ]);
    // Only active goals notify health changes; ending or activating/reactivating one does not.
    if before.state == "active"
        && !matches!(
            operation,
            WriteOperation::ConfirmGoal | WriteOperation::DropGoal
        )
    {
        metadata.insert("recipients".into(), json!([before.owner_person_id]));
    }
    write.record_kind_metadata(
        operation,
        GOAL_HEALTH_CHANGED,
        &before.tenant_id.to_string(),
        (vec![refs], metadata),
    );
}

pub(super) fn now(write: &Write<'_>) -> Result<DateTime<Utc>, GoalError> {
    Ok(stored_time(write.now_millis()?)?.with_timezone(&Utc))
}
