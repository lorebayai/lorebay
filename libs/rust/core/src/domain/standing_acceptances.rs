use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::task_review::TaskReviewState;
use crate::repository::TaskVerdictRepository;

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StandingAcceptance {
    pub verdict_id: Uuid,
    pub version_id: Uuid,
    pub decided_at: DateTime<Utc>,
    pub own_party: bool,
}

/// Returns each task's standing acceptances ordered by result version, for internal task UUIDs
/// (as in task events).
///
/// This is for the Host's own rules, takes no lock and checks no caller.
pub async fn read_standing_task_acceptances<C: ConnectionTrait>(
    connection: &C,
    tenant_id: Uuid,
    task_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<StandingAcceptance>>, DbErr> {
    let rows = TaskVerdictRepository::builder()
        .connection(connection)
        .build()
        .standing_for_tasks(tenant_id, task_ids)
        .await?;
    let mut seen_results = HashSet::new();
    let mut acceptances: HashMap<Uuid, Vec<StandingAcceptance>> = HashMap::new();
    for (task_id, version_id, verdict_id, verdict, created_at, own_party) in rows {
        if !seen_results.insert(version_id) || verdict != TaskReviewState::Accepted.as_str() {
            continue;
        }
        acceptances
            .entry(task_id)
            .or_default()
            .push(StandingAcceptance {
                verdict_id,
                version_id,
                decided_at: created_at.to_utc(),
                own_party,
            });
    }
    Ok(acceptances)
}
