use chrono::{DateTime, Utc};
use lorebay_core::{Event, RecordRef};
use sea_orm::Set;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::notification::ActiveModel;
use crate::{EventPolicy, NotificationObject, NotificationRefs, NotificationType};

use super::Recipient;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Projection {
    pub(super) type_key: String,
    pub(super) agent_id: Option<Uuid>,
    pub(super) event_id: Uuid,
    pub(super) event_kind: String,
    pub(super) schema_version: i16,
    pub(super) occurred_at: DateTime<Utc>,
    pub(super) kind: Option<String>,
    pub(super) fields: Value,
    pub(super) object_refs: Value,
    pub(super) record_id: Option<Uuid>,
    pub(super) outermost_id: Option<Uuid>,
    pub(super) space_id: Option<Uuid>,
}

impl Projection {
    pub(super) fn for_event(
        notice: &NotificationType,
        event: &Event,
    ) -> Option<(Self, EventPolicy)> {
        let fields = notice.handler.fields(event)?;
        let policy = notice.policy_for(&fields)?;
        let kind = policy
            .update_kind
            .as_ref()
            .map(|kind| kind.key().to_owned());
        let fields = fields.0.into_iter().collect();
        let projection = Self {
            type_key: notice.key.clone(),
            agent_id: notice.handler.agent(event),
            event_id: event.id,
            event_kind: event.kind.clone(),
            schema_version: event.schema_version,
            occurred_at: event.occurred_at,
            kind,
            fields: Value::Object(fields),
            object_refs: json!(NotificationRefs {
                record: event.refs.record.as_ref().map(compact_ref),
                outermost: event.refs.outermost.as_ref().map(compact_ref),
                version: event.refs.version,
            }),
            record_id: notice.handler.record_id(event),
            outermost_id: event.refs.outermost.as_ref().map(|record| record.id),
            space_id: event.refs.space_id,
        };
        Some((projection, policy))
    }

    pub(super) fn row(
        &self,
        recipient: &Recipient,
        code: &str,
        generation: i32,
        now: DateTime<Utc>,
    ) -> ActiveModel {
        let (tenant_id, person_id) = recipient.inbox_scope();
        ActiveModel {
            id: Set(recipient.notification_id),
            generation: Set(generation),
            code: Set(code.to_owned()),
            account_id: Set(recipient.id),
            tenant_id: Set(tenant_id),
            person_id: Set(person_id),
            event_id: Set(self.event_id),
            occurred_at: Set(self.occurred_at.fixed_offset()),
            type_key: Set(self.type_key.clone()),
            kind: Set(self.kind.clone()),
            object_refs: Set(self.object_refs.clone()),
            space_id: Set(self.space_id),
            record_id: Set(self.record_id),
            outermost_id: Set(self.outermost_id),
            agent_id: Set(self.agent_id),
            fields: Set(self.fields.clone()),
            created_at: Set(now.fixed_offset()),
        }
    }
}

fn compact_ref(record: &RecordRef) -> NotificationObject {
    NotificationObject {
        kind: record.kind.clone(),
        id: record.id,
    }
}
