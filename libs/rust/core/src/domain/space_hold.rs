use chrono::{DateTime, Duration, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Catalogs, Message};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::request_decide::live_database_now;
use super::stored::{stored_id, stored_time};
use crate::entity::space_hold as hold;
use crate::operation::object_refs;
use crate::repository::{SpaceRepository, active_holds};
use crate::{
    LibraryState, SpaceAccessError, SpaceError, SpaceInputError, TenantError, Write,
    WriteOperation, lock_tenant_for_space_state, require_live_tenant,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceHold {
    pub reason: String,
    pub values: Map<String, Value>,
    pub sentence: String,
    pub set_at: ApiTime,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceHoldInput {
    pub reason: String,
    pub sentence: Message,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceHoldScope {
    Space(Uuid),
    Tenant,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceHoldResult {
    pub hold: Option<SpaceHold>,
    pub effective_hold: Option<SpaceHold>,
    pub changed: bool,
}

impl SpaceHold {
    pub(crate) fn from_row(row: hold::Model, catalogs: &Catalogs) -> Self {
        let values = row.values.as_object().cloned().unwrap_or_default();
        Self {
            sentence: catalogs.stored(&row.reason, &values).english(),
            reason: row.reason,
            values,
            set_at: ApiTime(row.set_at.to_utc()),
        }
    }
}

impl hold::Model {
    pub(crate) fn refusal(&self, catalogs: &Catalogs) -> SpaceAccessError {
        SpaceAccessError::Held {
            reason: self.reason.clone(),
            sentence: catalogs.stored(
                &self.reason,
                &self.values.as_object().cloned().unwrap_or_default(),
            ),
        }
    }
}

/// Sets, changes or lifts the Host's hold in a single write.
pub async fn change_space_hold(
    state: &LibraryState,
    tenant_id: &str,
    scope: SpaceHoldScope,
    hold: Option<SpaceHoldInput>,
) -> Result<SpaceHoldResult, SpaceError> {
    state
        .run_write(async |write| change_space_hold_in(write, tenant_id, scope, hold).await)
        .await
}

pub async fn change_space_hold_in(
    write: &mut Write<'_>,
    tenant_id: &str,
    scope: SpaceHoldScope,
    hold: Option<SpaceHoldInput>,
) -> Result<SpaceHoldResult, SpaceError> {
    let hold = hold
        .map(|input| validate_hold(input, &write.state().settings().catalogs))
        .transpose()?;
    write.begin_server_operation_as(WriteOperation::ChangeSpaceHold)?;
    let tenant = stored_id(tenant_id).ok_or(TenantError::NotFound)?;
    let space = match scope {
        SpaceHoldScope::Tenant => None,
        SpaceHoldScope::Space(id) => Some(id),
    };
    require_live_tenant(write.transaction(), tenant_id).await?;
    check_hold_scope(write, tenant, space).await?;
    write.check_tenant(tenant_id)?;
    if let Some(id) = space {
        write.check_space(&id.to_string())?;
    }
    lock_tenant_for_space_state(write.transaction(), tenant_id).await?;
    check_hold_scope(write, tenant, space).await?;
    let mut holds = active_holds(write.transaction(), [tenant], space).await?;
    let before = holds.remove(&(tenant, space));
    let tenant_hold = holds
        .remove(&(tenant, None))
        .map(|row| SpaceHold::from_row(row, &write.state().settings().catalogs));
    let unchanged = before.as_ref().map(|row| (&row.reason, &row.values))
        == hold
            .as_ref()
            .map(|input| (input.reason.as_ref(), input.values.as_ref()));
    let active = if unchanged {
        write.finish_without_record();
        before
    } else {
        let after = save_hold(write, (tenant, space), before.clone(), hold).await?;
        let refs = match space {
            Some(id) => object_refs("space", id, Some(id)),
            None => object_refs("tenant", tenant, None),
        };
        write.record_metadata(
            WriteOperation::ChangeSpaceHold,
            tenant_id,
            vec![refs],
            [
                ("before".into(), event_hold(before.as_ref())),
                ("after".into(), event_hold(after.as_ref())),
                (
                    "reason".into(),
                    json!(after.as_ref().or(before.as_ref()).map(|row| &row.reason)),
                ),
            ]
            .into(),
        );
        after
    };
    let hold = active.map(|row| SpaceHold::from_row(row, &write.state().settings().catalogs));
    Ok(SpaceHoldResult {
        effective_hold: tenant_hold.or_else(|| hold.clone()),
        hold,
        changed: !unchanged,
    })
}

fn validate_hold(
    input: SpaceHoldInput,
    catalogs: &Catalogs,
) -> Result<hold::ActiveModel, SpaceError> {
    if !(1..=100).contains(&input.reason.len())
        || !input
            .reason
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(SpaceInputError::InvalidHoldReason.into());
    }
    let values = catalogs
        .storable_values(&input.reason, &input.sentence)
        .ok_or_else(|| anyhow::anyhow!("Unregistered space hold reason: {}", input.reason))?;
    Ok(hold::ActiveModel {
        reason: Set(input.reason),
        values: Set(json!(values)),
        ..Default::default()
    })
}

async fn check_hold_scope(
    write: &Write<'_>,
    tenant: Uuid,
    space: Option<Uuid>,
) -> Result<(), SpaceError> {
    if let Some(id) = space {
        SpaceRepository::builder()
            .connection(write.transaction())
            .build()
            .live_by_id(&id.to_string())
            .await?
            .filter(|row| row.tenant_id == tenant)
            .ok_or(TenantError::NotFound)?;
    }
    Ok(())
}

async fn save_hold(
    write: &Write<'_>,
    (tenant, space): (Uuid, Option<Uuid>),
    before: Option<hold::Model>,
    input: Option<hold::ActiveModel>,
) -> Result<Option<hold::Model>, SpaceError> {
    let now = stored_time(write.now_millis()?)?;
    let tx = write.transaction();
    let db_now = live_database_now(tx).await?.fixed_offset();
    match (before, input) {
        (Some(row), Some(input)) => {
            let revision = row.revision + 1;
            let mut active = row.into_active_model();
            active.reason = input.reason;
            active.values = input.values;
            active.revision = Set(revision);
            active.set_at = Set(now);
            active.updated_at = Set(now);
            Ok(Some(active.update(tx).await?))
        }
        (Some(row), None) => {
            let mut active = row.into_active_model();
            active.ended_at = Set(Some(now));
            active.db_ended_at = Set(Some(db_now));
            active.restart_lease_ms = Set(Some(
                i64::try_from(write.task_settings().claim_lease.as_millis())
                    .map_err(anyhow::Error::from)?,
            ));
            active.updated_at = Set(now);
            active.update(tx).await?;
            Ok(None)
        }
        (None, Some(input)) => Ok(Some(
            hold::ActiveModel {
                id: Set(Uuid::now_v7()),
                tenant_id: Set(tenant),
                space_id: Set(space),
                reason: input.reason,
                values: input.values,
                revision: Set(1),
                set_at: Set(now),
                started_at: Set(now),
                db_started_at: Set(db_now),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(tx)
            .await?,
        )),
        (None, None) => Ok(None),
    }
}

fn event_hold(row: Option<&hold::Model>) -> Value {
    json!({
        "held": row.is_some(),
        "reason": row.map(|row| &row.reason),
        "revision": row.map(|row| row.revision),
        "set_at": row.map(|row| ApiTime(row.set_at.to_utc())),
    })
}

pub(crate) type Episode = (DateTime<Utc>, Option<DateTime<Utc>>);

#[derive(Clone, Debug, Default)]
pub(crate) struct HoldEpisodes(Vec<HoldEpisode>);

#[derive(Clone, Copy, Debug)]
pub(crate) struct HoldEpisode {
    pub span: Episode,
    pub restart: Option<(DateTime<Utc>, i64)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EffectivePick {
    Frozen {
        remaining: Duration,
        display_deadline: DateTime<Utc>,
    },
    Unfrozen {
        effective_deadline: DateTime<Utc>,
        expired: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct EffectiveClaim {
    pub started_at: DateTime<Utc>,
    pub lapses_at: DateTime<Utc>,
    pub is_lapsed: bool,
    pub grace_ends_at: Option<DateTime<Utc>>,
}

impl EffectiveClaim {
    pub(super) fn grace_ended(self, now: i64) -> bool {
        self.grace_ends_at
            .is_some_and(|end| now >= end.timestamp_millis())
    }
}

impl HoldEpisodes {
    pub fn new(intervals: Vec<Episode>) -> Self {
        Self::with_restarts(
            intervals
                .into_iter()
                .map(|span| HoldEpisode {
                    span,
                    restart: None,
                })
                .collect(),
        )
    }

    pub fn with_restarts(mut intervals: Vec<HoldEpisode>) -> Self {
        intervals.retain(|row| row.span.1.is_none_or(|end| end >= row.span.0));
        intervals.sort_unstable_by_key(|row| row.span.0);
        let mut union: Vec<HoldEpisode> = Vec::new();
        for row in intervals {
            let Some(previous) = union.last_mut() else {
                union.push(row);
                continue;
            };
            let Some(end) = previous.span.1 else {
                break;
            };
            if row.span.0 > end {
                union.push(row);
            } else if row.span.1.is_none()
                || (row.span.1, row.restart) > (previous.span.1, previous.restart)
            {
                previous.span.1 = row.span.1;
                previous.restart = row.restart;
            }
        }
        Self(union)
    }

    pub fn is_held(&self) -> bool {
        self.0.last().is_some_and(|row| row.span.1.is_none())
    }

    pub fn active_elapsed(&self, since: i64, now: i64) -> i64 {
        let paused: i64 = self
            .0
            .iter()
            .map(|row| {
                let (start, end) = row.span;
                let start = since.max(start.timestamp_millis());
                let end = end.map_or(now, |end| now.min(end.timestamp_millis()));
                (end - start).max(0)
            })
            .sum();
        now - since - paused
    }

    pub(crate) fn add_active(
        &self,
        since: DateTime<Utc>,
        duration: Duration,
    ) -> Option<DateTime<Utc>> {
        let mut finish = since + duration;
        for row in &self.0 {
            let (start, end) = row.span;
            if finish <= start {
                break;
            }
            let end = end?;
            finish += (end - start.max(since)).max(Duration::zero());
        }
        Some(finish)
    }
}

impl EffectivePick {
    pub fn expired_at(self) -> Option<DateTime<Utc>> {
        match self {
            Self::Unfrozen {
                effective_deadline,
                expired: true,
            } => Some(effective_deadline),
            _ => None,
        }
    }

    pub fn deadline(self) -> DateTime<Utc> {
        match self {
            Self::Frozen {
                display_deadline, ..
            } => display_deadline,
            Self::Unfrozen {
                effective_deadline, ..
            } => effective_deadline,
        }
    }
}

pub(crate) fn effective_pick_deadline(
    db_episodes: &HoldEpisodes,
    created_at: DateTime<Utc>,
    deadline_at: DateTime<Utc>,
    db_now: DateTime<Utc>,
) -> EffectivePick {
    let mut effective_deadline = deadline_at;
    for row in &db_episodes.0 {
        let (start, end) = row.span;
        if end.is_some_and(|end| end <= created_at) {
            continue;
        }
        if effective_deadline <= start {
            break;
        }
        let start = start.max(created_at);
        let Some(end) = end else {
            let remaining = effective_deadline - start;
            return EffectivePick::Frozen {
                remaining,
                display_deadline: db_now + remaining,
            };
        };
        effective_deadline += end - start;
    }
    EffectivePick::Unfrozen {
        effective_deadline,
        expired: effective_deadline <= db_now,
    }
}

pub(super) fn effective_claim(
    app_episodes: &HoldEpisodes,
    (mut started_at, mut lapses_at): (DateTime<Utc>, DateTime<Utc>),
    grace: Duration,
    now: DateTime<Utc>,
) -> EffectiveClaim {
    for row in &app_episodes.0 {
        let (start, end) = row.span;
        if end.is_some_and(|end| end <= started_at) {
            continue;
        }
        if lapses_at <= start || start > now {
            break;
        }
        let Some(lift) = end.filter(|end| *end <= now) else {
            return EffectiveClaim {
                started_at,
                lapses_at,
                is_lapsed: false,
                grace_ends_at: None,
            };
        };
        if let Some((_, millis)) = row.restart {
            lapses_at = lift + Duration::milliseconds(millis);
            started_at = lift;
        }
    }
    EffectiveClaim {
        started_at,
        lapses_at,
        is_lapsed: lapses_at <= now,
        grace_ends_at: app_episodes.add_active(lapses_at, grace),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    fn episodes(spans: &[(i64, Option<i64>)]) -> HoldEpisodes {
        HoldEpisodes::new(
            spans
                .iter()
                .map(|(start, end)| (at(*start), end.map(at)))
                .collect(),
        )
    }

    #[test]
    fn pick_deadline_counts_only_active_time_since_creation() {
        let cases = [
            (vec![(0, None)], 5, 15, 30, None, 40),
            (vec![(0, Some(20))], 5, 15, 30, Some(30), 30),
            (
                vec![(3, Some(13)), (7, Some(16)), (17, Some(21))],
                1,
                11,
                40,
                Some(28),
                28,
            ),
            (vec![(1, Some(5)), (15, None)], 5, 15, 25, Some(15), 15),
        ];
        for (spans, created, deadline, now, expired, displayed) in cases {
            let pick =
                effective_pick_deadline(&episodes(&spans), at(created), at(deadline), at(now));
            assert_eq!(pick.expired_at(), expired.map(at));
            assert_eq!(pick.deadline(), at(displayed));
        }
    }

    #[test]
    fn claim_restarts_live_leases_and_pauses_lapse_grace() {
        let cases = [
            (vec![(1, Some(15))], 20, 30, 25, 30, false, Some(54)),
            (vec![(10, None)], 0, 30, 80, 30, false, None),
            (vec![(10, Some(40))], 0, 30, 50, 70, false, Some(94)),
            (vec![(29, Some(29))], 0, 30, 31, 59, false, Some(83)),
            (vec![(40, Some(65))], 0, 30, 80, 30, true, Some(79)),
            (vec![(40, None)], 0, 30, 80, 30, true, None),
        ];
        for (spans, started, lapses, now, effective, lapsed, grace) in cases {
            let claim = effective_claim(
                &HoldEpisodes::with_restarts(
                    spans
                        .iter()
                        .map(|&(start, end)| HoldEpisode {
                            span: (at(start), end.map(at)),
                            restart: end.map(|end| (at(end), 30_000)),
                        })
                        .collect(),
                ),
                (at(started), at(lapses)),
                Duration::seconds(24),
                at(now),
            );
            assert_eq!(claim.lapses_at, at(effective));
            assert_eq!(claim.is_lapsed, lapsed);
            assert_eq!(claim.grace_ends_at, grace.map(at));
        }
    }
}
