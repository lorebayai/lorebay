use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::sha256_hex;

/// Encodes a cursor bound to its version and scope.
pub fn encode_cursor(version: &str, scope_id: &str, value: &str) -> String {
    URL_SAFE_NO_PAD.encode(format!("{version}\n{}\n{value}", sha256_hex(scope_id)))
}

/// Returns a nonempty cursor payload for the requested version and scope.
pub fn decode_cursor(version: &str, scope_id: &str, cursor: &str) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(cursor).ok()?;
    let decoded = String::from_utf8(bytes).ok()?;
    let mut parts = decoded.splitn(3, '\n');
    if parts.next() != Some(version) || parts.next() != Some(sha256_hex(scope_id).as_str()) {
        return None;
    }
    parts
        .next()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// A list's sort value, with timestamps encoded at microsecond precision.
#[derive(Clone, Debug, PartialEq)]
pub enum SortKey {
    Integer(i64),
    Text(String),
    Time(SystemTime),
}

/// A position in a list, with the row ID breaking ties between sort keys.
#[derive(TypedBuilder, Clone, Debug, PartialEq)]
#[builder(field_defaults(setter(into)))]
pub struct KeysetPosition {
    pub sort_key: SortKey,
    pub id: Uuid,
}

/// The list, caller, and format version for which a cursor can be read.
#[derive(TypedBuilder, Clone, Debug)]
#[builder(field_defaults(setter(into)))]
pub struct CursorBinding {
    pub list: String,
    pub caller: String,
    pub version: u16,
}

/// Why a keyset cursor could not be read.
#[derive(Debug, Error, PartialEq)]
pub enum CursorError {
    #[error("malformed keyset cursor")]
    Malformed,
    #[error("keyset cursor belongs to a different list, caller, or version")]
    OtherBinding,
}

// TODO(#349): list routes adopt this codec, and `encode_cursor`/`decode_cursor` go.
/// Encodes a keyset position for the given list, caller, and version.
pub fn encode_keyset_cursor(binding: &CursorBinding, position: &KeysetPosition) -> String {
    let version = binding.version;
    let digest = binding_digest(binding);
    let id = position.id;
    let key = match &position.sort_key {
        SortKey::Integer(value) => format!("i{value}"),
        SortKey::Text(value) => format!("s{value}"),
        SortKey::Time(value) => format!("t{}", signed_micros(*value)),
    };
    URL_SAFE_NO_PAD.encode(format!("{version}\n{digest}\n{id}\n{key}"))
}

/// Decodes a keyset position only for the expected list, caller, and version.
pub fn decode_keyset_cursor(
    binding: &CursorBinding,
    cursor: &str,
) -> Result<KeysetPosition, CursorError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| CursorError::Malformed)?;
    let decoded = str::from_utf8(&bytes).map_err(|_| CursorError::Malformed)?;
    let mut parts = decoded.splitn(4, '\n');
    let (Some(version), Some(digest), Some(id), Some(key)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(CursorError::Malformed);
    };
    let version = version.parse::<u16>().map_err(|_| CursorError::Malformed)?;
    let id = Uuid::parse_str(id).map_err(|_| CursorError::Malformed)?;
    let sort_key = parse_sort_key(key).ok_or(CursorError::Malformed)?;
    if version != binding.version || digest != binding_digest(binding) {
        return Err(CursorError::OtherBinding);
    }
    Ok(KeysetPosition { sort_key, id })
}

const MICROS_PER_SECOND: u32 = 1_000_000;

fn binding_digest(binding: &CursorBinding) -> String {
    let CursorBinding { list, caller, .. } = binding;
    sha256_hex(&format!("{}:{}{}", list.len(), list, caller))
}

fn parse_sort_key(key: &str) -> Option<SortKey> {
    let (tag, value) = key.split_at_checked(1)?;
    match tag {
        "i" => value.parse().ok().map(SortKey::Integer),
        "s" => Some(SortKey::Text(value.to_owned())),
        "t" => time_from_micros(value.parse().ok()?).map(SortKey::Time),
        _ => None,
    }
}

fn signed_micros(time: SystemTime) -> i128 {
    let (duration, sign) = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration, 1),
        Err(error) => (error.duration(), -1),
    };
    sign * (i128::from(duration.as_secs()) * i128::from(MICROS_PER_SECOND)
        + i128::from(duration.subsec_micros()))
}

fn time_from_micros(micros: i128) -> Option<SystemTime> {
    let magnitude = micros.unsigned_abs();
    let seconds = u64::try_from(magnitude / u128::from(MICROS_PER_SECOND)).ok()?;
    let subsecond_micros = u64::try_from(magnitude % u128::from(MICROS_PER_SECOND)).ok()?;
    let duration = Duration::from_secs(seconds) + Duration::from_micros(subsecond_micros);
    if micros < 0 {
        UNIX_EPOCH.checked_sub(duration)
    } else {
        UNIX_EPOCH.checked_add(duration)
    }
}
