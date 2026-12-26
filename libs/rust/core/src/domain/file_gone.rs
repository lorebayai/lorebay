use chrono::{DateTime, FixedOffset, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Message, TimeStyle, Value, message, stored_unknown};
use lorebay_storage::{ErasureCause, Scope, Tombstone};
use serde_json::{Map, Value as JsonValue};
use uuid::Uuid;

use crate::messages;

pub(crate) const FILE_GONE_DELETED: &str = "file_gone.deleted";
pub(crate) const FILE_GONE_ERASED: &str = "file_gone.erased";
pub(crate) const FILE_GONE_REMOVED: &str = "file_gone.removed";

pub(super) fn gone_code(cause: ErasureCause) -> &'static str {
    match cause {
        ErasureCause::Deletion => FILE_GONE_DELETED,
        ErasureCause::Erasure => FILE_GONE_ERASED,
        ErasureCause::Removal => FILE_GONE_REMOVED,
    }
}

pub(super) fn pick_tombstone<'a>(
    scopes: &[Scope],
    tombstones: &'a [Tombstone],
) -> Option<&'a Tombstone> {
    scopes.iter().find_map(|scope| {
        tombstones
            .iter()
            .filter(|tombstone| tombstone.scope == *scope)
            .min_by_key(|tombstone| tombstone_rank(tombstone))
    })
}

pub(super) fn tombstone_rank(tombstone: &Tombstone) -> (u8, DateTime<FixedOffset>, Uuid) {
    let cause = match tombstone.cause {
        ErasureCause::Deletion => 0,
        ErasureCause::Erasure => 1,
        ErasureCause::Removal => 2,
    };
    (cause, tombstone.created_at, tombstone.id)
}

pub(super) fn erased_values(erased_at: Option<DateTime<FixedOffset>>) -> Map<String, JsonValue> {
    let mut values = Map::new();
    if let Some(at) = erased_at {
        values.insert(
            "at".to_owned(),
            JsonValue::String(ApiTime(at.to_utc()).wire_value()),
        );
    }
    values
}

pub(super) fn gone_line(code: &str, values: &Map<String, JsonValue>) -> Message {
    match code {
        FILE_GONE_ERASED => message!(messages, "file-gone-erased"),
        FILE_GONE_REMOVED => message!(messages, "file-gone-removed"),
        FILE_GONE_DELETED => deleted_line(code, values),
        _ => stored_unknown(code),
    }
}

fn deleted_line(code: &str, values: &Map<String, JsonValue>) -> Message {
    let at = match values.get("at") {
        None => None,
        Some(JsonValue::String(text)) => match DateTime::parse_from_rfc3339(text) {
            Ok(at) => Some(at.with_timezone(&Utc)),
            Err(_) => return stored_unknown(code),
        },
        Some(_) => return stored_unknown(code),
    };
    let by = match values.get("by") {
        None => None,
        Some(JsonValue::String(text)) => Some(text.clone()),
        Some(_) => return stored_unknown(code),
    };
    match (at, by) {
        (Some(at), Some(by)) => message!(
            messages,
            "file-gone-deleted-by",
            by = Value::Text(by),
            at = Value::Time {
                at,
                zone: None,
                style: TimeStyle::Date,
            },
        ),
        (Some(_), None) | (None, None) => message!(messages, "file-gone-deleted"),
        (None, Some(_)) => stored_unknown(code),
    }
}
