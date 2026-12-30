use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Body;
use http::header::CONTENT_TYPE;
use http::{HeaderMap, Request, StatusCode};
use lorebay_database::{Database, WriteError};
use lorebay_http::{
    AttemptLimit, Claim, DEFAULT_WRITE_REPLAY, DatabaseRateLimitStore, HttpLimits,
    IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyFate, KeyedWrite, RateLimitStore,
    RecordedOutcome, RequestDigest, RouteCall, RunKey, claim_write, close_key, find_outcome,
    record_refusal, retention_rules,
};
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, jobs};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{Alias, Asterisk, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::{Uuid, uuid};

use crate::helpers::{
    EXAMPLE_ACCOUNT, PASSWORDS, call, notes_database, notes_database_at, notes_router,
    notes_router_under, request,
};

#[tokio::test]
async fn replayed_write_returns_first_answer() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    let repeat = created(
        call(
            router.clone(),
            note_request(NOTES, ACCOUNT, r#"{ "ignored": true, "text": "one" }"#),
        )
        .await,
    );
    assert_eq!(
        repeat, first,
        "the typed request identifies the first outcome"
    );
    assert_count(&router, 1).await;

    let other = created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, ONE)).await);
    assert_ne!(other, first, "each caller owns their own write");
    assert_count(&router, 2).await;
}

#[tokio::test]
async fn key_reused_with_other_request_answers_key_reused() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first_path = format!("{NOTES}/{ACCOUNT}");
    let other_path = format!("{NOTES}/{OTHER_ACCOUNT}");
    created(call(router.clone(), note_request(&first_path, ACCOUNT, ONE)).await);
    created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, ONE)).await);
    for (path, account, body) in [
        (first_path.as_str(), ACCOUNT, TWO),
        ("/v1/notes/pinned", OTHER_ACCOUNT, ONE),
        (other_path.as_str(), ACCOUNT, ONE),
    ] {
        let (status, headers, body) = call(router.clone(), note_request(path, account, body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a key binds the original body, route, and resolved objects"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Idempotency key reused",
                "status": 422,
                "code": "idempotency.key_reused",
                "detail": "This Idempotency-Key was used for a different request. Send the new request with a new key.",
                "exit_code": 2
            })
        );
    }
    assert_count(&router, 2).await;
}

#[tokio::test]
async fn secret_body_keeps_no_digest_of_it() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let first = created(call(router.clone(), note_request(PASSWORDS, ACCOUNT, ONE)).await);
    let repeat = created(call(router.clone(), note_request(PASSWORDS, ACCOUNT, TWO)).await);
    assert_eq!(
        repeat, first,
        "only the route identifies a write with a secret body"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn retention_deletes_expired_records_and_counters() -> Result<()> {
    let expired = SystemTime::now() - EXPIRED_RECEIPT_AGE;
    let fixture = notes_database_at(expired).await;
    let database = &fixture.state.database;
    let router = notes_router(fixture.state.clone());
    created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    insert_expired_item_child(database, expired).await?;
    let limiter = DatabaseRateLimitStore::new(database.clone(), fixture.state.clock.clone());
    let limit = AttemptLimit::builder().attempts(NonZeroU32::MIN).build();
    let window = Duration::from_hours(1);
    limiter.hit(EXPIRED_LIMIT_KEY, window, &limit).await?;
    fixture.state.clock.advance(EXPIRED_RECEIPT_AGE);
    limiter.hit(CURRENT_LIMIT_KEY, window, &limit).await?;
    let fresh = created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, TWO)).await);
    assert_eq!(
        rate_limit_keys(database).await?,
        [CURRENT_LIMIT_KEY, EXPIRED_LIMIT_KEY],
        "the sweep must start with an expired counter and a current counter"
    );

    let leases: Arc<dyn JobLeases> = Arc::new(InProcessLeases::default());
    let settings = RunnerSettings::builder()
        .parts(Arc::default())
        .database(database.clone())
        .leases(leases)
        .roles(vec![ProcessRole::Work])
        .build();
    let runner = JobRunner::start(settings, jobs(retention_rules(), Arc::new(SystemClock))).await?;
    let swept = timeout(Duration::from_secs(20), async {
        while retention_row_count(database, "idempotency_run").await? > 1
            || retention_row_count(database, "rate_limit").await? > 1
        {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;
    swept.context("the first sweep must remove the expired runs and counters")??;

    assert_eq!(
        rate_limit_keys(database).await?,
        [CURRENT_LIMIT_KEY],
        "only counters whose deadlines have passed are deleted"
    );

    assert_eq!(
        retention_row_count(database, "idempotency_item").await?,
        0,
        "items have no lifetime apart from their run"
    );
    let replay = created(call(router.clone(), note_request(NOTES, OTHER_ACCOUNT, TWO)).await);
    assert_eq!(replay, fresh, "the fresh run still owns its first outcome");
    assert_count(&router, 2).await;
    Ok(())
}

const KEY_AGE: Duration = Duration::from_secs(2 * 86_400);
const KEY: &str = "019afab0-c42b-7000-8000-000000000000";
const ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001a";
const OTHER_ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001b";
const TEST_TENANT: Uuid = uuid!("019afab0-c42b-7000-8000-00000000001c");
const NOTES: &str = "/v1/notes";
const ONE: &str = r#"{"text":"one"}"#;
const TWO: &str = r#"{"text":"two"}"#;
const EXPIRED_RECEIPT_AGE: Duration = Duration::from_secs(31 * 86_400);
const CURRENT_LIMIT_KEY: &str = "sign-in:current";
const EXPIRED_LIMIT_KEY: &str = "sign-in:expired";

#[derive(DeriveIden)]
enum RateLimit {
    Key,
    Table,
}

async fn insert_expired_item_child(database: &Database, expired: SystemTime) -> Result<()> {
    let run_id: Uuid = database
        .connection()
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("idempotency_run")),
        )
        .await?
        .context("expected an expired idempotency run")?
        .try_get_by_index(0)?;
    let timestamp = chrono::DateTime::<chrono::Utc>::from(expired).fixed_offset();
    database
        .write(async |tx| {
            tx.execute(
                Query::insert()
                    .into_table(Alias::new("idempotency_item"))
                    .columns([
                        Alias::new("run_id"),
                        Alias::new("item"),
                        Alias::new("created_at"),
                        Alias::new("updated_at"),
                    ])
                    .values_panic([
                        run_id.into(),
                        0_i32.into(),
                        timestamp.into(),
                        timestamp.into(),
                    ]),
            )
            .await
        })
        .await?;
    Ok(())
}

async fn rate_limit_keys(database: &Database) -> Result<Vec<String>, DbErr> {
    let mut keys = database
        .connection()
        .query_all(
            Query::select()
                .column(RateLimit::Key)
                .from(RateLimit::Table),
        )
        .await?
        .iter()
        .map(|row| row.try_get_by_index(0))
        .collect::<Result<Vec<_>, DbErr>>()?;
    keys.sort();
    Ok(keys)
}

async fn retention_row_count(database: &Database, table: &str) -> Result<i64, DbErr> {
    database
        .connection()
        .query_one(
            Query::select()
                .expr(Func::count(Expr::col(Asterisk)))
                .from(Alias::new(table)),
        )
        .await?
        .ok_or_else(|| DbErr::Custom("the aggregate must return a row count".into()))?
        .try_get_by_index(0)
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
fn note_request(path: &str, account: &str, body: &'static str) -> Request<Body> {
    Request::post(path)
        .header(EXAMPLE_ACCOUNT, account)
        .header("Idempotency-Key", KEY)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("the fixture supplies a valid request")
}

#[expect(
    clippy::expect_used,
    reason = "the response needs a valid note ID to compare"
)]
fn created((status, _, body): (StatusCode, HeaderMap, Value)) -> Uuid {
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the response identifies a created note"
    );
    let id = serde_json::from_value(body["id"].clone()).expect("the note has a UUID");
    assert_eq!(body, json!({"id": id}));
    id
}

async fn assert_count(router: &Router, count: u64) {
    let (status, _, body) = call(router.clone(), request("/v1/notes/count")).await;
    assert_eq!(status, StatusCode::OK, "the saved notes are readable");
    assert_eq!(
        body,
        json!({"count": count}),
        "only committed new writes add notes"
    );
}

#[tokio::test]
async fn secret_write_replays_status_and_erasure_entry() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let account = ACCOUNT.parse::<Uuid>()?;
    let key = IdempotencyKey::parse(KEY, DEFAULT_WRITE_REPLAY).unwrap();
    let proposal = Uuid::now_v7();
    let entry_id = Uuid::now_v7();
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/private")
        .tenant_id(TEST_TENANT)
        .object_ids(vec![proposal])
        .build();
    let write = KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account))
        .key(key)
        .call(call.clone())
        .digest(RequestDigest::route_only(&call)?)
        .received_at(fixture.state.clock.now())
        .build();
    let expected = RecordedOutcome {
        status: 201_u16,
        result_ids: vec![proposal],
        erasure_entry_id: Some(entry_id),
    };
    database
        .write(async |tx| {
            let Claim::Fresh(run) = claim_write(tx, &write).await? else {
                return Err(IdempotencyError::KeyReused);
            };
            run.record(tx, &expected).await
        })
        .await?;
    assert_eq!(
        find_outcome(database.connection(), &write).await?,
        Some(expected.clone())
    );
    let replay = database
        .write(async |tx| claim_write(tx, &write).await)
        .await?;
    assert!(matches!(replay, Claim::Recorded(actual) if actual == expected));
    let mut other_target = write.clone();
    other_target.call.object_ids = vec![Uuid::now_v7()];
    assert!(matches!(
        database
            .write(async |tx| claim_write(tx, &other_target).await)
            .await,
        Err(WriteError::Operation(IdempotencyError::KeyReused))
    ));
    Ok(())
}

#[tokio::test]
async fn key_past_lifetime_answers_key_expired() {
    let fixture = notes_database().await;
    let limits = HttpLimits::builder().write_replay(KEY_AGE).build();
    let router = notes_router_under(fixture.state.clone(), limits);
    let first = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);

    fixture
        .state
        .clock
        .advance(KEY_AGE - Duration::from_secs(1));
    let repeat = call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await;
    assert_eq!(
        repeat.0,
        StatusCode::CREATED,
        "the first receipt starts the lifetime"
    );

    fixture.state.clock.advance(Duration::from_secs(1));
    let (status, headers, body) = call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Idempotency key expired",
            "status": 422,
            "code": "idempotency.key_expired",
            "detail": "This Idempotency-Key is more than 2 days old. Send the request with a new key.",
            "exit_code": 2
        }),
        "the boundary is measured from the first receipt"
    );
    assert_eq!(
        created(repeat),
        first,
        "the key stays valid until the boundary"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn close_key_closes_unclaimed_and_refuses_late_call() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let now = SystemTime::now();
    let tenant = Uuid::now_v7();
    let other_tenant = Uuid::now_v7();
    let holder = RunKey::builder()
        .caller(IdempotencyCaller::Account(Uuid::parse_str(ACCOUNT)?))
        .key(IdempotencyKey::mint(DEFAULT_WRITE_REPLAY))
        .build();
    let first = database
        .write(async |tx| close_key(tx, holder, tenant, now).await)
        .await?;
    assert_eq!(first, KeyFate::NotReceived);
    let second = database
        .write(async |tx| close_key(tx, holder, tenant, now).await)
        .await?;
    assert_eq!(second, KeyFate::NotReceived);
    let wrong_tenant = database
        .write(async |tx| close_key(tx, holder, other_tenant, now).await)
        .await;
    assert!(matches!(
        wrong_tenant,
        Err(WriteError::Operation(IdempotencyError::KeyReused))
    ));
    let call = RouteCall::builder()
        .method("POST")
        .route(NOTES)
        .tenant_id(tenant)
        .build();
    let write = KeyedWrite::builder()
        .caller(holder.caller)
        .key(holder.key)
        .call(call.clone())
        .digest(RequestDigest::route_only(&call)?)
        .received_at(now)
        .build();
    let late = database
        .write(async |tx| claim_write(tx, &write).await)
        .await;
    assert!(matches!(
        late,
        Err(WriteError::Operation(IdempotencyError::NotRecorded))
    ));
    Ok(())
}

#[tokio::test]
async fn record_refusal_keeps_403_and_rejects_mismatched_replay() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let now = SystemTime::now();
    let tenant = Uuid::now_v7();
    let key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
    let call = RouteCall::builder()
        .method("POST")
        .route(NOTES)
        .tenant_id(tenant)
        .build();
    let write = KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(Uuid::parse_str(ACCOUNT)?))
        .key(key)
        .call(call.clone())
        .digest(RequestDigest::of(&call, &json!({"a": 1}))?)
        .received_at(now)
        .build();
    database
        .write(async |tx| record_refusal(tx, &write, 403).await)
        .await?;
    let holder = RunKey::builder().caller(write.caller).key(key).build();
    let fate = database
        .write(async |tx| close_key(tx, holder, tenant, now).await)
        .await?;
    assert_eq!(fate, KeyFate::Refused);
    let same = database
        .write(async |tx| claim_write(tx, &write).await)
        .await;
    assert!(matches!(
        same,
        Err(WriteError::Operation(IdempotencyError::NotRecorded))
    ));
    let mut different = write;
    different.digest = RequestDigest::of(&call, &json!({"a": 2}))?;
    let mismatch = database
        .write(async |tx| claim_write(tx, &different).await)
        .await;
    assert!(matches!(
        mismatch,
        Err(WriteError::Operation(IdempotencyError::KeyReused))
    ));
    Ok(())
}

#[tokio::test]
async fn close_key_handles_accepted_and_waiting_202() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let now = SystemTime::now();
    let tenant = Uuid::now_v7();
    for (status, expected) in [
        (200_u16, KeyFate::Accepted(None)),
        (202_u16, KeyFate::NotReceived),
    ] {
        let key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
        let call = RouteCall::builder()
            .method("POST")
            .route(NOTES)
            .tenant_id(tenant)
            .build();
        let write = KeyedWrite::builder()
            .caller(IdempotencyCaller::Account(Uuid::parse_str(ACCOUNT)?))
            .key(key)
            .call(call.clone())
            .digest(RequestDigest::route_only(&call)?)
            .received_at(now)
            .build();
        let outcome = RecordedOutcome::builder()
            .status(status)
            .result_ids(Vec::<Uuid>::new())
            .build();
        database
            .write(async |tx| {
                let Claim::Fresh(run) = claim_write(tx, &write).await? else {
                    panic!("expected fresh claim");
                };
                run.record(tx, &outcome).await
            })
            .await?;
        let holder = RunKey::builder().caller(write.caller).key(key).build();
        let fate = database
            .write(async |tx| close_key(tx, holder, tenant, now).await)
            .await?;
        assert_eq!(fate, expected);
    }
    Ok(())
}
