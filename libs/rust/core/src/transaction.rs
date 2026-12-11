use std::collections::BTreeMap;
use typed_builder::TypedBuilder;

use crate::{Caller, Refs, WriteOperation, WriteRecord, WriteScope};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperationWriteRecord {
    pub operation: WriteOperation,
    pub caller: Option<Caller>,
    pub scope: WriteScope,
    pub space_id: Option<String>,
    pub refs: Vec<Refs>,
    #[builder(default = BTreeMap::new())]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteOutcome<T> {
    pub value: T,
    pub records: Vec<OperationWriteRecord>,
}

impl OperationWriteRecord {
    pub fn as_record(&self) -> WriteRecord<'_> {
        WriteRecord {
            operation: self.operation,
            caller: self.caller.as_ref(),
            scope: &self.scope,
            space_id: self.space_id.clone(),
            refs: &self.refs,
            metadata: self.metadata.clone(),
        }
    }
}
