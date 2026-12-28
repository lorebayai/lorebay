use typed_builder::TypedBuilder;

use super::control_operations::{self, ControlRequest, Verdict};
use super::person_request_input::PersonRequestError;
use super::person_request_list::ApprovalWords;
use super::request_ask::ApprovalValue;
use crate::entity::space_person_request;
use crate::{ActorChannel, Caller, LibraryState, OperationHandle, Write};

/// What approving a control Approval would do now, worded for its parties.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ChangeReading {
    pub action: String,
    pub lines: Vec<ReadingLine>,
}

/// One line of a reading, with what it says the change does.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReadingLine {
    pub value: ApprovalValue,
    /// Each thing the line says the change does, and how much of it.
    pub claims: Vec<(String, u64)>,
}

impl ReadingLine {
    pub fn stated(name: impl Into<String>, value: impl Into<String>) -> Self {
        let value = ApprovalValue::builder().name(name).value(value).build();
        Self {
            claims: vec![(value.value.clone(), 1)],
            value,
        }
    }
}

/// Words a pending change as approving it now would make it, over the words stored at the ask.
pub(super) async fn read_change(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    reader: &Caller,
    row: &space_person_request::Model,
    words: &mut ApprovalWords,
) -> Result<(), PersonRequestError> {
    let Some(control) = control_operations::of(state.settings(), row)? else {
        return Ok(());
    };
    let request = ControlRequest::from(row);
    let transaction = handle.transaction();
    if !matches!(
        control.check(transaction, &request).await?,
        Verdict::Ready(_)
    ) {
        return Ok(());
    }
    let write = Write::preview(state, transaction);
    let Some(approver) = approver(&write, reader, row).await? else {
        return Ok(());
    };
    if let Some(reading) = control.reading(&write, &approver, &request).await? {
        words.action = reading.action;
        words.values = reading.lines.into_iter().map(|line| line.value).collect();
    }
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
        .await
        .map_err(anyhow::Error::from)?)
}
