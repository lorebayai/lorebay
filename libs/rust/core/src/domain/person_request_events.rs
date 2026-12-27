use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::entity::space_person_request::Model;
use crate::events::{
    EventKind, REQUEST_ASKER, REQUEST_ASKER_AGENT, REQUEST_CREATED, REQUEST_DECISION_VOIDED,
    REQUEST_STALE, REQUEST_WAITS_ON_AFTER,
};

pub(super) fn request_event_metadata(
    parent: &Model,
    kind: EventKind,
    blocking: bool,
) -> BTreeMap<String, Value> {
    let (before, after) = if kind == REQUEST_CREATED {
        (None, parent.waits_on)
    } else if kind == REQUEST_DECISION_VOIDED {
        (
            (parent.status == "pending")
                .then_some(parent.waits_on)
                .flatten(),
            parent.waits_on,
        )
    } else {
        (parent.waits_on, None)
    };
    let (before_state, after_state) = if kind == REQUEST_CREATED {
        ("", "pending")
    } else if kind == REQUEST_DECISION_VOIDED {
        (parent.status.as_str(), "pending")
    } else if kind == REQUEST_STALE {
        ("pending", "stale")
    } else {
        ("pending", "resolved")
    };
    [
        (
            "kind".into(),
            json!(super::person_request_list::request_wire_kind(parent)),
        ),
        ("blocking".into(), json!(blocking)),
        ("task_id".into(), json!(parent.from_task_id)),
        (
            REQUEST_ASKER.into(),
            json!(
                parent
                    .requester_agent_id
                    .is_none()
                    .then_some(parent.requested_by)
            ),
        ),
        (REQUEST_ASKER_AGENT.into(), json!(parent.requester_agent_id)),
        (
            "asker_sponsor".into(),
            json!(parent.requester_agent_id.map(|_| parent.requested_by)),
        ),
        ("waits_on_before".into(), json!(before)),
        (REQUEST_WAITS_ON_AFTER.into(), json!(after)),
        ("before".into(), json!(before_state)),
        ("after".into(), json!(after_state)),
    ]
    .into_iter()
    .chain(parent.goal_id.map(|id| ("goal_id".into(), json!(id))))
    .collect()
}
