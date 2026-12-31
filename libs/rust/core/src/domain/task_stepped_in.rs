use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::people_names;
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::person_requests::decided;
use crate::entity::space_person_request;
use crate::repository::PersonRequestRepository;
use crate::{
    Caller, LibraryState, OperationHandle, PersonRequestStatus, RequestRead, RequestResolution,
    Suggestion,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SteppedIn {
    pub suggestions: Vec<RequestRead<Suggestion>>,
    pub answers: Vec<RequestRead<SteppedInAnswer>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SteppedInAnswer {
    pub id: String,
    #[schema(required = true)]
    pub key: Option<String>,
    pub kind: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
    #[schema(value_type = String)]
    pub status: PersonRequestStatus,
    #[schema(required = true)]
    pub decided_by: Option<String>,
    #[schema(required = true)]
    pub decided_at: Option<ApiTime>,
    #[schema(required = true)]
    pub resolution: Option<RequestResolution>,
}

pub(super) fn addressed_suggestions(
    suggestions: &[RequestRead<Suggestion>],
) -> Vec<RequestRead<Suggestion>> {
    suggestions
        .iter()
        .filter_map(RequestRead::full)
        .filter(|item| {
            item.receipts
                .iter()
                .any(|receipt| receipt.kind == "addressed")
        })
        .cloned()
        .map(RequestRead::Full)
        .collect()
}

pub(super) async fn task_answers(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (tenant, tasks): (Uuid, &[Uuid]),
    caller: Option<&Caller>,
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, Vec<RequestRead<SteppedInAnswer>>>> {
    let rows = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_tasks(tenant, tasks)
        .await?;
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|row| {
            row.kind != "result"
                && row.decided_by.is_some()
                && matches!(
                    row.status.as_str(),
                    "approved" | "rejected" | "dismissed" | "resolved"
                )
        })
        .collect();
    let ids = rows
        .iter()
        .filter_map(|row| row.decided_by)
        .map(|id| id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let names = people_names(handle.transaction(), &tenant.to_string(), &ids).await?;
    let projected = Box::pin(project_requests_at(
        (handle, state),
        &tenant.to_string(),
        caller,
        &rows,
        (RequestProjectionMode::Full, now),
    ))
    .await?;
    project_answers(&rows, projected, &names)
}

fn project_answers(
    rows: &[space_person_request::Model],
    projected: Vec<crate::PersonRequestListItem>,
    names: &HashMap<String, String>,
) -> Result<HashMap<Uuid, Vec<RequestRead<SteppedInAnswer>>>> {
    let by_id: HashMap<_, _> = rows.iter().map(|row| (row.id.to_string(), row)).collect();
    let mut answers: HashMap<_, Vec<_>> = HashMap::new();
    for details in projected {
        let row = by_id[&details.id];
        if details
            .resolution
            .as_ref()
            .is_some_and(|resolution| resolution.by.is_none())
            || !matches!(
                details.status,
                PersonRequestStatus::Approved
                    | PersonRequestStatus::Rejected
                    | PersonRequestStatus::Dismissed
                    | PersonRequestStatus::Resolved
            )
        {
            continue;
        }
        let name = row
            .decided_by
            .and_then(|id| names.get(&id.to_string()).cloned());
        let (decided_by, decided_at) = decided(row, &details, name);
        let decided_at = decided_at
            .map(|at| ApiTime::from_millis(at).context("Invalid request decision time"))
            .transpose()?;
        if let Some(task) = row.from_task_id {
            answers
                .entry(task)
                .or_default()
                .push(RequestRead::Full(SteppedInAnswer {
                    id: details.id,
                    key: details.key,
                    kind: details.kind,
                    short_link: details.short_link,
                    status: details.status,
                    decided_by,
                    decided_at,
                    resolution: details.resolution,
                }));
        }
    }
    Ok(answers)
}

pub(super) async fn load_stepped_in(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    (id, task): (Uuid, &mut crate::Task),
    suggestions: &[RequestRead<Suggestion>],
    now: DateTime<Utc>,
) -> Result<()> {
    if task.result.is_none() {
        return Ok(());
    }
    let tenant = Uuid::parse_str(&caller.tenant_id)?;
    task.stepped_in = Some(SteppedIn {
        suggestions: if state
            .settings()
            .released
            .contains(crate::SUGGESTIONS_SURFACE)
        {
            addressed_suggestions(suggestions)
        } else {
            Vec::new()
        },
        answers: task_answers((handle, state), (tenant, &[id]), Some(caller), now)
            .await?
            .remove(&id)
            .unwrap_or_default(),
    });
    Ok(())
}
