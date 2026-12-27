use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_core::{EventWake, Hint, LiveBus, LiveBusCapabilities, LiveMessage, Paces, Presence};
use lorebay_database::Database;
use sea_orm::DatabaseTransaction;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::harness::WAIT;

#[tokio::test]
async fn run_wakes_live_bus_after_local_mark() {
    let local = EventWake::default();
    let (wake, mut messages) = with_observed_bus(local.clone(), WakeResult::Delivered);

    while_running(&local, async || {
        wake.mark();
        wake.woken().await;
        let message = timeout(WAIT, messages.recv())
            .await
            .expect("a recent append that wakes local consumers also reaches the bus");
        assert_eq!(
            message,
            Some(LiveMessage::Wake),
            "the append mark and bus configuration are shared with the running clone"
        );
    })
    .await;
}

#[tokio::test]
async fn run_keeps_waking_local_consumers_when_live_bus_fails() {
    let (wake, mut messages) = with_observed_bus(EventWake::default(), WakeResult::Failed);

    while_running(&wake, async || {
        for _ in 0..2 {
            wake.mark();
            let (_, message) = tokio::join!(wake.woken(), messages.recv());
            assert_eq!(
                message,
                Some(LiveMessage::Wake),
                "a failed bus attempt leaves the local wake loop running"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn wake_local_delivers_received_wake_without_broadcasting_again() {
    let (wake, mut messages) = with_observed_bus(EventWake::default(), WakeResult::Delivered);

    while_running(&wake, async || {
        tokio::join!(wake.woken(), async { wake.wake_local() });
        assert!(
            timeout(
                Paces::default().event_wake_window + Paces::default().event_wake,
                messages.recv()
            )
            .await
            .is_err(),
            "a wake from another process must not echo onto the bus"
        );
    })
    .await;
}

#[tokio::test]
async fn run_stops_when_live_bus_wake_is_pending() {
    let (wake, mut messages) = with_observed_bus(EventWake::default(), WakeResult::Pending);

    while_running(&wake, async || {
        wake.mark();
        let (_, message) = tokio::join!(wake.woken(), messages.recv());
        assert_eq!(
            message,
            Some(LiveMessage::Wake),
            "shutdown interrupts an in-flight bus wake after waking local consumers"
        );
    })
    .await;
}

struct ObservedBus {
    messages: UnboundedSender<LiveMessage>,
    outcome: WakeResult,
}

#[derive(Clone, Copy)]
enum WakeResult {
    Delivered,
    Failed,
    Pending,
}

impl LiveBus for ObservedBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities::builder().multi_replica(true).build()
    }

    fn publish<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        unexpected_call()
    }

    fn drain<'a>(&'a self, _database: &'a Database, _age: Duration) -> BoxFuture<'a, Result<()>> {
        unexpected_call()
    }

    fn announce(&self, _presence: Presence) -> BoxFuture<'_, Result<()>> {
        unexpected_call()
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        async {
            self.messages.send(LiveMessage::Wake)?;
            match self.outcome {
                WakeResult::Delivered => Ok(()),
                WakeResult::Failed => Err(anyhow!("live bus unavailable")),
                WakeResult::Pending => pending().await,
            }
        }
        .boxed()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        unexpected_call()
    }
}

fn unexpected_call<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(anyhow!("only log wakes are supported"))).boxed()
}

async fn while_running(wake: &EventWake, observe: impl AsyncFnOnce()) {
    let (stop, stopped) = oneshot::channel();
    let completed = timeout(2 * WAIT, async {
        tokio::join!(wake.run(async { stopped.await.unwrap() }), async {
            observe().await;
            stop.send(()).unwrap();
        });
    })
    .await;
    assert!(
        completed.is_ok(),
        "the event wake delivers notifications and stops on request"
    );
}

fn with_observed_bus(
    wake: EventWake,
    outcome: WakeResult,
) -> (EventWake, UnboundedReceiver<LiveMessage>) {
    let (messages, receiver) = unbounded_channel();
    (
        wake.with_bus(Arc::new(ObservedBus { messages, outcome })),
        receiver,
    )
}
