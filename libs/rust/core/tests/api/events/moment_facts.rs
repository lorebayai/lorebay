use std::collections::{BTreeMap, HashMap};
use std::env;
use std::io::Error as IoError;
use std::slice::from_ref;
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Event, EventError, EventLog, EventWake, FactName, FactsReader, Position, hold_moment_facts,
    keep_moment_facts, moment_fact_purge_functions, moment_facts, read_events,
};
use lorebay_database::Database;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, PurgeFunction, PurgeRequest,
    Scope, ScopeKind, StorageError, erase, purge_functions,
};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DbErr};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::super::helpers::{Gate, Pause, next_pid, wait_for_lock};
use super::harness::{
    EventsDatabase, KIND, Recorder, WAIT, append, event, eventually, on_both_backends, register,
    start_at, start_retention_at, wait_effects,
};

mod races;

type Names = BTreeMap<Uuid, String>;

const TENANT: Uuid = Uuid::from_u128(1);

#[tokio::test(flavor = "multi_thread")]
async fn moment_facts_answers_recipients_and_audit_readers() {
    on_both_backends(async |db| {
        let person = Uuid::from_u128(10);
        let account = Uuid::from_u128(100);
        let mut removed = event("member.removed", Utc::now());
        removed.recipients = vec![person];
        let removed_names = named(&[(Uuid::from_u128(7), "Annual plans"), (person, "Sam")]);
        keep_and_append(db, &removed, &record_names(&removed, &removed_names)).await;
        let mut changed = event("account.email_changed", Utc::now());
        (changed.tenant_id, changed.account_id) = (None, Some(account));
        let changed_names = named(&[(account, "Sam")]);
        keep_and_append(db, &changed, &record_names(&changed, &changed_names)).await;

        let recipient = FactsReader::Recipient {
            account_id: account,
            person_ids: vec![person],
        };
        let other_recipient = FactsReader::Recipient {
            account_id: Uuid::from_u128(200),
            person_ids: vec![Uuid::from_u128(20)],
        };
        let other_audit = FactsReader::Audit {
            tenant_id: Uuid::from_u128(2),
        };
        let ids = [removed.id, changed.id];
        let tenant_moment = HashMap::from([(removed.id, removed_names.clone())]);
        assert_eq!(
            read(db, &recipient, &ids).await,
            HashMap::from([(removed.id, removed_names), (changed.id, changed_names)]),
            "a recipient reads the names of its tenant moment and of its account's own moment"
        );
        assert!(
            read(db, &other_recipient, &ids).await.is_empty(),
            "a person of another account who is not a recipient reads no names"
        );
        assert_eq!(
            read(db, &tenant_audit(), &ids).await,
            tenant_moment,
            "an audit reader of the tenant reads the tenant moment's names and no account's"
        );
        assert!(
            read(db, &other_audit, &ids).await.is_empty(),
            "an audit reader of another tenant reads no names"
        );
        assert!(
            read(db, &tenant_audit(), &[]).await.is_empty(),
            "no requested moments answer an empty map"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_retention_keeps_facts_when_held() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let aged = now - TimeDelta::days(91);
        let consumer = Arc::new(Recorder::new("facts_retention", 935));
        register(db, consumer.clone()).await;
        let [released, held, recent, newest] = [aged, aged, now, now].map(|at| event(KIND, at));
        for moment in [&released, &held, &recent] {
            keep_and_append(db, moment, &record_names(moment, &annual_plans())).await;
        }
        hold(db, &[held.id, recent.id], now + TimeDelta::days(1)).await;
        let runner = start_at(db, consumer, now).await;
        let first_batch = wait_effects(db, "facts_retention", 3).await;
        // Retention keeps the event at the consumer's position, so `recent` needs a later one, and
        // the consumer saves the first batch's published position before it applies that one.
        let log = EventLog::new(Vec::new(), EventWake::default());
        append(&db.database, &log, from_ref(&newest)).await.unwrap();
        let applied = first_batch && wait_effects(db, "facts_retention", 4).await;
        runner.stop().await;
        assert!(applied, "the consumer's position moves past every appended event");

        let ids = [released.id, held.id, recent.id];
        let first = sweep_until(db, now, async || {
            event_ids(db)
                .await
                .is_ok_and(|stored| stored == [recent.id, newest.id])
                && kept(db, &ids).await == sorted_ids(&[held.id, recent.id])
        })
        .await;
        assert!(
            first,
            "retention releases unheld facts with their event and keeps held ones"
        );

        let second = sweep_until(db, now + TimeDelta::days(2), async || {
            kept(db, &ids).await == [recent.id]
        })
        .await;
        assert!(
            second,
            "a hold's end releases facts whose event is gone, and an event inside 90 days keeps its facts whatever the hold"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moment_fact_purge_serializes_concurrent_purges_on_postgres() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("sqlite") {
        return;
    }
    on_both_backends(async |db| {
        let [a, b, survivor] = [(); 3].map(|()| Uuid::now_v7());
        let ev = event(KIND, Utc::now());
        let names = record_names(&ev, &named(&[(a, "A"), (b, "B"), (survivor, "Survivor")]));
        keep_and_append(db, &ev, &names).await;
        let second_db = db.connect().await.unwrap();
        let held = Pause::default();
        let function = moment_fact_purge_functions()
            .into_iter()
            .find(|f| f.scope_kind() == ScopeKind::Record && f.cause() == ErasureCause::Removal)
            .unwrap();
        let first = tokio::spawn(hold_fact_purge(
            db.database.clone(),
            function.clone(),
            Scope {
                kind: ScopeKind::Record,
                id: a,
            },
            held.gate(),
        ));
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = tokio::spawn(waiting_fact_purge(
            second_db,
            function,
            Scope {
                kind: ScopeKind::Record,
                id: b,
            },
            report_pid,
        ));
        wait_for_lock(db.database.connection(), next_pid(&mut pid).await).await;
        held.release();
        first.await.unwrap();
        second.await.unwrap();
        assert_eq!(
            read(db, &tenant_audit(), &[ev.id]).await[&ev.id],
            named(&[(survivor, "Survivor")])
        );
    })
    .await;
}

async fn purge_fact_scope(
    db: &EventsDatabase,
    function: &dyn PurgeFunction,
    scope: Scope,
    boundary: Option<Uuid>,
) -> usize {
    let (mut steps, mut from) = (0, None);
    loop {
        let request = PurgeRequest {
            step_rows: 250,
            scope: &scope,
            from: from.as_deref(),
            to: None,
            class: PurgeClass::Hour,
            part: None,
        };
        let step = db
            .database
            .write(async |tx| function.purge(tx, &request).await)
            .await
            .unwrap();
        steps += 1;
        if from.is_none()
            && let Some(boundary) = boundary
        {
            assert_eq!(
                step.last_key,
                Some(boundary.to_string()),
                "scope children count against the 1,000-row mutation budget"
            );
        }
        if let Some(key) = &step.last_key {
            assert!(from.as_ref().is_none_or(|old| key > old));
        }
        if step.done {
            return steps;
        }
        from = Some(step.last_key.unwrap());
    }
}

async fn hold_fact_purge(
    database: Database,
    function: Arc<dyn PurgeFunction>,
    scope: Scope,
    gate: Arc<Gate>,
) {
    database
        .write(async |tx| {
            function
                .purge(
                    tx,
                    &PurgeRequest {
                        step_rows: 250,
                        scope: &scope,
                        from: None,
                        to: None,
                        class: PurgeClass::Hour,
                        part: None,
                    },
                )
                .await?;
            gate.hold().await.map_err(StorageError::Other)
        })
        .await
        .unwrap();
}

async fn waiting_fact_purge(
    database: Database,
    function: Arc<dyn PurgeFunction>,
    scope: Scope,
    report_pid: mpsc::UnboundedSender<i32>,
) {
    database
        .write(async |tx| {
            let row = tx
                .query_one(Query::select().expr(Func::cust(Alias::new("pg_backend_pid"))))
                .await
                .map_err(|error| StorageError::Other(error.into()))?
                .unwrap();
            report_pid
                .send(
                    row.try_get_by_index(0)
                        .map_err(|error| StorageError::Other(error.into()))?,
                )
                .unwrap();
            function
                .purge(
                    tx,
                    &PurgeRequest {
                        step_rows: 250,
                        scope: &scope,
                        from: None,
                        to: None,
                        class: PurgeClass::Hour,
                        part: None,
                    },
                )
                .await
        })
        .await
        .unwrap();
}

fn erasure(kind: ScopeKind, id: Uuid, space_id: Option<Uuid>, cause: ErasureCause) -> Erasure {
    Erasure::builder()
        .scope(Scope::builder().kind(kind).id(id).build())
        .tenant_id(Some(TENANT))
        .space_id(space_id)
        .cause(cause)
        .class(PurgeClass::Hour)
        .build()
}

async fn apply_erasures(db: &EventsDatabase, registry: &ErasureRegistry, erasures: &[Erasure]) {
    db.database
        .write(async |tx| -> Result<(), IoError> {
            erase(tx, registry, erasures, &ErasureParts::new())
                .await
                .map_err(IoError::other)?;
            Ok(())
        })
        .await
        .unwrap();
}

fn annual_plans() -> Names {
    named(&[(Uuid::from_u128(7), "Annual plans")])
}

async fn event_ids(db: &EventsDatabase) -> Result<Vec<Uuid>, EventError> {
    let stored = read_events(db.database.connection(), Position::START, 1_000).await?;
    Ok(stored.iter().map(|stored| stored.id).collect())
}

async fn hold(db: &EventsDatabase, event_ids: &[Uuid], until: DateTime<Utc>) {
    db.database
        .write(async |tx| -> Result<(), DbErr> {
            for event_id in event_ids {
                hold_moment_facts(tx, *event_id, until).await?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

async fn keep_and_append(db: &EventsDatabase, moment: &Event, names: &BTreeMap<Uuid, FactName>) {
    let log = EventLog::new(Vec::new(), EventWake::default());
    db.database
        .write(async |tx| -> Result<(), EventError> {
            keep_moment_facts(tx, moment, names).await?;
            log.append(tx, from_ref(moment)).await
        })
        .await
        .unwrap();
}

async fn kept(db: &EventsDatabase, ids: &[Uuid]) -> Vec<Uuid> {
    let facts = read(db, &tenant_audit(), ids).await;
    sorted_ids(&facts.keys().copied().collect::<Vec<_>>())
}

async fn read(db: &EventsDatabase, reader: &FactsReader, ids: &[Uuid]) -> HashMap<Uuid, Names> {
    moment_facts(db.database.connection(), reader, ids)
        .await
        .unwrap()
}

async fn sweep_until(
    db: &EventsDatabase,
    at: DateTime<Utc>,
    condition: impl AsyncFn() -> bool,
) -> bool {
    let runner = start_retention_at(db, at).await;
    let reached = eventually(WAIT, condition).await;
    runner.stop().await;
    reached
}

fn named(entries: &[(Uuid, &str)]) -> Names {
    entries
        .iter()
        .map(|(id, name)| (*id, (*name).to_owned()))
        .collect()
}

fn sorted_ids(ids: &[Uuid]) -> Vec<Uuid> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids
}

fn tenant_audit() -> FactsReader {
    FactsReader::Audit { tenant_id: TENANT }
}

fn record_names(event: &Event, names: &Names) -> BTreeMap<Uuid, FactName> {
    names
        .iter()
        .map(|(id, name)| {
            let scopes = if Some(*id) == event.tenant_id || Some(*id) == event.account_id {
                Vec::new()
            } else {
                vec![Scope {
                    kind: ScopeKind::Record,
                    id: *id,
                }]
            };
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes,
                },
            )
        })
        .collect()
}
