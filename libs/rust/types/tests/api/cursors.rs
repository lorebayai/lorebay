use std::time::{Duration, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_types::{
    CursorBinding, CursorError, KeysetPosition, SortKey, decode_keyset_cursor, encode_keyset_cursor,
};
use uuid::Uuid;

const BINDING_DIGEST: &str = "d7fefbf4eb31821605d57275ff6b6aacfef8b90da6c236f810de662a9b9e2be3";

#[test]
fn keyset_cursor_round_trips_position() {
    let binding = CursorBinding::builder()
        .list("tasks")
        .caller("account:1")
        .version(1_u16)
        .build();
    let time_offset = Duration::from_micros(1_764_000_000_123_456);
    for (sort_key, wire_key) in [
        (SortKey::Integer(-7), "i-7"),
        (
            SortKey::Text("line one\nline: two · ünïcode".to_owned()),
            "sline one\nline: two · ünïcode",
        ),
        (SortKey::Text(String::new()), "s"),
        (SortKey::Time(UNIX_EPOCH + time_offset), "t1764000000123456"),
        (
            SortKey::Time(UNIX_EPOCH - time_offset),
            "t-1764000000123456",
        ),
    ] {
        let id = Uuid::now_v7();
        let position = KeysetPosition::builder().sort_key(sort_key).id(id).build();
        let cursor = encode_keyset_cursor(&binding, &position);
        assert!(
            cursor
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "cursors travel in query strings"
        );
        assert_eq!(
            cursor,
            URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\n{id}\n{wire_key}")),
            "saved cursors keep their wire format"
        );
        assert_eq!(decode_keyset_cursor(&binding, &cursor), Ok(position));
    }
}

#[test]
fn keyset_cursor_refuses_other_list_caller_or_version() {
    let binding = CursorBinding::builder()
        .list("tasks")
        .caller("account:1")
        .version(1_u16)
        .build();
    let position = KeysetPosition::builder()
        .sort_key(SortKey::Integer(-7))
        .id(Uuid::now_v7())
        .build();
    let cursor = encode_keyset_cursor(&binding, &position);
    for (list, caller, version) in [
        ("requests", "account:1", 1_u16),
        ("tasks", "account:2", 1_u16),
        ("tasks", "account:1", 2_u16),
    ] {
        let binding = CursorBinding::builder()
            .list(list)
            .caller(caller)
            .version(version)
            .build();
        assert_eq!(
            decode_keyset_cursor(&binding, &cursor),
            Err(CursorError::OtherBinding)
        );
    }
}

#[test]
fn keyset_cursor_refuses_malformed_input() {
    let binding = CursorBinding::builder()
        .list("tasks")
        .caller("account:1")
        .version(1_u16)
        .build();
    let id = "01985ab8-bd80-7d7a-8be3-9eb3d432a68b";
    for cursor in [
        "%%%".to_owned(),
        URL_SAFE_NO_PAD.encode(b"\xff"),
        URL_SAFE_NO_PAD.encode(b"1\nabc"),
        URL_SAFE_NO_PAD.encode(format!("x\n{BINDING_DIGEST}\n{id}\ni-7")),
        URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\ninvalid\ni-7")),
        URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\n{id}\n")),
        URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\n{id}\nx-7")),
        URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\n{id}\ni1.5")),
        URL_SAFE_NO_PAD.encode(format!("1\n{BINDING_DIGEST}\n{id}\nt1.5")),
        URL_SAFE_NO_PAD.encode(format!(
            "1\n{BINDING_DIGEST}\n{id}\nt170141183460469231731687303715884105727"
        )),
    ] {
        assert_eq!(
            decode_keyset_cursor(&binding, &cursor),
            Err(CursorError::Malformed)
        );
    }
}
