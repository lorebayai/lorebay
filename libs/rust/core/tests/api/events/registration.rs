use std::slice::from_ref;
use std::sync::Arc;

use chrono::Utc;
use lorebay_core::{ChangeConsumer, register_positions};

use super::harness::{
    KIND, Recorder, append, await_committed_events, event, on_both_backends, start, wait_effects,
};
use super::{applied, empty_log};

#[tokio::test(flavor = "multi_thread")]
async fn registration_shares_initial_positions_and_keeps_saved_positions() {
    on_both_backends(async |db| {
        let log = empty_log();
        let prior = event(KIND, Utc::now());
        append(&db.database, &log, from_ref(&prior)).await.unwrap();
        await_committed_events(db, &[prior.id]).await;
        let head = Arc::new(Recorder::new("first_head", 920));
        let peer = Arc::new(Recorder::new("peer_head", 921));
        let backfill = Arc::new(Recorder {
            backfill: true,
            ..Recorder::new("backfill", 922)
        });
        let duplicate = Arc::new(Recorder {
            backfill: true,
            ..Recorder::new(head.name, 920)
        });
        let write_only: Arc<dyn ChangeConsumer> = Arc::new(WriteOnly);
        register_positions(
            &db.database,
            &[head.clone(), backfill.clone(), peer.clone(), duplicate, write_only],
        )
        .await
        .unwrap();

        let fresh = event(KIND, Utc::now());
        append(&db.database, &log, from_ref(&fresh)).await.unwrap();
        await_committed_events(db, &[prior.id, fresh.id]).await;
        let former_write_only = Arc::new(Recorder {
            backfill: true,
            ..Recorder::new("write_only", 923)
        });
        let consumers = [
            (head, vec![fresh.id]),
            (peer, vec![fresh.id]),
            (backfill, vec![prior.id, fresh.id]),
            (former_write_only, vec![prior.id, fresh.id]),
        ];
        let registrations: Vec<Arc<dyn ChangeConsumer>> = consumers
            .iter()
            .map(|(consumer, _)| consumer.clone() as Arc<dyn ChangeConsumer>)
            .collect();
        register_positions(&db.database, &registrations).await.unwrap();

        for (consumer, expected) in consumers {
            let runner = start(db, consumer.clone()).await;
            let completed = wait_effects(db, consumer.observer, expected.len()).await;
            runner.stop().await;
            assert!(
                completed && applied(db, consumer.observer).await == expected,
                "registration honors shared start modes, preserves saved positions and leaves write-only handlers unregistered"
            );
        }
    })
    .await;
}

struct WriteOnly;
impl ChangeConsumer for WriteOnly {
    fn name(&self) -> &str {
        "write_only"
    }
}
