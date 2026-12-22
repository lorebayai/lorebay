use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use lorebay_storage::ErasureRecord;

use crate::{
    AgentWriteReservation, Caller, EventKind, FactName, Refs, States, StorageTotals,
    WriteOperation, WriteRecord, WriteScope,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperationWriteRecord {
    #[builder(default = Vec::new())]
    pub work_transitions: Vec<WorkTransition>,
    #[builder(default = None)]
    pub deleted_space: Option<StorageTotals>,
    pub operation: WriteOperation,
    #[builder(default = None)]
    pub event_kind: Option<EventKind>,
    #[builder(default = None)]
    pub occurred_at: Option<DateTime<Utc>>,
    pub caller: Option<Caller>,
    pub scope: WriteScope,
    pub space_id: Option<String>,
    pub refs: Vec<Refs>,
    #[builder(default = BTreeMap::new())]
    pub metadata: BTreeMap<String, serde_json::Value>,
    #[builder(default = BTreeMap::new())]
    pub fact_names: BTreeMap<Uuid, FactName>,
}

#[derive(Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteOutcome<T> {
    #[builder(default = Vec::new())]
    pub erasure_records: Vec<ErasureRecord>,
    #[builder(default = None)]
    pub rate_limit_reservation: Option<AgentWriteReservation>,
    pub value: T,
    pub records: Vec<OperationWriteRecord>,
}

/// A departure's row transition, expanded into an event under its outer operation.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WorkTransition {
    #[builder(default = BTreeMap::new())]
    pub fact_names: BTreeMap<Uuid, FactName>,
    #[builder(default = Vec::new())]
    pub recipients: Vec<Uuid>,
    #[builder(default = BTreeMap::new())]
    pub metadata: BTreeMap<String, serde_json::Value>,
    pub kind: EventKind,
    pub refs: Refs,
    pub states: States,
    pub cause: String,
}

impl OperationWriteRecord {
    pub fn as_record(&self) -> WriteRecord<'_> {
        WriteRecord {
            operation: self.operation,
            event_kind: self.event_kind,
            caller: self.caller.as_ref(),
            scope: &self.scope,
            space_id: self.space_id.clone(),
            refs: &self.refs,
            metadata: self.metadata.clone(),
        }
    }
}
