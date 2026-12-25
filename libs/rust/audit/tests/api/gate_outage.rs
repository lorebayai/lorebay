use std::collections::BTreeMap;
use std::future::pending;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_audit::{AUDIT_CONSUMER, AuditConsumer, AuditGate, AuditRetention};
use lorebay_core::{
    ChangeConsumer, EventWake, HandlerFailure, LogConsumerJob, parked_events, register_positions,
};
use lorebay_database::{Database, DatabaseTimeout};
use lorebay_jobs::{Job, JobContext, JobRunner, ProcessRole, RunMode};
use sea_orm::{ConnAcquireErr, DatabaseExecutor, DbErr};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{
    FixedGate, TestDatabase, WAIT, append, event, eventually, log_job, tenant_audit_entries,
    test_database,
};

#[tokio::test]
async fn audit_leaves_events_pending_during_gate_outages() -> Result<()> {
    let fixture = test_database().await?;
    for outage in [GateOutage::ConnectionClosed, GateOutage::TimedOut] {
        check_outage(&fixture, outage).await?;
    }
    Ok(())
}

async fn check_outage(fixture: &TestDatabase, outage: GateOutage) -> Result<()> {
    let tenant = Uuid::now_v7();
    let wake = EventWake::default();
    let consumer: Arc<dyn ChangeConsumer> = Arc::new(AuditConsumer::new(
        Arc::new(UnavailableGate::new(fixture, outage).await?),
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    ));
    let database = &fixture.database;
    register_positions(database, from_ref(&consumer)).await?;
    let pending = event("task.created", "CreateTask", Some(tenant), Utc::now());
    append(database, wake.clone(), from_ref(&pending)).await?;

    let (failed, mut failures) = unbounded_channel();
    let job = Arc::new(ObservedAuditJob {
        job: log_job(consumer, wake.clone(), Utc::now())?,
        failed,
    });
    let connection = database.connection();
    let runner = JobRunner::start(fixture.runner_settings(), vec![job]).await?;
    let exited = tokio::select! {
        result = timeout(WAIT, failures.recv()) => result.ok().flatten(),
        _ = eventually(WAIT, async || {
            parked_events(connection, AUDIT_CONSUMER).await.is_ok_and(|rows| !rows.is_empty())
        }) => None,
    };
    runner.stop().await;
    assert_eq!(
        exited,
        Some(outage),
        "the worker exits on the gate's database failure"
    );
    assert!(
        tenant_audit_entries(connection, tenant, u64::MAX)
            .await?
            .is_empty()
            && parked_events(connection, AUDIT_CONSUMER).await?.is_empty(),
        "an unavailable entitlement decision leaves the event pending"
    );

    let healthy = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant].into())),
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    ));
    let runner = fixture.run(healthy, wake, Utc::now()).await?;
    let recovered = eventually(WAIT, async || {
        tenant_audit_entries(connection, tenant, u64::MAX)
            .await
            .is_ok_and(|entries| entries.iter().map(|entry| entry.event_id).eq([pending.id]))
    })
    .await;
    runner.stop().await;
    recovered.context("the recovered gate can still record the pending event")?;
    assert!(
        parked_events(connection, AUDIT_CONSUMER).await?.is_empty(),
        "the recovered worker applies the event from its checkpoint without a parked replay"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GateOutage {
    ConnectionClosed,
    TimedOut,
}

struct UnavailableGate {
    database: Database,
    outage: GateOutage,
}

impl UnavailableGate {
    async fn new(fixture: &TestDatabase, outage: GateOutage) -> Result<Self> {
        let database = Database::connect(&fixture.options).await?;
        if outage == GateOutage::ConnectionClosed {
            database.connection().close_by_ref().await?;
        }
        Ok(Self { database, outage })
    }
}

impl AuditGate for UnavailableGate {
    fn records<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let failure = HandlerFailure {
                code: "entitlement_unavailable",
                step: Some("lookup"),
            };
            match self.outage {
                GateOutage::ConnectionClosed => {
                    self.database.connection().ping().await.context(failure)?
                }
                GateOutage::TimedOut => self
                    .database
                    .write(async |_| pending::<Result<(), DbErr>>().await)
                    .await
                    .context(failure)?,
            }
            Ok(true)
        })
    }
}

struct ObservedAuditJob {
    job: LogConsumerJob,
    failed: UnboundedSender<GateOutage>,
}

impl Job for ObservedAuditJob {
    fn key(&self) -> &str {
        self.job.key()
    }

    fn role(&self) -> ProcessRole {
        self.job.role()
    }

    fn mode(&self) -> RunMode {
        self.job.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let result = self.job.run(context).await;
            if let Err(error) = &result
                && let Some(outage) = error.chain().find_map(|cause| {
                    if matches!(
                        cause.downcast_ref::<DbErr>(),
                        Some(DbErr::ConnectionAcquire(ConnAcquireErr::ConnectionClosed))
                    ) {
                        Some(GateOutage::ConnectionClosed)
                    } else if cause.is::<DatabaseTimeout>() {
                        Some(GateOutage::TimedOut)
                    } else {
                        None
                    }
                })
            {
                let _ = self.failed.send(outage);
            }
            result
        })
    }
}
