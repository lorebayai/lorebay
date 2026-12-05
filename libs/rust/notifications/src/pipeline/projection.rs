use chrono::{DateTime, Utc};
use lorebay_core::{Event, RecordRef};
use sea_orm::Set;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::entity::notification::ActiveModel;
use crate::{NOTIFICATIONS_GENERATION, NotificationType};

use super::Recipient;

pub(super) struct Projection {
    pub(super) type_key: String,
    agent_id: Option<Uuid>,
    event_id: Uuid,
    pub(super) occurred_at: DateTime<Utc>,
    kind: String,
    fields: Value,
    object_refs: Value,
    space_id: Option<Uuid>,
}

impl Projection {
    pub(super) fn for_event(notice: &NotificationType, event: &Event) -> Option<Self> {
        let kind = notice.update_kind.as_ref()?.key().to_owned();
        let fields = (notice.handler.fields(event)?).0.into_iter().collect();
        Some(Self {
            type_key: notice.key.clone(),
            agent_id: event.actor.as_ref().and_then(|actor| actor.agent_id),
            event_id: event.id,
            occurred_at: event.occurred_at,
            kind,
            fields: Value::Object(fields),
            object_refs: json!({
                "record": event.refs.record.as_ref().map(compact_ref),
                "outermost": event.refs.outermost.as_ref().map(compact_ref),
                "version": event.refs.version,
            }),
            space_id: event.refs.space_id,
        })
    }

    pub(super) fn row(&self, recipient: &Recipient, code: &str, now: DateTime<Utc>) -> ActiveModel {
        ActiveModel {
            id: Set(recipient.notification_id),
            generation: Set(NOTIFICATIONS_GENERATION),
            code: Set(code.to_owned()),
            account_id: Set(recipient.account_id),
            tenant_id: Set(recipient.tenant_id),
            person_id: Set(recipient.person_id),
            event_id: Set(self.event_id),
            occurred_at: Set(self.occurred_at.fixed_offset()),
            type_key: Set(self.type_key.clone()),
            kind: Set(Some(self.kind.clone())),
            object_refs: Set(self.object_refs.clone()),
            space_id: Set(self.space_id),
            agent_id: Set(self.agent_id),
            fields: Set(self.fields.clone()),
            created_at: Set(now.fixed_offset()),
        }
    }
}

fn compact_ref(record: &RecordRef) -> Value {
    json!({ "kind": record.kind, "id": record.id })
}
