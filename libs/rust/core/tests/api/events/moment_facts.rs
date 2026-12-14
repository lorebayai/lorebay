use std::collections::{BTreeMap, HashMap};
use std::io::Error as IoError;
use std::slice::from_ref;
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Event, EventError, EventLog, EventWake, FactsReader, Position, RecordRef, Refs,
    fact_purge_functions, hold_moment_facts, keep_moment_facts, moment_facts, read_events,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, PurgeRequest, Scope,
    ScopeKind, erase, purge_functions,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr};
use uuid::Uuid;

use super::harness::{
    EventsDatabase, KIND, Recorder, WAIT, append, event, eventually, on_both_backends, register,
    start_at, start_retention_at, wait_effects,
};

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
        keep_and_append(db, &removed, &removed_names).await;
        let mut changed = event("account.email_changed", Utc::now());
        (changed.tenant_id, changed.account_id) = (None, Some(account));
        let changed_names = named(&[(account, "Sam")]);
        keep_and_append(db, &changed, &changed_names).await;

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
            keep_and_append(db, moment, &annual_plans()).await;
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
async fn moment_facts_filters_erased_and_removed_scopes_with_ancestors() {
    on_both_backends(async |db| {
        let [space_a, space_b, task_a, file_a, person] = [(); 5].map(|()| Uuid::now_v7());
        let (mut ev_a, mut ev_b) = (event(KIND, Utc::now()), event(KIND, Utc::now()));
        ev_a.refs = Refs::builder()
            .space_id(Some(space_a))
            .record(Some(RecordRef::builder().kind("file").id(file_a).build()))
            .build();
        ev_b.refs = Refs::builder().space_id(Some(space_b)).build();
        keep_and_append(
            db,
            &ev_a,
            &named(&[
                (space_a, "Secret Space"),
                (task_a, "Removed Task"),
                (file_a, "Hidden File"),
                (person, "Bob"),
            ]),
        )
        .await;
        keep_and_append(db, &ev_b, &named(&[(space_b, "Deleted Space")])).await;

        let registry = ErasureRegistry::new(
            [purge_functions(), fact_purge_functions()].concat(),
            Vec::new(),
        )
        .unwrap();
        let removals = [
            erasure(ScopeKind::Record, task_a, Some(space_a), ErasureCause::Removal),
            erasure(ScopeKind::File, file_a, Some(space_a), ErasureCause::Erasure),
            erasure(ScopeKind::Space, space_b, None, ErasureCause::Deletion),
        ];
        apply_erasures(db, &registry, &removals).await;

        let after_record_and_deletion = read(db, &tenant_audit(), &[ev_a.id, ev_b.id]).await;
        assert_eq!(
            after_record_and_deletion.get(&ev_a.id),
            Some(&named(&[(space_a, "Secret Space"), (person, "Bob")])),
            "erasure and removal suppress their covered file and record keys while leaving surviving keys"
        );
        assert_eq!(
            after_record_and_deletion.get(&ev_b.id),
            Some(&named(&[(space_b, "Deleted Space")])),
            "deletion leaves retained history untouched"
        );

        let space_erasure = [erasure(ScopeKind::Space, space_a, None, ErasureCause::Erasure)];
        apply_erasures(db, &registry, &space_erasure).await;
        assert!(read(db, &tenant_audit(), &[ev_a.id]).await.is_empty());

        run_space_erasure_purge(db, space_a).await;
        assert!(!has_fact_row(db, ev_a.id).await);
        assert!(has_fact_row(db, ev_b.id).await);
    })
    .await;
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

async fn run_space_erasure_purge(db: &EventsDatabase, space_id: Uuid) {
    let purges = fact_purge_functions();
    let space_purge = purges
        .iter()
        .find(|f| f.scope_kind() == ScopeKind::Space && f.cause() == ErasureCause::Erasure)
        .unwrap();
    let space_scope = Scope::builder().kind(ScopeKind::Space).id(space_id).build();
    db.database
        .write(async |tx| -> Result<(), IoError> {
            space_purge
                .purge(
                    tx,
                    &PurgeRequest::builder()
                        .scope(&space_scope)
                        .from(None)
                        .to(None)
                        .class(PurgeClass::Hour)
                        .build(),
                )
                .await
                .map_err(IoError::other)?;
            Ok(())
        })
        .await
        .unwrap();
}

async fn has_fact_row(db: &EventsDatabase, event_id: Uuid) -> bool {
    db.database
        .connection()
        .query_one(
            &Query::select()
                .column(Alias::new("event_id"))
                .from(Alias::new("moment_fact"))
                .and_where(Expr::col(Alias::new("event_id")).eq(event_id))
                .to_owned(),
        )
        .await
        .unwrap()
        .is_some()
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

async fn keep_and_append(db: &EventsDatabase, moment: &Event, names: &Names) {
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
