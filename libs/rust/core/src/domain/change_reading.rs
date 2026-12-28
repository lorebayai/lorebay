use lorebay_messages::{Value as MessageValue, message};
use typed_builder::TypedBuilder;

use super::control_operations::{self, ControlRequest, Verdict};
use super::person_request_input::PersonRequestError;
use super::person_request_list::{ApprovalWords, RequestWords};
use super::person_request_withdraw::apply_withdrawal;
use super::person_requests::PersonRequest;
use super::request_ask::{ApprovalValue, clean_control_words};
use super::request_decide::{ReaderWrite, lock_for_reader, open_request_spaces};
use super::space_access::SpaceAccessError;
use super::stored::stored_time;
use crate::entity::space_person_request;
use crate::messages;
use crate::repository::PersonRequestRepository;
use crate::{
    ActorChannel, Caller, LibraryState, OperationHandle, SpaceEntry, StoredReason, TextSanitizer,
    Write, WriteOperation,
};

/// A pending control Approval as approving it now would word it for its parties.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ChangeReading {
    pub action: String,
    /// Each replaces the line of its name stored at the ask, or follows those.
    pub lines: Vec<ApprovalValue>,
}

/// Words a pending change as approving it now would make it, over the words stored at the ask.
/// Returns why instead, when there is no change left to approve.
pub(super) async fn read_change(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    reader: &Caller,
    row: &space_person_request::Model,
    words: &mut ApprovalWords,
) -> Result<Option<String>, PersonRequestError> {
    let Some(control) = control_operations::of(state.settings(), row)? else {
        return Ok(None);
    };
    let request = ControlRequest::from(row);
    let transaction = handle.transaction();
    let why = match control.check(transaction, &request).await? {
        Verdict::Ready(_) => None,
        Verdict::Refused(_) => return Ok(None),
        Verdict::AlreadyHolds(words) | Verdict::Gone { words, .. } => {
            Some(words.message(&state.settings().catalogs).english())
        }
    };
    if why.is_some() {
        // Stored effects would read as what is still to come.
        words.values.clear();
        return Ok(why);
    }
    let write = Write::preview(state, transaction);
    let Some(approver) = approver(&write, reader, row).await? else {
        return Ok(None);
    };
    // Work in many spaces is named to a person as their memberships stand at this read.
    let spaceless = row.space_id.is_none();
    let viewer = if spaceless && !reader.is_agent() {
        reader
    } else {
        &approver
    };
    if let Some(reading) = control.reading(&write, viewer, &request).await? {
        words.action = reading.action;
        for line in reading.lines {
            match words
                .values
                .iter_mut()
                .find(|value| value.name == line.name)
            {
                Some(value) => *value = line,
                None => words.values.push(line),
            }
        }
        // An agent's inactive membership refuses its work reads, so it gets the counts alone.
        if spaceless && reader.is_agent() {
            drop_work_lines(&mut words.values);
        }
        // Names read now never passed the cleaning the ask's words did.
        let mut removed = TextSanitizer::new();
        let (action, values) = (&mut words.action, &mut words.values);
        clean_control_words(&mut removed, action, values, "the approval");
    }
    Ok(None)
}

/// Drops the lines of a change with no space that name work, and with it spaces.
pub(super) fn drop_work_lines(values: &mut Vec<ApprovalValue>) {
    let kept = ["Effects", "Name", "Target", "Username"];
    values.retain(|value| kept.contains(&value.name.as_str()));
}

/// The words of a change that holds already: `holds` names a variant of `work-end-no-change`.
pub fn change_holds(holds: &str, name: &str, place: &str, role: &str) -> StoredReason {
    let text = |value: &str| MessageValue::Text(value.to_owned());
    let words = message!(
        messages,
        "work-end-no-change",
        holds = text(holds),
        name = text(name),
        place = text(place),
        role = text(role)
    );
    StoredReason::coded("work_end.no_change", words)
}

/// Why the request of a change that need not, or can not, be made closes.
pub(super) fn closing(verdict: Verdict) -> Option<(&'static str, StoredReason)> {
    match verdict {
        Verdict::AlreadyHolds(words) => Some(("request.no_longer_needed", words)),
        Verdict::Gone { cause, words } => Some((cause, words)),
        Verdict::Ready(_) | Verdict::Refused(_) => None,
    }
}

/// Closes a change this read found no longer to be made, so its asker reads that none was.
pub(super) async fn close_unneeded(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<bool, PersonRequestError> {
    let ours = matches!(&request.details.words, Some(RequestWords::Approval(words)) if words.server_worded);
    if !ours || request.details.already_holds.is_none() {
        return Ok(false);
    }
    let id = request.details.id.as_str();
    let closed = state
        .run_retrying_write(async move |write| withdraw_unneeded(write, caller, id).await)
        .await;
    match closed {
        // A held space takes no write; the request stays open until the hold ends.
        Err(PersonRequestError::Access(SpaceAccessError::Held { .. })) => Ok(false),
        closed => closed.map(|()| true),
    }
}

async fn withdraw_unneeded(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
) -> Result<(), PersonRequestError> {
    write.begin_server_operation_as(WriteOperation::WithdrawRequest)?;
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let (row, role) =
        lock_for_reader(write, caller, (&discovered, request), ReaderWrite::Opening).await?;
    let control = control_operations::of(write.state().settings(), &row)?;
    let end = match control.filter(|_| row.status == "pending") {
        Some(control) => {
            let stored = ControlRequest::from(&row);
            closing(control.check(write.transaction(), &stored).await?)
        }
        None => None,
    };
    let Some((cause, words)) = end else {
        write.finish_without_record();
        return Ok(());
    };
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    open_request_spaces(write, &row, entry, None).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    let tenant = &caller.tenant_id;
    apply_withdrawal(write, tenant, row, (cause, &words, None), now).await?;
    Ok(())
}

/// The person who would approve, in a browser, whoever is reading.
async fn approver(
    write: &Write<'_>,
    reader: &Caller,
    row: &space_person_request::Model,
) -> Result<Option<Caller>, PersonRequestError> {
    let Some(person) = row.waits_on else {
        return Ok(None);
    };
    let person = Caller {
        agent: None,
        agent_sign_in_id: None,
        channel: Some(ActorChannel::Web),
        person_id: person.to_string(),
        ..reader.clone()
    };
    Ok(write
        .state()
        .read_caller(write.transaction(), &person)
        .await?)
}
