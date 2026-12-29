use std::fmt::{self, Debug, Formatter};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, DbErr, DeriveActiveEnum, EntityTrait, EnumIter,
    PaginatorTrait, QueryFilter, Set,
};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::notification_delivery::{ActiveModel, Column, Entity, Model};
use crate::repository::notification_delivery::DeliveryRows;
use crate::{EmailClass, EmailSettings, NotificationClass};

/// The crate's digest email type key.
pub const DIGEST_TYPE_KEY: &str = "notifications.digest";
// Stored on each row, and a claim takes the lower lane first.
pub const PRIORITY_LANE: i16 = 0;
/// The crate's relay copy email type key.
pub const RELAY_COPY_TYPE_KEY: &str = "notifications.relay_copy";
pub const STANDARD_LANE: i16 = 1;

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub enum DeliveryState {
    #[sea_orm(string_value = "failed")]
    Failed,
    #[sea_orm(string_value = "pending")]
    Pending,
    #[sea_orm(string_value = "sent")]
    Sent,
    #[sea_orm(string_value = "skipped")]
    Skipped,
}

/// A durable email obligation for one account or addressed record.
#[derive(Clone, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeliveryIntent {
    pub id: Uuid,
    pub source_key: String,
    pub purpose: String,
    pub recipient_kind: String,
    pub recipient_id: Uuid,
    pub address: Option<String>,
    pub type_key: String,
    pub class: EmailClass,
    pub lane: i16,
    pub state: DeliveryState,
    pub attempts: i32,
    pub next_attempt_at: DateTime<Utc>,
    pub provider_message: Option<String>,
    pub reason: Option<String>,
    pub provider_status: Option<i16>,
}

impl Debug for DeliveryIntent {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeliveryIntent")
            .field("id", &self.id)
            .field("purpose", &self.purpose)
            .field("class", &self.class)
            .field("state", &self.state)
            .field("attempts", &self.attempts)
            .field("reason", &self.reason)
            .field("provider_status", &self.provider_status)
            .finish_non_exhaustive()
    }
}

/// Lists the intents for a trusted recipient ID, oldest first.
pub async fn list_deliveries(
    connection: &impl ConnectionTrait,
    recipient_id: Uuid,
) -> Result<Vec<DeliveryIntent>, DbErr> {
    DeliveryRows::new(connection)
        .list_for_recipient(recipient_id)
        .await?
        .into_iter()
        .map(DeliveryIntent::try_from)
        .collect()
}

/// Counts pending send records, including those claimed for a delivery attempt.
pub async fn count_waiting_sends(connection: &impl ConnectionTrait) -> Result<u64, DbErr> {
    Entity::find()
        .filter(Column::State.eq(DeliveryState::Pending.to_value()))
        .count(connection)
        .await
}

pub(crate) const ACCOUNT_RECIPIENT: &str = "account";
pub(crate) const RECORD_RECIPIENT: &str = "record";
pub(crate) const BATCHED_PURPOSE: &str = "batched";
pub(crate) const DIGEST_PURPOSE: &str = "digest";
pub(crate) const NOTICE_PURPOSE: &str = "notice";
pub(crate) const REMINDER_PURPOSE: &str = "reminder";
pub(crate) const RELAY_PURPOSE: &str = "relay_copy";
pub(crate) const REQUEST_PURPOSE: &str = "request";
// A digest or relay copy is deleted this long after its slot, so it can't be tried longer.
pub(crate) const SLOT_KEEP: TimeDelta = TimeDelta::days(7);

pub(crate) struct PendingIntent<'a> {
    pub(crate) recipient_id: Uuid,
    pub(crate) tenant_id: Option<Uuid>,
    pub(crate) person_id: Option<Uuid>,
    pub(crate) recipient_kind: &'a str,
    pub(crate) address: Option<&'a str>,
    pub(crate) type_key: &'a str,
    pub(crate) class: EmailClass,
    pub(crate) purpose: &'a str,
    pub(crate) due_at: DateTime<Utc>,
}

impl PendingIntent<'_> {
    pub(crate) fn for_event(
        &self,
        (event_id, event_kind, schema_version): (Uuid, &str, i16),
        fields: Value,
        emails: &EmailSettings,
        (now, records_kept): (DateTime<Utc>, Duration),
    ) -> ActiveModel {
        ActiveModel {
            event_id: Set(Some(event_id)),
            event_kind: Set(Some(event_kind.to_owned())),
            event_schema_version: Set(Some(schema_version)),
            fields: Set(fields),
            ..self.pending(
                event_key(event_id),
                None,
                (self.due_at + records_kept, emails.give_up_after()),
                now,
            )
        }
    }

    pub(crate) fn for_slot(
        &self,
        source_key: String,
        slot_at: DateTime<Utc>,
        emails: &EmailSettings,
        now: DateTime<Utc>,
    ) -> ActiveModel {
        self.pending(
            source_key,
            Some(slot_at),
            (slot_at + SLOT_KEEP, emails.slot_give_up_after()),
            now,
        )
    }

    fn pending(
        &self,
        source_key: String,
        slot_at: Option<DateTime<Utc>>,
        (kept_until, give_up_after): (DateTime<Utc>, TimeDelta),
        now: DateTime<Utc>,
    ) -> ActiveModel {
        let lane = match self.class {
            EmailClass::Security | EmailClass::Transactional => PRIORITY_LANE,
            EmailClass::Activity => STANDARD_LANE,
        };
        let due = self.due_at.fixed_offset();
        // A summary is due after its slot, and no email is tried past its deletion.
        let deadline = (self.due_at + give_up_after).min(kept_until);
        let now = now.fixed_offset();
        ActiveModel {
            id: Set(Uuid::now_v7()),
            source_key: Set(source_key),
            event_id: Set(None),
            event_kind: Set(None),
            event_schema_version: Set(None),
            slot_at: Set(slot_at.map(|slot| slot.fixed_offset())),
            purpose: Set(self.purpose.to_owned()),
            recipient_kind: Set(self.recipient_kind.to_owned()),
            recipient_id: Set(self.recipient_id),
            tenant_id: Set(self.tenant_id),
            person_id: Set(self.person_id),
            address: Set(self.address.map(str::to_owned)),
            type_key: Set(self.type_key.to_owned()),
            object_refs: Set(None),
            space_id: Set(None),
            record_id: Set(None),
            outermost_id: Set(None),
            agent_id: Set(None),
            batch_started_at: Set(None),
            digest_period_started_at: Set(None),
            digest_window_started_at: Set(None),
            fields: Set(json!({})),
            class: Set(self.class.to_value()),
            lane: Set(lane),
            due_at: Set(due),
            expires_at: Set(deadline.fixed_offset()),
            state: Set(DeliveryState::Pending.to_value()),
            attempts: Set(0),
            next_attempt_at: Set(due),
            provider_message: Set(None),
            reason: Set(None),
            provider_status: Set(None),
            kept_until: Set(kept_until.fixed_offset()),
            created_at: Set(now),
            updated_at: Set(now),
        }
    }
}

impl From<NotificationClass> for EmailClass {
    fn from(class: NotificationClass) -> Self {
        match class {
            NotificationClass::Activity { .. } => Self::Activity,
            NotificationClass::Security => Self::Security,
            NotificationClass::Transactional => Self::Transactional,
        }
    }
}

impl TryFrom<Model> for DeliveryIntent {
    type Error = DbErr;

    fn try_from(model: Model) -> Result<Self, DbErr> {
        Ok(Self {
            id: model.id,
            source_key: model.source_key,
            purpose: model.purpose,
            recipient_kind: model.recipient_kind,
            recipient_id: model.recipient_id,
            address: model.address,
            type_key: model.type_key,
            class: EmailClass::try_from_value(&model.class)?,
            lane: model.lane,
            state: DeliveryState::try_from_value(&model.state)?,
            attempts: model.attempts,
            next_attempt_at: model.next_attempt_at.to_utc(),
            provider_message: model.provider_message,
            reason: model.reason,
            provider_status: model.provider_status,
        })
    }
}

pub(crate) fn event_key(event_id: Uuid) -> String {
    format!("event:{event_id}")
}
