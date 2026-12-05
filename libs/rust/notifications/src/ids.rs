use aws_lc_rs::digest::{Context, SHA256};
use lorebay_core::Event;
use uuid::Uuid;

/// Derived from the event, recipient and type, so a replay or rebuild names the same update.
pub fn update_id(event: &Event, recipient: Uuid, type_key: &str) -> Uuid {
    let mut digest = Context::new(&SHA256);
    digest.update(event.id.as_bytes());
    digest.update(recipient.as_bytes());
    digest.update(type_key.as_bytes());
    let digest = digest.finish();
    let hash = digest.as_ref();

    let mut bytes = [0; 16];
    let timestamp = event.occurred_at.timestamp_millis().to_be_bytes();
    bytes[..6].copy_from_slice(&timestamp[2..]);

    // Keep the first 74 hash bits in order around the UUIDv8 version and variant bits.
    bytes[6] = 0x80 | (hash[0] >> 4);
    bytes[7] = (hash[0] << 4) | (hash[1] >> 4);
    bytes[8] = 0x80 | ((hash[1] & 0x0f) << 2) | (hash[2] >> 6);
    for (byte, pair) in bytes[9..].iter_mut().zip(hash[2..10].windows(2)) {
        *byte = (pair[0] << 2) | (pair[1] >> 6);
    }
    Uuid::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use lorebay_core::Event;
    use uuid::uuid;

    use super::update_id;

    #[test]
    fn update_id_packs_event_time_and_digest_bits() {
        let event_id = uuid!("019afab0-c42b-7c61-8fea-be95c8611792");
        let recipient = uuid!("019afaa3-bef2-7f97-951d-4c2982af16b5");
        let type_key = "account.password_changed";
        let millis = 1_765_145_170_897;
        let cases = [
            (
                event_id,
                recipient,
                type_key,
                millis,
                uuid!("019afad9-d3d1-8f87-a27c-dcb315146c19"),
            ),
            (
                event_id,
                uuid!("019afaa3-bef2-76b0-a308-868ee7aec90a"),
                type_key,
                millis,
                uuid!("019afad9-d3d1-8f7e-b61d-63e143b408a2"),
            ),
            (
                event_id,
                recipient,
                "account.email_changed",
                millis,
                uuid!("019afad9-d3d1-8090-bcf5-8b9b90385cef"),
            ),
            (
                uuid!("019afab0-c42b-784e-b95f-f301aa644c07"),
                recipient,
                type_key,
                millis,
                uuid!("019afad9-d3d1-87a9-a849-fa030b9df90c"),
            ),
            (
                event_id,
                recipient,
                type_key,
                millis + 257,
                uuid!("019afad9-d4d2-8f87-a27c-dcb315146c19"),
            ),
        ];
        for (id, recipient, key, time, expected) in cases {
            let event = Event::builder()
                .id(id)
                .kind("account.password_changed")
                .schema_version(1_i16)
                .operation("ChangePassword")
                .occurred_at(DateTime::from_timestamp_millis(time).unwrap())
                .build();
            assert_eq!(update_id(&event, recipient, key), expected);
        }
    }
}
