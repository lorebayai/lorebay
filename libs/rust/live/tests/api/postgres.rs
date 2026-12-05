use std::pin::pin;
use std::slice;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::poll;
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{Hint, LiveBus, LiveMessage, Presence, Resync, Scope};
use lorebay_database::{Backend, Database, DatabaseOptions, WriteError};
use lorebay_live::PostgresLiveBus;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query, SelectStatement};
use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, RuntimeErr, Statement,
    TransactionTrait,
};
use tokio::runtime::Builder;
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{WAIT, backend, commit, message, test_database};

pub(super) struct PostgresCommitGate {
    gate: DatabaseTransaction,
    holder: i32,
}

impl PostgresCommitGate {
    pub(super) async fn hold(database: &Database) -> Result<Self> {
        let gate = database
            .connection()
            .begin_with_config(None, Some(AccessMode::ReadOnly))
            .await?;
        let hold = Query::select()
            .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(COMMIT_GATE))
            .to_owned();
        gate.execute(&hold).await?;
        let pid = Query::select()
            .expr(Func::cust(Alias::new("pg_backend_pid")))
            .to_owned();
        let holder = gate
            .query_one(&pid)
            .await?
            .context("the commit gate has a PostgreSQL backend")?
            .try_get_by_index(0)?;
        Ok(Self { gate, holder })
    }

    pub(super) async fn release(self) -> Result<()> {
        self.gate.rollback().await?;
        Ok(())
    }

    pub(super) async fn wait(&self, database: &Database) -> Result<()> {
        let blockers = Func::cust(Alias::new("pg_blocking_pids")).arg(Expr::col(Alias::new("pid")));
        let waiting = Query::select()
            .expr(Expr::val(1))
            .from(Alias::new("pg_stat_activity"))
            .and_where(
                Expr::from(
                    Func::cust(Alias::new("array_position"))
                        .arg(blockers)
                        .arg(self.holder),
                )
                .is_not_null(),
            )
            .limit(1)
            .to_owned();
        while database.connection().query_one(&waiting).await?.is_none() {
            sleep(POLL_DATABASE).await;
        }
        Ok(())
    }
}

pub(super) async fn hold_trigger(database: &Database) -> Result<()> {
    install_trigger(database, HOLD_DELETES).await
}

const COMMIT_GATE: i64 = 735104;
const POLL_DATABASE: Duration = Duration::from_millis(10);
const INDUCED_FAILURE: &str = "P2345";
const INDUCED_LOGIN_FAILURE: &str = "P2346";

const HOLD_DELETES: &str =
    "CREATE FUNCTION control_outbox_commit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(735104);
    RETURN NULL;
END;
$$";

const FAIL_FIRST_DELETE: &str =
    "CREATE FUNCTION control_outbox_commit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.kinds ? 'hold' OR OLD.kinds ? 'fail' THEN
        PERFORM pg_advisory_xact_lock(735104);
    END IF;
    IF OLD.kinds ? 'fail' AND nextval('live_failed_claims') = 1 THEN
        RAISE EXCEPTION 'fixture refused outbox commit' USING ERRCODE = 'P2345';
    END IF;
    RETURN NULL;
END;
$$";

#[tokio::test]
async fn drain_keeps_original_cutoff_across_claims() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let bus = db.bus();
    let mut stream = bus.subscribe().await?;
    let first = hint("task");
    let tail = hint("file");
    let late = hint("goal");
    commit(&db.database, &*bus, &vec![first.clone(); 500]).await?;
    commit(&db.database, &*bus, slice::from_ref(&tail)).await?;

    hold_trigger(&db.database).await?;
    let gate = PostgresCommitGate::hold(&db.database).await?;
    let mut drain = bus.drain(&db.database, Duration::ZERO);
    await_commit_barrier(&mut drain, &gate, &db.database).await?;
    commit(&db.database, &*bus, slice::from_ref(&late)).await?;
    gate.release().await?;
    timeout(WAIT, drain).await??;

    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![first]),
        "the first bounded claim merges only its 500 raw rows"
    );
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![tail]),
        "the drain stays open until the second claim publishes its eligible row"
    );
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "a row created during the first claim is outside the original cutoff"
    );
    timeout(WAIT, bus.drain(&db.database, Duration::ZERO)).await??;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![late]),
        "a subsequent drain publishes the newly eligible row"
    );
    Ok(())
}

#[tokio::test]
async fn drain_reports_deferred_commit_failure_to_coalesced_callers() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let bus = db.bus();
    let mut stream = bus.subscribe().await?;
    let held = hint("hold");
    let failed = hint("fail");
    install_trigger(&db.database, FAIL_FIRST_DELETE).await?;
    commit(&db.database, &*bus, slice::from_ref(&held)).await?;
    let gate = PostgresCommitGate::hold(&db.database).await?;
    let mut first = bus.drain(&db.database, Duration::ZERO);
    await_commit_barrier(&mut first, &gate, &db.database).await?;

    commit(&db.database, &*bus, slice::from_ref(&failed)).await?;
    let mut waiting = pin!(async {
        tokio::join!(
            bus.drain(&db.database, Duration::ZERO),
            bus.drain(&db.database, Duration::ZERO),
        )
    });
    tokio::select! {
        biased;
        _ = &mut waiting => bail!("the first commit still holds the paced claim"),
        () = async {} => {}
    }
    gate.release().await?;
    timeout(WAIT, first).await??;
    let (a, b) = timeout(WAIT, waiting).await?;
    assert_commit_failure(a)?;
    assert_commit_failure(b)?;

    bus.wake().await?;
    assert_eq!(message(&mut stream).await?, LiveMessage::Hints(vec![held]));
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "the failed drain cannot publish a notification or extend the first caller's fixed cutoff"
    );
    timeout(WAIT, bus.drain(&db.database, Duration::ZERO)).await??;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![failed]),
        "a later drain can hand off the row rolled back by the shared claim"
    );
    Ok(())
}

#[tokio::test]
async fn drain_delivers_committed_hint_to_independent_bus() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let writer = PostgresLiveBus::new(db.database.clone(), db.url.clone());
    let peer = PostgresLiveBus::new(db.database.clone(), db.url.clone());
    let mut local = writer.subscribe().await?;
    writer.wake().await?;
    assert_eq!(
        message(&mut local).await?,
        LiveMessage::Wake,
        "the writer's receiver is active before publication"
    );
    let mut remote = peer.subscribe().await?;
    peer.wake().await?;
    assert_eq!(
        message(&mut remote).await?,
        LiveMessage::Wake,
        "the peer's receiver is active before publication"
    );

    let target = hint("task");
    commit(&db.database, &writer, slice::from_ref(&target)).await?;
    timeout(WAIT, writer.drain(&db.database, Duration::ZERO)).await??;
    peer.wake().await?;
    assert_eq!(
        message(&mut remote).await?,
        LiveMessage::Hints(vec![target.clone()]),
        "committing the drain delivers a hint to the other bus before its own wake"
    );
    assert_eq!(message(&mut remote).await?, LiveMessage::Wake);
    assert_eq!(message(&mut local).await?, LiveMessage::Wake);
    assert_eq!(message(&mut local).await?, LiveMessage::Hints(vec![target]));
    assert_eq!(message(&mut local).await?, LiveMessage::Wake);

    let presence = Presence::builder()
        .stream_id(Uuid::now_v7())
        .person_id(Uuid::now_v7())
        .live_view(Uuid::now_v7())
        .build();
    writer.announce(presence.clone()).await?;
    assert_eq!(
        message(&mut remote).await?,
        LiveMessage::Presence(presence),
        "presence reaches the independent subscriber without an outbox drain"
    );
    assert!(writer.capabilities().multi_replica);
    Ok(())
}

#[tokio::test]
async fn drain_retries_peer_claim_after_rollback() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let writer = db.bus();
    let pool_name = format!("live-claim-{}", Uuid::now_v7());
    let url = named_url(&db.url, &pool_name);
    let pool = Database::connect(&DatabaseOptions::from_url(url.clone())?).await?;
    let contender = PostgresLiveBus::new(pool.clone(), db.url.clone());
    let mut stream = contender.subscribe().await?;
    writer.wake().await?;
    assert_eq!(message(&mut stream).await?, LiveMessage::Wake);

    install_trigger(&db.database, FAIL_FIRST_DELETE).await?;
    let target = hint("fail");
    commit(&db.database, &*writer, slice::from_ref(&target)).await?;
    let gate = PostgresCommitGate::hold(&db.database).await?;
    let mut first = writer.drain(&db.database, Duration::ZERO);
    await_commit_barrier(&mut first, &gate, &db.database).await?;

    let mut competing = contender.drain(&pool, Duration::ZERO);
    tokio::select! {
        biased;
        result = &mut competing => {
            result?;
            bail!("a drain cannot complete when the only eligible row is still locked")
        }
        observation = timeout(WAIT, observe_claim_retries(&db.database, &pool_name)) => observation??,
    }
    gate.release().await?;
    assert_commit_failure(timeout(WAIT, first).await?)?;
    timeout(WAIT, competing).await??;
    writer.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![target]),
        "the competing drain publishes the skipped row once the original claim rolls back"
    );
    assert_eq!(message(&mut stream).await?, LiveMessage::Wake);
    Ok(())
}

#[tokio::test]
async fn subscribe_resyncs_all_after_unreadable_notification() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let writer = db.bus();
    let peer = db.bus();
    let mut local = timeout(WAIT, writer.subscribe()).await??;
    let mut remote = timeout(WAIT, peer.subscribe()).await??;

    timeout(
        WAIT,
        db.database.write(async |transaction| {
            let notify = Func::cust(Alias::new("pg_notify")).args(["live".into(), "{".into()]);
            transaction
                .execute(&Query::select().expr(notify).to_owned())
                .await?;
            Ok::<_, DbErr>(())
        }),
    )
    .await??;
    timeout(WAIT, writer.wake()).await??;

    for subscription in [&mut local, &mut remote] {
        assert_eq!(
            message(subscription).await?,
            LiveMessage::Resync(Resync::All),
            "an unreadable notification may have affected any scope"
        );
        assert_eq!(
            message(subscription).await?,
            LiveMessage::Wake,
            "the listener still receives valid messages after an unreadable notification"
        );
    }
    Ok(())
}

#[tokio::test]
async fn subscribe_resyncs_after_reconnect_and_releases_last_listener_owner() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let writer = db.bus();
    let name = format!("live-listen-{}", Uuid::now_v7());
    let peer = PostgresLiveBus::new(db.database.clone(), named_url(&db.url, &name));
    install_listener_login_gate(&db.database).await?;
    assert_first_login_fails(&peer).await?;
    let (a, b) = tokio::join!(peer.subscribe(), peer.subscribe());
    let (mut a, mut b) = (a?, b?);
    writer.wake().await?;
    assert_eq!(message(&mut a).await?, LiveMessage::Wake);
    assert_eq!(message(&mut b).await?, LiveMessage::Wake);
    let active = activity(&name).column(Alias::new("pid")).to_owned();
    let old = listener_pid(&db.database, &active).await?;
    let mut during_reconnect = subscribe_while_reconnecting(&db.database, &peer, old).await?;

    for stream in [&mut a, &mut b, &mut during_reconnect] {
        assert_eq!(
            message(stream).await?,
            LiveMessage::Resync(Resync::All),
            "each active stream refetches all its scopes when LISTEN reconnects"
        );
    }
    assert_ne!(listener_pid(&db.database, &active).await?, old);
    drop(peer);
    drop(a);
    drop(b);
    writer.wake().await?;
    assert_eq!(
        message(&mut during_reconnect).await?,
        LiveMessage::Wake,
        "a surviving stream owns the connection and receives after reconnect"
    );
    drop(during_reconnect);
    timeout(WAIT, async {
        while db.database.connection().query_one(&active).await?.is_some() {
            sleep(POLL_DATABASE).await;
        }
        Ok::<_, DbErr>(())
    })
    .await??;
    Ok(())
}

#[tokio::test]
async fn subscribe_reports_terminated_listener_across_runtimes() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let db = test_database().await?;
    let peer = Arc::new(PostgresLiveBus::new(db.database.clone(), db.url.clone()));
    let mut existing = spawn_blocking({
        let peer = peer.clone();
        move || -> Result<_> {
            let runtime = Builder::new_current_thread().enable_all().build()?;
            runtime.block_on(async {
                let mut stream = timeout(WAIT, peer.subscribe()).await??;
                peer.wake().await?;
                assert_eq!(message(&mut stream).await?, LiveMessage::Wake);
                Ok(stream)
            })
        }
    })
    .await??;

    let subscription = timeout(WAIT, peer.subscribe()).await?;
    let terminal = existing.next().now_or_never();
    assert!(
        matches!(&subscription, Err(error) if error.to_string().contains("create a new PostgresLiveBus"))
            && terminal == Some(None),
        "a stopped listener refuses new subscriptions and closes existing streams"
    );
    Ok(())
}

fn activity(name: &str) -> SelectStatement {
    Query::select()
        .from(Alias::new("pg_stat_activity"))
        .and_where(Expr::col(Alias::new("application_name")).eq(name))
        .and_where(Expr::col(Alias::new("datname")).eq(Func::cust(Alias::new("current_database"))))
        .to_owned()
}

fn assert_commit_failure(outcome: Result<()>) -> Result<()> {
    let error = outcome
        .err()
        .context("a failed commit must reach every caller expecting its handoff")?;
    assert!(matches!(
        error.downcast_ref::<WriteError<DbErr>>(),
        Some(WriteError::Database(_))
    ));
    let code = error
        .chain()
        .find_map(|cause| match cause.downcast_ref::<RuntimeErr>()? {
            RuntimeErr::SqlxError(error) => error.as_database_error()?.code(),
            _ => None,
        });
    assert_eq!(
        code.as_deref(),
        Some(INDUCED_FAILURE),
        "the backend commit rejection remains in the error chain"
    );
    Ok(())
}

async fn assert_first_login_fails(peer: &PostgresLiveBus) -> Result<()> {
    let error = timeout(WAIT, peer.subscribe())
        .await?
        .err()
        .context("initial subscribe reports the PostgreSQL login failure")?;
    let code = error.chain().find_map(|cause| {
        cause
            .downcast_ref::<sqlx::Error>()?
            .as_database_error()?
            .code()
    });
    assert_eq!(code.as_deref(), Some(INDUCED_LOGIN_FAILURE));
    Ok(())
}

async fn await_commit_barrier(
    drain: &mut BoxFuture<'_, Result<()>>,
    gate: &PostgresCommitGate,
    database: &Database,
) -> Result<()> {
    tokio::select! {
        biased;
        result = drain => {
            result?;
            bail!("the advisory gate must hold the drain in commit")
        }
        result = timeout(WAIT, gate.wait(database)) => result?,
    }
}

fn hint(kind: &str) -> Hint {
    Hint::builder()
        .scope(Scope::Tenant {
            tenant_id: Uuid::now_v7(),
        })
        .kinds([kind.to_owned()])
        .build()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for Postgres sequences, functions or login event triggers"
)]
async fn install_listener_login_gate(database: &Database) -> Result<()> {
    database.write(async |transaction| {
        for sql in [
            "CREATE SEQUENCE live_listener_login_attempts",
            "CREATE FUNCTION control_live_listener_login() RETURNS event_trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF current_setting('application_name') LIKE 'live-listen-%' THEN
                     IF nextval('live_listener_login_attempts') = 1 THEN
                         RAISE EXCEPTION 'fixture refused listener login' USING ERRCODE = 'P2346';
                     END IF;
                     PERFORM pg_advisory_xact_lock(735104);
                 END IF;
             END;
             $$",
            "CREATE EVENT TRIGGER control_live_listener_login ON login EXECUTE FUNCTION control_live_listener_login()",
        ] {
            transaction.execute_raw(Statement::from_string(DbBackend::Postgres, sql.to_owned())).await?;
        }
        Ok::<_, DbErr>(())
    }).await?;
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for Postgres sequences, functions or deferred constraint triggers"
)]
async fn install_trigger(database: &Database, function: &'static str) -> Result<()> {
    database
        .write(async |transaction| {
            for sql in ["CREATE SEQUENCE live_failed_claims", function, "CREATE CONSTRAINT TRIGGER control_outbox_commit AFTER DELETE ON live_outbox
                 DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION control_outbox_commit()"] {
                transaction.execute_raw(Statement::from_string(DbBackend::Postgres, sql.to_owned())).await?;
            }
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

async fn listener_pid(database: &Database, active: &SelectStatement) -> Result<i32> {
    let sessions = database.connection().query_all(active).await?;
    let [session] = sessions.as_slice() else {
        bail!("one dedicated PostgreSQL listener must serve both subscriptions");
    };
    Ok(session.try_get_by_index(0)?)
}

fn named_url(url: &Secret<String>, name: &str) -> Secret<String> {
    Secret::from(format!("{}?application_name={name}", url.expose()))
}

async fn observe_claim_retries(database: &Database, name: &str) -> Result<()> {
    let committed = activity(name)
        .column(Alias::new("state_change"))
        .and_where(Expr::col(Alias::new("state")).eq("idle"))
        .and_where(Expr::col(Alias::new("query")).eq("COMMIT"))
        .to_owned();
    let mut first = None;
    loop {
        if let Some(row) = database.connection().query_one(&committed).await? {
            let finished: DateTime<Utc> = row.try_get_by_index(0)?;
            if first.is_some_and(|earlier| finished > earlier) {
                return Ok(());
            }
            first = Some(finished);
        }
        sleep(POLL_DATABASE).await;
    }
}

async fn subscribe_while_reconnecting(
    database: &Database,
    peer: &PostgresLiveBus,
    old: i32,
) -> Result<BoxStream<'static, LiveMessage>> {
    let gate = PostgresCommitGate::hold(database).await?;
    terminate_listener(database, old).await?;
    timeout(WAIT, gate.wait(database)).await??;
    let mut subscriber = peer.subscribe();
    assert!(
        matches!(poll!(&mut subscriber), Poll::Pending),
        "subscribe waits while the replacement session is blocked before LISTEN"
    );
    gate.release().await?;
    timeout(WAIT, subscriber).await?
}

async fn terminate_listener(database: &Database, pid: i32) -> Result<()> {
    let terminate = Query::select()
        .expr(
            Func::cust(Alias::new("pg_terminate_backend"))
                .arg(pid)
                .arg(5_000_i64),
        )
        .to_owned();
    let stopped: bool = database
        .connection()
        .query_one(&terminate)
        .await?
        .context("the test-owned listener was visible before termination")?
        .try_get_by_index(0)?;
    assert!(stopped, "the former listener backend has exited");
    Ok(())
}
