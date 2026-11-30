use typed_builder::TypedBuilder;

use crate::{Caller, WriteOperation, WriteRecord};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperationWriteRecord {
    pub operation: WriteOperation,
    pub caller: Option<Caller>,
    pub space_id: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PendingFileDeletions {
    pub(crate) locations: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteOutcome<T> {
    pub value: T,
    pub records: Vec<OperationWriteRecord>,
    pub pending_deletions: PendingFileDeletions,
}

impl OperationWriteRecord {
    pub fn as_record(&self) -> WriteRecord<'_> {
        WriteRecord {
            operation: self.operation,
            caller: self.caller.as_ref(),
            space_id: self.space_id.clone(),
        }
    }
}
