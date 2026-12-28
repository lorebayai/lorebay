use chrono::Utc;
use lorebay_core::{EventLog, EventWake};

use super::harness::{KIND, append, await_committed_events, event, on_both_backends};

#[tokio::test(flavor = "multi_thread")]
async fn append_keeps_order_of_more_events_than_one_statement_binds() {
    on_both_backends(async |db| {
        let events: Vec<_> = (0..2_500).map(|_| event(KIND, Utc::now())).collect();
        let log = EventLog::new(Vec::new(), EventWake::default());

        append(&db.database, &log, &events).await.unwrap();

        let ids: Vec<_> = events.iter().map(|event| event.id).collect();
        await_committed_events(db, &ids).await;
    })
    .await;
}
