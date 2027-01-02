use chrono::{DateTime, FixedOffset, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Message, TimeStyle, Value, message, stored_unknown};
use lorebay_storage::{ErasureCause, Scope, Tombstone};
use serde_json::{Map, Value as JsonValue};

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
            .min_by_key(|tombstone| tombstone_rank(tombstone.cause))
    })
}

pub(super) fn tombstone_rank(cause: ErasureCause) -> u8 {
    match cause {
        ErasureCause::Deletion => 0,
        ErasureCause::Erasure => 1,
        ErasureCause::Removal => 2,
    }
}

macro_rules! actor_line {
    ($code:expr, $values:expr, $plain:literal, $at:literal, $by:literal, $version:literal, $version_at:literal, $version_by:literal) => {{
        let (Ok(version), Ok(at), Ok(by)) =
            (parse_version($values), parse_at($values), parse_by($values))
        else {
            return stored_unknown($code);
        };
        match (version, at, by) {
            (Some(version), Some(at), Some(by)) => message!(
                messages,
                $version_by,
                version = Value::Text(version.to_string()),
                by = Value::Text(by),
                at = date_value(at),
            ),
            (None, Some(at), Some(by)) => {
                message!(messages, $by, by = Value::Text(by), at = date_value(at))
            }
            (Some(version), Some(at), None) => message!(
                messages,
                $version_at,
                version = Value::Text(version.to_string()),
                at = date_value(at),
            ),
            (None, Some(at), None) => message!(messages, $at, at = date_value(at)),
            (Some(version), None, None) => message!(
                messages,
                $version,
                version = Value::Text(version.to_string()),
            ),
            (None, None, None) => message!(messages, $plain),
            (_, None, Some(_)) => stored_unknown($code),
        }
    }};
}

pub(super) fn erased_values(
    version: Option<u64>,
    erased_at: Option<DateTime<FixedOffset>>,
) -> Map<String, JsonValue> {
    erased_values_with_by(version, erased_at, None)
}

pub(super) fn erased_values_with_by(
    version: Option<u64>,
    erased_at: Option<DateTime<FixedOffset>>,
    by: Option<&str>,
) -> Map<String, JsonValue> {
    let mut values = Map::new();
    if let Some(version) = version.filter(|number| *number > 0) {
        values.insert("version".to_owned(), JsonValue::Number(version.into()));
    }
    if let Some(at) = erased_at {
        values.insert(
            "at".to_owned(),
            JsonValue::String(ApiTime(at.to_utc()).wire_value()),
        );
    }
    if let Some(by) = by.filter(|name| !name.is_empty()) {
        values.insert("by".to_owned(), JsonValue::String(by.to_owned()));
    }
    values
}

pub(super) fn gone_line(code: &str, values: &Map<String, JsonValue>) -> Message {
    match code {
        FILE_GONE_ERASED => erased_line(code, values),
        FILE_GONE_REMOVED => actor_line!(
            code,
            values,
            "file-gone-removed",
            "file-gone-removed-at",
            "file-gone-removed-by",
            "file-gone-removed-version",
            "file-gone-removed-version-at",
            "file-gone-removed-version-by"
        ),
        FILE_GONE_DELETED => deleted_line(code, values),
        _ => stored_unknown(code),
    }
}

fn erased_line(code: &str, values: &Map<String, JsonValue>) -> Message {
    let (Ok(version), Ok(at)) = (parse_version(values), parse_at(values)) else {
        return stored_unknown(code);
    };
    match (version, at) {
        (Some(version), Some(at)) => message!(
            messages,
            "file-gone-erased-version-at",
            version = Value::Text(version.to_string()),
            at = date_value(at),
        ),
        (None, Some(at)) => message!(messages, "file-gone-erased-at", at = date_value(at)),
        (Some(version), None) => message!(
            messages,
            "file-gone-erased-version",
            version = Value::Text(version.to_string()),
        ),
        (None, None) => message!(messages, "file-gone-erased"),
    }
}

fn parse_version(values: &Map<String, JsonValue>) -> Result<Option<u64>, ()> {
    match values.get("version") {
        None => Ok(None),
        Some(JsonValue::Number(number)) => number.as_u64().filter(|v| *v > 0).map(Some).ok_or(()),
        Some(_) => Err(()),
    }
}

fn parse_at(values: &Map<String, JsonValue>) -> Result<Option<DateTime<Utc>>, ()> {
    match values.get("at") {
        None => Ok(None),
        Some(JsonValue::String(text)) => DateTime::parse_from_rfc3339(text)
            .map(|at| Some(at.with_timezone(&Utc)))
            .map_err(|_| ()),
        Some(_) => Err(()),
    }
}

fn deleted_line(code: &str, values: &Map<String, JsonValue>) -> Message {
    let (Ok(version), Ok(at), Ok(by), Ok(reason)) = (
        parse_version(values),
        parse_at(values),
        parse_by(values),
        parse_text_field(values, "reason"),
    ) else {
        return stored_unknown(code);
    };
    match (version, at, by, reason) {
        (Some(version), Some(at), Some(by), Some(reason)) => message!(
            messages,
            "file-gone-deleted-version-by-reason",
            version = Value::Text(version.to_string()),
            by = Value::Text(by),
            at = date_value(at),
            reason = Value::Text(reason),
        ),
        (None, Some(at), Some(by), Some(reason)) => message!(
            messages,
            "file-gone-deleted-by-reason",
            by = Value::Text(by),
            at = date_value(at),
            reason = Value::Text(reason),
        ),
        (Some(version), Some(at), None, Some(reason)) => message!(
            messages,
            "file-gone-deleted-version-at-reason",
            version = Value::Text(version.to_string()),
            at = date_value(at),
            reason = Value::Text(reason),
        ),
        (None, Some(at), None, Some(reason)) => message!(
            messages,
            "file-gone-deleted-at-reason",
            at = date_value(at),
            reason = Value::Text(reason),
        ),
        (Some(version), None, None, Some(reason)) => message!(
            messages,
            "file-gone-deleted-version-reason",
            version = Value::Text(version.to_string()),
            reason = Value::Text(reason),
        ),
        (None, None, None, Some(reason)) => message!(
            messages,
            "file-gone-deleted-reason",
            reason = Value::Text(reason),
        ),
        (_, None, Some(_), _) => stored_unknown(code),
        _ => actor_line!(
            code,
            values,
            "file-gone-deleted",
            "file-gone-deleted-at",
            "file-gone-deleted-by",
            "file-gone-deleted-version",
            "file-gone-deleted-version-at",
            "file-gone-deleted-version-by"
        ),
    }
}

fn parse_by(values: &Map<String, JsonValue>) -> Result<Option<String>, ()> {
    parse_text_field(values, "by")
}

fn parse_text_field(values: &Map<String, JsonValue>, key: &str) -> Result<Option<String>, ()> {
    match values.get(key) {
        None => Ok(None),
        Some(JsonValue::String(text)) => Ok((!text.is_empty()).then(|| text.clone())),
        Some(_) => Err(()),
    }
}

fn date_value(at: DateTime<Utc>) -> Value {
    Value::Time {
        at,
        zone: None,
        style: TimeStyle::Date,
    }
}
