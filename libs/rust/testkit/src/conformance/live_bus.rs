/// Expands to `mod live_bus_conformance`, the scenarios every live bus passes.
/// `$make` is an `async fn() -> anyhow::Result<([(Arc<dyn LiveBus>, Database); 2], _)>`: two
/// processes' buses and database pools on one database migrated for the live outbox, one shared
/// bus unless it offers `multi_replica`, and a value that keeps their backend for the scenario.
#[macro_export]
macro_rules! conformance_live_bus {
    ($make:ident) => {
        mod live_bus_conformance {
            use ::std::io::{Error as IoError, ErrorKind};
            use ::std::slice;
            use ::std::sync::Arc;
            use ::std::time::Duration;

            use ::anyhow::{Context as _, Result, bail};
            use ::futures_util::future::join;
            use ::futures_util::stream::BoxStream;
            use ::futures_util::{FutureExt as _, StreamExt as _};
            use ::lorebay_core::{Hint, LiveBus, LiveMessage, Presence, Scope};
            use ::lorebay_database::{Database, WriteError};
            use ::tokio::time::timeout;
            use ::uuid::Uuid;

            use super::$make;

            const WAIT: Duration = Duration::from_secs(30);

            #[::tokio::test]
            async fn drain_delivers_committed_hint_to_every_process() -> Result<()> {
                let ([(writer, database), (peer, _)], _backend) = $make().await?;
                assert_eq!(
                    writer.capabilities().multi_replica,
                    !Arc::ptr_eq(&writer, &peer),
                    "the set runs two processes exactly where the bus offers multi_replica"
                );
                let mut local = writer.subscribe().await?;
                writer.wake().await?;
                assert_eq!(
                    next(&mut local).await?,
                    LiveMessage::Wake,
                    "the writer's subscription is live"
                );
                let mut remote = peer.subscribe().await?;
                peer.wake().await?;
                assert_eq!(
                    next(&mut remote).await?,
                    LiveMessage::Wake,
                    "the peer's subscription is live"
                );

                let target = hint(
                    Scope::Tenant {
                        tenant_id: Uuid::now_v7(),
                    },
                    "task",
                );
                commit(&database, &*writer, slice::from_ref(&target)).await?;
                timeout(WAIT, writer.drain(&database, Duration::ZERO)).await??;
                peer.wake().await?;

                let hinted = LiveMessage::Hints(vec![target]);
                assert_eq!(
                    next(&mut remote).await?,
                    hinted,
                    "a drained hint reaches the other process"
                );
                assert_eq!(next(&mut remote).await?, LiveMessage::Wake);
                assert_eq!(next(&mut local).await?, LiveMessage::Wake);
                assert_eq!(
                    next(&mut local).await?,
                    hinted,
                    "a drained hint reaches its own process"
                );
                assert_eq!(next(&mut local).await?, LiveMessage::Wake);
                let presence = Presence::builder()
                    .stream_id(Uuid::now_v7())
                    .person_id(Uuid::now_v7())
                    .live_view(Uuid::now_v7())
                    .build();
                writer.announce(presence.clone()).await?;
                assert_eq!(
                    next(&mut remote).await?,
                    LiveMessage::Presence(presence),
                    "a presence reaches the other process without the outbox"
                );
                Ok(())
            }

            #[::tokio::test]
            async fn drain_delivers_only_committed_hints() -> Result<()> {
                let ([(writer, database), (peer, _)], _backend) = $make().await?;
                let mut stream = peer.subscribe().await?;
                peer.wake().await?;
                assert_eq!(
                    next(&mut stream).await?,
                    LiveMessage::Wake,
                    "the subscription is live"
                );
                let tenant_id = Uuid::now_v7();
                let discarded = [hint(Scope::Tenant { tenant_id }, "file")];

                let rollback = database
                    .write(async |transaction| {
                        writer
                            .publish(transaction, &discarded)
                            .await
                            .map_err(IoError::other)?;
                        assert!(
                            stream.next().now_or_never().is_none(),
                            "a publisher's open transaction sends no hint"
                        );
                        Err::<(), _>(IoError::new(
                            ErrorKind::Interrupted,
                            "the publisher rolls back",
                        ))
                    })
                    .await;
                let wildcard = commit(&database, &*writer, &[hint(Scope::All, "file")]).await;
                let target = hint(Scope::Tenant { tenant_id }, "task");
                commit(&database, &*writer, slice::from_ref(&target)).await?;
                timeout(WAIT, writer.drain(&database, Duration::from_hours(1))).await??;
                writer.wake().await?;
                timeout(WAIT, writer.drain(&database, Duration::ZERO)).await??;
                writer.wake().await?;

                let Err(WriteError::Operation(rolled_back)) = rollback else {
                    bail!("the publisher reaches its own rollback");
                };
                assert_eq!(
                    rolled_back.kind(),
                    ErrorKind::Interrupted,
                    "the publisher's own rollback ends the write, not a failed publish"
                );
                assert!(
                    wildcard.is_err(),
                    "only a resync kind may target every stream"
                );
                assert_eq!(
                    next(&mut stream).await?,
                    LiveMessage::Wake,
                    "a drain leaves rows younger than its age"
                );
                assert_eq!(
                    next(&mut stream).await?,
                    LiveMessage::Hints(vec![target]),
                    "drain delivers the committed hint alone"
                );
                assert_eq!(
                    next(&mut stream).await?,
                    LiveMessage::Wake,
                    "the rolled-back transaction sent no hint"
                );
                Ok(())
            }

            #[::tokio::test]
            async fn drain_hands_off_hint_once_when_two_processes_drain() -> Result<()> {
                let ([(writer, database), (peer, peer_database)], _backend) = $make().await?;
                let mut local = writer.subscribe().await?;
                writer.wake().await?;
                assert_eq!(
                    next(&mut local).await?,
                    LiveMessage::Wake,
                    "the writer's subscription is live"
                );
                let mut remote = peer.subscribe().await?;
                peer.wake().await?;
                assert_eq!(
                    next(&mut remote).await?,
                    LiveMessage::Wake,
                    "the peer's subscription is live"
                );
                assert_eq!(next(&mut local).await?, LiveMessage::Wake);
                let target = hint(
                    Scope::Tenant {
                        tenant_id: Uuid::now_v7(),
                    },
                    "task",
                );
                commit(&database, &*writer, slice::from_ref(&target)).await?;

                let (left, right) = timeout(
                    WAIT,
                    join(
                        writer.drain(&database, Duration::ZERO),
                        peer.drain(&peer_database, Duration::ZERO),
                    ),
                )
                .await?;
                left?;
                right?;
                writer.wake().await?;

                for stream in [&mut local, &mut remote] {
                    assert_eq!(
                        next(stream).await?,
                        LiveMessage::Hints(vec![target.clone()])
                    );
                    assert_eq!(
                        next(stream).await?,
                        LiveMessage::Wake,
                        "two drains hand a hint off once"
                    );
                }
                Ok(())
            }

            async fn commit(database: &Database, bus: &dyn LiveBus, hints: &[Hint]) -> Result<()> {
                database
                    .write(async |transaction| {
                        bus.publish(transaction, hints)
                            .await
                            .map_err(IoError::other)
                    })
                    .await?;
                Ok(())
            }

            fn hint(scope: Scope, kind: &str) -> Hint {
                Hint::builder()
                    .scope(scope)
                    .kinds([kind.to_owned()])
                    .build()
            }

            async fn next(stream: &mut BoxStream<'static, LiveMessage>) -> Result<LiveMessage> {
                timeout(WAIT, stream.next())
                    .await?
                    .context("the live subscription closed before the next message")
            }
        }
    };
}
