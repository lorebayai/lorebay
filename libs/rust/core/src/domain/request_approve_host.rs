use lorebay_messages::message;
use serde_json::json;
use uuid::Uuid;

use super::key::ItemRef;
use super::person_request_withdraw::{HostDecision, HostReason, prepare_host_decision};
use super::person_requests::person_request_result;
use super::request_decide::{
    event_parts, queue_answer_arrival, save_request, settle_attached_joins,
};
use super::stored::stored_time;
use super::{PersonRequest, PersonRequestError};
use crate::entity::space_person_request as request;
use crate::events::REQUEST_RESOLVED;
use crate::messages;
use crate::{Write, WriteOperation};

/// Approves, as the server, the request Core opened for a held join, and admits the agent once no other OK waits.
///
/// `request` is its ID. `reason.words` become the request's outcome, so they must name no person.
/// No request kind's check or effect runs. Run it under `run_retrying_write`: a join attached
/// meanwhile answers `StalePlan`.
///
/// Refuses any other request with `validation.failed`, and one that a person, a withdrawal or a
/// change already closed with `request.already_decided`, `request.already_withdrawn` or
/// `request.already_stale`. A second approval by the server records nothing.
pub async fn approve_host_request(
    write: &mut Write<'_>,
    tenant: &str,
    request: Uuid,
    reason: HostReason,
) -> Result<PersonRequest, PersonRequestError> {
    let (words, row) =
        prepare_host_decision(write, tenant, request, &reason, HostDecision::Approval).await?;
    let space = row.space_id.map(|id| id.to_string());
    let id = row.id.to_string();
    match (row.status.as_str(), row.decided_by) {
        ("pending", _) => {
            resolve(
                write,
                tenant,
                row,
                (
                    reason.code,
                    words.message(write.handle().catalogs()).english(),
                ),
            )
            .await?
        }
        // Only the server's own approval resolves such a request with no decider.
        ("resolved", None) => write.finish_without_record(),
        ("resolved", Some(_)) => {
            let detail = message!(messages, "core-request-already-decided");
            return Err(PersonRequestError::AlreadyDecided(detail));
        }
        ("withdrawn", _) => {
            let detail = message!(messages, "core-request-already-withdrawn");
            return Err(PersonRequestError::Withdrawn(detail));
        }
        _ => {
            let detail = message!(messages, "core-request-already-stale");
            return Err(PersonRequestError::AlreadyStale(detail));
        }
    }
    person_request_result(
        tenant,
        None,
        (write.handle(), write.state()),
        space.as_deref(),
        ItemRef::Id(&id),
    )
    .await
}

async fn resolve(
    write: &mut Write<'_>,
    tenant: &str,
    mut row: request::Model,
    (code, words): (&str, String),
) -> Result<(), PersonRequestError> {
    let now = stored_time(write.now_millis()?)?;
    row.status = "resolved".into();
    row.decided_at = Some(now);
    row.decision_id = Some(Uuid::now_v7());
    row.resolution_decision = Some("approve_request".into());
    row.resolution_text = Some(words);
    row.open_task_id = None;
    save_request(write, &row).await?;
    let (refs, mut metadata) = event_parts(&row, "pending");
    metadata.insert("cause".into(), json!(code));
    metadata.insert("recipients".into(), json!([]));
    write.record_kind_metadata(
        WriteOperation::ApproveRequest,
        REQUEST_RESOLVED,
        tenant,
        (refs, metadata),
    );
    let now = now.to_utc();
    let operation = WriteOperation::ApproveRequest;
    settle_attached_joins(write, (tenant, None), &row, operation, now).await?;
    queue_answer_arrival(write, &row, (now, None));
    Ok(())
}
