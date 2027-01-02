use std::collections::BTreeMap;
use std::mem::take;

use lorebay_http::SERVER_INTERNAL;
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::sha256_hex;
use typed_builder::TypedBuilder;

use super::control_operations::{self, ControlOperation, ControlRequest, Verdict};
use super::person_request_input::PersonRequestError;
use super::person_request_list::{
    ApprovalValueView, ApprovalWords, DecisionBound, PersonRequestListItem, RequestWords,
};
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

/// Hex digits of each claim's digest; a value read under another length matches nothing.
const CLAIM_DIGEST_DIGITS: usize = 16;

/// A pending control Approval as approving it now would word it for its parties.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ChangeReading {
    /// The card's action, in place of the one stored at the ask; `None` keeps the card's own.
    #[builder(default = None, setter(strip_option))]
    pub action: Option<String>,
    /// The card's lines, in place of those stored at the ask.
    pub lines: Vec<ReadingLine>,
    /// A line the card does not draw, named in a refusal when what it claims was not read.
    #[builder(default = None)]
    pub unseen: Option<ReadingLine>,
}

/// One line of a change's card, and what approving it agrees to.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReadingLine {
    pub value: ApprovalValue,
    /// Each thing the line says the change does, and how much of it. Approving is refused when the
    /// change now does one that was not read, or more of it.
    pub claims: Vec<(String, u64)>,
}

impl ChangeReading {
    /// What a reader saw: a digest of each thing the change does, and how much of it.
    fn confirmation(&self) -> Result<String, PersonRequestError> {
        let action = self.action.iter().map(|action| (claim("", action), 1));
        let lines = self.every_line().flat_map(ReadingLine::claimed);
        let claims: BTreeMap<_, _> = action.chain(lines).collect();
        Ok(serde_json::to_string(&claims).map_err(anyhow::Error::from)?)
    }

    /// What says the change does something, or more of it, than `read` stands for.
    fn grown(&self, read: &str) -> Vec<String> {
        let read: BTreeMap<String, u64> = serde_json::from_str(read).unwrap_or_default();
        let more = |(key, amount): (String, u64)| amount > read.get(&key).copied().unwrap_or(0);
        let action = self.action.clone();
        let action = action.filter(|action| more((claim("", action), 1)));
        let lines = self
            .every_line()
            .filter(|line| line.claimed().any(more))
            .map(|line| format!("{}: {}", line.value.name, line.value.value));
        action.into_iter().chain(lines).collect()
    }

    fn every_line(&self) -> impl Iterator<Item = &ReadingLine> {
        self.lines.iter().chain(&self.unseen)
    }
}

impl ReadingLine {
    /// A line that must still read as it did.
    pub fn stated(name: impl Into<String>, value: impl Into<String>) -> Self {
        let value = ApprovalValue::builder().name(name).value(value).build();
        let claims = vec![(value.value.clone(), 1)];
        Self { value, claims }
    }

    /// A line whose things may be fewer than read, but not more or others.
    pub fn counted<What: Into<String>>(
        name: impl Into<String>,
        value: impl Into<String>,
        claims: impl IntoIterator<Item = (What, u64)>,
    ) -> Self {
        let value = ApprovalValue::builder().name(name).value(value).build();
        let claims = claims
            .into_iter()
            .map(|(what, amount)| (what.into(), amount));
        Self {
            value,
            claims: claims.collect(),
        }
    }

    fn claimed(&self) -> impl Iterator<Item = (String, u64)> + '_ {
        let name = &self.value.name;
        self.claims
            .iter()
            .map(move |(what, amount)| (claim(name, what), *amount))
    }
}

/// Words a pending change on `item` as approving it now would make it, and marks its approval
/// with what was read. One with no change left to make offers none, and says why instead.
pub(super) async fn read_change(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    reader: &Caller,
    row: &space_person_request::Model,
    item: &mut PersonRequestListItem,
) -> Result<(), PersonRequestError> {
    let Some(RequestWords::Approval(words)) = &mut item.words else {
        return Ok(());
    };
    let Some(control) = control_operations::of(state.settings(), row)? else {
        return Ok(());
    };
    let request = ControlRequest::from(row);
    let transaction = handle.transaction();
    let why = match control.check(transaction, &request).await? {
        Verdict::Ready(_) => None,
        Verdict::Refused(_) => return Ok(()),
        Verdict::AlreadyHolds(words) | Verdict::Gone { words, .. } => {
            Some(words.message(&state.settings().catalogs).english())
        }
    };
    if why.is_some() {
        // Stored effects would read as what is still to come.
        words.values.clear();
        item.already_holds = why;
        item.decisions
            .retain(|decision| decision.operation != "approve_request");
        return Ok(());
    }
    let write = Write::preview(state, transaction);
    let Some(approver) = approver(&write, reader, row).await? else {
        return Ok(());
    };
    // Work in many spaces is named to a person as their memberships stand at this read.
    let spaceless = row.space_id.is_none();
    let viewer = if spaceless && !reader.is_agent() {
        reader
    } else {
        &approver
    };
    let reading = match control.reading(&write, viewer, &request).await {
        // A change that refuses itself, as the last Owner's removal does, says so on approval.
        Err(PersonRequestError::Member(error)) if error.code() != SERVER_INTERNAL.code => None,
        reading => reading?,
    };
    let Some(reading) = reading else {
        return Ok(());
    };
    let preview = reading.confirmation()?;
    for decision in &mut item.decisions {
        if let DecisionBound::Version { version } = decision.bound
            && decision.operation == "approve_request"
        {
            let preview = preview.clone();
            decision.bound = DecisionBound::Reading { preview, version };
        }
    }
    apply_reading_words(words, reading, spaceless && reader.is_agent());
    Ok(())
}

fn apply_reading_words(words: &mut ApprovalWords, reading: ChangeReading, drop_work: bool) {
    let mut action = reading.action.unwrap_or_else(|| take(&mut words.action));
    let mut values: Vec<ApprovalValue> = reading.lines.into_iter().map(|line| line.value).collect();
    // An agent's inactive membership refuses its work reads, so it gets the counts alone.
    if drop_work {
        drop_work_lines(&mut values);
    }
    // Names read now never passed the cleaning the ask's words did.
    let mut removed = TextSanitizer::new();
    clean_control_words(&mut removed, &mut action, &mut values, "the approval");
    words.action = action;
    words.action_code = None;
    words.action_values = None;
    words.values = values.into_iter().map(ApprovalValueView::from).collect();
}

/// Refuses approving a change that does more than `read` stands for, in the write that makes it.
pub(super) async fn check_read(
    (control, write): (&dyn ControlOperation, &Write<'_>),
    approver: &Caller,
    row: &ControlRequest,
    read: Option<&str>,
) -> Result<(), PersonRequestError> {
    let Some(reading) = control.reading(write, approver, row).await? else {
        return Ok(());
    };
    let Some(read) = read else {
        return Err(PersonRequestError::Validation {
            field: "preview",
            detail: message!(messages, "core-validation-failed-request-approve-preview"),
        });
    };
    let grown = reading.grown(read);
    if grown.is_empty() {
        return Ok(());
    }
    let lines = MessageValue::Text(grown.join("; "));
    let detail = message!(messages, "request-change-grew", lines = lines);
    Err(changed(detail, grown))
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

fn changed(detail: Message, preview: impl IntoIterator<Item = String>) -> PersonRequestError {
    #[expect(
        clippy::disallowed_methods,
        reason = "The lines repeat the card's own words, which it shows as they are"
    )]
    let preview = preview.into_iter().map(Message::verbatim).collect();
    PersonRequestError::LeavePreviewChanged { detail, preview }
}

// A digest keeps the confirmation value short, however long a title or a list of keys is.
fn claim(name: &str, what: &str) -> String {
    let mut digest = sha256_hex(&format!("{name}\n{what}"));
    digest.truncate(CLAIM_DIGEST_DIGITS);
    digest
}
