use std::slice::from_ref;
use std::sync::Arc;

use chrono::Utc;
use lorebay_core::{EventLog, EventWake, Position, read_events};
use tokio::sync::mpsc::unbounded_channel;
use uuid::Uuid;

use super::harness::{KIND, Recorder, append, await_committed_events, event, on_both_backends};

#[tokio::test(flavor = "multi_thread")]
async fn append_delivers_and_stores_ascending_unique_recipients() {
    on_both_backends(async |db| {
        let mut input = event(KIND, Utc::now());
        let first = Uuid::from_u128(10);
        let last = Uuid::from_u128(20);
        input.recipients = vec![last, first, last, first];
        let (deliveries, mut delivered) = unbounded_channel();
        let consumer = Arc::new(Recorder {
            deliveries: Some(deliveries),
            ..Recorder::new("recipient_order", 924)
        });
        let log = EventLog::new(vec![consumer], EventWake::default());
        append(&db.database, &log, from_ref(&input)).await.unwrap();
        await_committed_events(db, &[input.id]).await;
        let delivered = delivered.try_recv().unwrap();
        let stored = read_events(db.database.connection(), Position::START, 1)
            .await
            .unwrap();
        assert_eq!(
            delivered.recipients,
            [first, last],
            "an in-write consumer can advance through recipients with an ascending cursor"
        );
        assert!(
            stored == [delivered] && input.recipients == [last, first, last, first],
            "replay receives the same normalized event while the caller retains its original payload"
        );
    })
    .await;
}
