use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::entity::space_person_request::Model;
use crate::events::{EventKind, REQUEST_CREATED};

pub(super) fn request_event_metadata(
    parent: &Model,
    kind: EventKind,
    blocking: bool,
) -> BTreeMap<String, Value> {
    let (before, after) = if kind == REQUEST_CREATED {
        (None, parent.waits_on)
    } else {
        (parent.waits_on, None)
    };
    let (before_state, after_state) = if kind == REQUEST_CREATED {
        ("", "pending")
    } else {
        ("pending", "resolved")
    };
    BTreeMap::from([
        (
            "kind".into(),
            json!(if parent.kind == "knowledge" {
                "proposal"
            } else {
                &parent.kind
            }),
        ),
        ("blocking".into(), json!(blocking)),
        (
            "asker".into(),
            json!(
                parent
                    .requester_agent_id
                    .is_none()
                    .then_some(parent.requested_by)
            ),
        ),
        ("asker_agent".into(), json!(parent.requester_agent_id)),
        (
            "asker_sponsor".into(),
            json!(parent.requester_agent_id.map(|_| parent.requested_by)),
        ),
        ("waits_on_before".into(), json!(before)),
        ("waits_on_after".into(), json!(after)),
        ("before".into(), json!(before_state)),
        ("after".into(), json!(after_state)),
    ])
}
