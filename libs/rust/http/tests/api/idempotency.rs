use std::num::NonZeroU32;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::Extension;
use axum::body::Body;
use axum::routing::{any, post};
use axum::{Json, Router};
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use lorebay_database::{Backend, Database, WriteError};
use lorebay_http::{
    AttemptLimit, BulkItem, BulkRegistration, Claim, Config, DatabaseRateLimitStore,
    IdempotencyCaller, IdempotencyError, IdempotencyItem, IdempotencyKey, ItemCall, ItemClaim,
    ItemState, KeyedWrite, RateLimitStore, RecordedOutcome, RequestDigest, RouteCall, claim_item,
    claim_write, find_outcome, idempotency_layer, register_bulk_run, retention_rules,
};
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings, jobs};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{Alias, Asterisk, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, TransactionTrait};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use uuid::{Uuid, uuid};

use crate::helpers::{
    EXAMPLE_ACCOUNT, FAIL_NOTE, HOLD_NOTE, PASSWORDS, backend, call, notes_database,
    notes_database_at, notes_router, request,
};

#[tokio::test]
async fn key_not_uuid_v7_answers_validation_failed() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    for keys in [
        &["169c717c-afcc-43d9-ba29-6231e12bc7ff"][..],
        &["019afab0-c42b-7000-0000-000000000000"],
        &["not-a-uuid"],
        &["+019afab0-c42b-7000-8000-000000000000"],
        &[KEY, "not-a-uuid"],
        &[KEY, "019afab0-c42b-7000-8000-000000000001"],
        &[KEY, KEY],
    ] {
        let mut request = Request::post("/v1/notes");
        for &key in keys {
            request = request.header("Idempotency-Key", key);
        }
        let request = request
            .body(Body::empty())
            .expect("a request can carry an invalid idempotency key");
        let (status, headers, body) = call(router.clone(), request).await;

        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a write needs a single UUIDv7 when it sends a key"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Validation failed",
                "status": 422,
                "code": "validation.failed",
                "detail": "Send a UUIDv7 as the Idempotency-Key.",
                "errors": [{
                    "field": "Idempotency-Key",
                    "code": "invalid_format",
                    "detail": "Send a UUIDv7 as the Idempotency-Key."
                }],
                "exit_code": 2
            })
        );
    }
}

#[tokio::test]
async fn item_outside_index_format_answers_validation_failed() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    for items in [
        &["-1"][..],
        &["+0"],
        &["2147483648"],
        &["2.5"],
        &[""],
        &["0", "-1"],
        &["0", "1"],
        &["0", "0"],
    ] {
        let mut request = note_request(NOTES, ACCOUNT, ONE);
        for &item in items {
            request
                .headers_mut()
                .append("Idempotency-Item", HeaderValue::from_static(item));
        }
        let (status, headers, body) = call(router.clone(), request).await;

        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a bulk item needs a single non-negative index below 2³¹"
        );
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert_eq!(
            body,
            json!({
                "type": "about:blank",
                "title": "Validation failed",
                "status": 422,
                "code": "validation.failed",
                "detail": "Send the item's index as the Idempotency-Item.",
                "errors": [{
                    "field": "Idempotency-Item",
                    "code": "invalid_format",
                    "detail": "Send the item's index as the Idempotency-Item."
                }],
                "exit_code": 2
            })
        );
    }
}

#[tokio::test]
async fn write_passes_valid_headers_to_optional_extractors() {
    let router = inspection_router();
    for (method, item) in [
        (Method::POST, 0),
        (Method::PUT, 2_147_483_647_u32),
        (Method::PATCH, 3),
        (Method::DELETE, 1),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/inspection")
            .header("Idempotency-Key", KEY)
            .header("Idempotency-Item", item)
            .body(Body::empty())
            .expect("a write can carry a key and item index");
        let (status, _, body) = call(router.clone(), request).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"key": KEY, "item": item}));
    }

    let request = Request::post("/inspection")
        .body(Body::empty())
        .expect("a write can omit the optional headers");
    let (status, _, body) = call(router, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"key": null, "item": null}));
}

#[tokio::test]
async fn read_passes_without_extracting_write_headers() {
    let router = inspection_router();
    for (keys, items) in [
        (&[KEY][..], &["0"][..]),
        (&["not-a-uuid"], &["-1"]),
        (&[KEY, "not-a-uuid"], &["0", "-1"]),
    ] {
        let mut request = Request::get("/inspection");
        for &key in keys {
            request = request.header("Idempotency-Key", key);
        }
        for &item in items {
            request = request.header("Idempotency-Item", item);
        }
        let request = request
            .body(Body::empty())
            .expect("a read can carry write headers");
        let (status, _, body) = call(router.clone(), request).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"key": null, "item": null}));
    }
}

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
async fn key_past_lifetime_answers_key_expired() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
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
            "detail": "This Idempotency-Key is more than 30 days old. Send the request with a new key.",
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
async fn crash_before_commit_leaves_no_record() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let mut fail = note_request(NOTES, ACCOUNT, ONE);
    fail.headers_mut()
        .insert(FAIL_NOTE, HeaderValue::from_static("1"));
    let (status, _, body) = call(router.clone(), fail).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["code"], "server.internal");
    assert_count(&router, 0).await;

    let recovered = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    let repeat = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    assert_eq!(
        repeat, recovered,
        "only the committed retry owns the recorded outcome"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn concurrent_call_waits_for_first_outcome() {
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let mut first = note_request(NOTES, ACCOUNT, ONE);
    first
        .headers_mut()
        .insert(HOLD_NOTE, HeaderValue::from_static("1"));
    let repeat = async {
        timeout(FIXTURE_DEADLINE, fixture.state.claimed.notified())
            .await
            .expect("the repeat must start after the first claim");
        call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await
    };
    let (first, repeat) = tokio::join!(call(router.clone(), first), repeat);
    assert_eq!(
        created(repeat),
        created(first),
        "only the first concurrent write runs"
    );
    assert_count(&router, 1).await;
}

#[tokio::test]
async fn concurrent_call_answers_in_progress_past_wait() {
    if backend() == Backend::Sqlite {
        return;
    }
    let fixture = notes_database().await;
    let router = notes_router(fixture.state.clone());
    let holding = fixture
        .admin
        .begin()
        .await
        .expect("the first writer needs an unbounded transaction");
    let route = RouteCall::builder().method("POST").route(NOTES).build();
    let digest = RequestDigest::of(&route, &json!({"text": "one"}))
        .expect("the typed note can be serialized");
    let write = KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(
            ACCOUNT.parse().expect("the account has a UUID"),
        ))
        .key(IdempotencyKey::parse(KEY).expect("the scenario uses a valid key"))
        .call(route)
        .digest(digest)
        .received_at(fixture.state.clock.now())
        .build();
    let claim = claim_write(&holding, &write)
        .await
        .expect("the first writer holds the key");
    assert!(
        matches!(claim, Claim::Fresh(_)),
        "no earlier writer owns the key"
    );
    let (repeat, ()) = tokio::join!(
        call(router.clone(), note_request(NOTES, ACCOUNT, ONE)),
        async {
            sleep(Duration::from_millis(1_200)).await;
            holding
                .rollback()
                .await
                .expect("the first writer releases the lock");
        },
    );
    let (status, headers, body) = repeat;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the lock deadline expires before the first transaction finishes"
    );
    assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
    assert_eq!(headers[RETRY_AFTER], "1");
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Idempotency request in progress",
            "status": 503,
            "code": "idempotency.in_progress",
            "detail": "A request with this Idempotency-Key is still running. Try again in a moment.",
            "exit_code": 8
        })
    );
    assert_count(&router, 0).await;
}

#[tokio::test]
async fn bulk_run_registered_in_two_calls_binds_both_to_its_tenant() {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let first_received = fixture.state.clock.now();
    let mut registration = bulk_registration(first_received, 0..600);
    registration.items[5].target_ids = None;
    let first = register(database, &registration)
        .await
        .expect("the caller can register its first batch");
    let mut expected = open_items(0..600);
    expected[5].1 = ItemState::Refused;
    assert_eq!(first, expected, "registration reports each item's state");

    registration = bulk_registration(first_received + Duration::from_secs(60), 600..1_000);
    let second = register(database, &registration)
        .await
        .expect("the original tenant can add a batch");
    assert_eq!(
        second,
        open_items(600..1_000),
        "the run includes both batches"
    );

    let mut other = bulk_registration(registration.received_at, 1_000..1_001);
    other.call.tenant_id = Some(Uuid::now_v7());
    assert!(
        matches!(
            register(database, &other).await,
            Err(WriteError::Operation(IdempotencyError::KeyReused))
        ),
        "the same caller cannot move the run to another tenant"
    );
    let unregistered = bulk_item_call(&registration, 1_000).await;
    assert!(
        matches!(claim(database, &unregistered).await, Ok(ItemClaim::Refused)),
        "no item is added by a refused registration"
    );

    registration.received_at = first_received + KEY_AGE;
    registration.call.tenant_id = other.call.tenant_id;
    assert!(
        matches!(
            register(database, &registration).await,
            Err(WriteError::Operation(IdempotencyError::KeyExpired))
        ),
        "expiry takes precedence over a tenant mismatch"
    );
    let mut missing = bulk_item_call(&registration, 1_500).await;
    assert!(
        matches!(claim(database, &missing).await, Ok(ItemClaim::Refused)),
        "an absent item takes precedence over an expired run"
    );
    missing.item = extract_item(3).await;
    assert!(
        matches!(
            claim(database, &missing).await,
            Err(WriteError::Operation(IdempotencyError::KeyExpired))
        ),
        "expiry precedes a tenant mismatch for a registered item"
    );
}

#[tokio::test]
async fn registration_preserves_whole_input_digest_across_batches() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let input_digest = [0x5a; 32];
    let received_at = fixture.state.clock.now();
    for index in 0..2 {
        let indices = index..index + 1;
        let mut batch = bulk_registration(received_at, indices.clone());
        batch.input_digest = RequestDigest::from_bytes(input_digest);
        assert_eq!(
            register(database, &batch).await?,
            open_items(indices),
            "each batch belongs to the run with the same whole-input digest"
        );
    }

    let mut changed = bulk_registration(received_at, 2..3);
    let mut changed_digest = input_digest;
    changed_digest[31] ^= 1;
    changed.input_digest = RequestDigest::from_bytes(changed_digest);
    assert!(
        matches!(
            register(database, &changed).await,
            Err(WriteError::Operation(IdempotencyError::KeyReused))
        ),
        "a batch with a different whole-input digest cannot reuse the run's key"
    );

    let stored: Vec<u8> = database
        .connection()
        .query_one(
            Query::select()
                .column(IdempotencyRun::RequestHash)
                .from(IdempotencyRun::Table),
        )
        .await?
        .context("the batches must have a run")?
        .try_get_by_index(0)?;
    assert_eq!(
        stored, input_digest,
        "the run retains the client's exact digest bytes"
    );
    Ok(())
}

#[tokio::test]
async fn registration_rejects_reuse_and_oversized_batches() {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let mut first = bulk_registration(fixture.state.clock.now(), 0..1_000);
    let states = register(database, &first)
        .await
        .expect("a full batch fits within the per-call limit");
    assert_eq!(
        states.len(),
        1_000,
        "every item in a full batch is registered"
    );
    let mut oversized = bulk_registration(first.received_at, 0..1_001);
    oversized.call.tenant_id = Some(Uuid::now_v7());
    assert!(
        matches!(
            register(database, &oversized).await,
            Err(WriteError::Operation(IdempotencyError::TooManyItems))
        ),
        "the batch limit is checked before looking up the run"
    );

    first.items.truncate(1);
    let mut different_method = first.clone();
    different_method.call.method = "PATCH".into();
    let mut different_route = first.clone();
    different_route.call.route = "/v1/other-notes".into();
    let mut different_input = first.clone();
    different_input.input_digest =
        RequestDigest::of(&first.call, &TWO).expect("the fixture input can be digested");
    let mut different_space = first.clone();
    different_space.call.object_ids = vec![Uuid::now_v7()];
    for different in [
        different_method,
        different_route,
        different_input,
        different_space,
    ] {
        assert!(
            matches!(
                register(database, &different).await,
                Err(WriteError::Operation(IdempotencyError::KeyReused))
            ),
            "a later batch must bind the same command, input and default space"
        );
    }

    let router = notes_router(fixture.state.clone());
    created(call(router, note_request(NOTES, ACCOUNT, ONE)).await);
    let mut registration = bulk_registration(first.received_at, 0..1);
    registration.key = IdempotencyKey::parse(KEY).expect("the scenario uses a valid key");
    registration.call.tenant_id = None;
    registration.call.object_ids.clear();
    registration.input_digest = RequestDigest::of(&registration.call, &json!({"text": "one"}))
        .expect("the typed note can be serialized");
    assert!(
        matches!(
            register(database, &registration).await,
            Err(WriteError::Operation(IdempotencyError::KeyReused))
        ),
        "a single-write key cannot be reused in bulk"
    );
}

#[tokio::test]
async fn claim_item_replays_first_outcome_for_the_registered_target() {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let mut registration = bulk_registration(fixture.state.clock.now(), 3..6);
    let write = bulk_item_call(&registration, 3).await;
    assert!(
        matches!(claim(database, &write).await, Ok(ItemClaim::Refused)),
        "an item needs a prior registration"
    );
    registration.items[2].target_ids = None;
    registration
        .items
        .push(BulkItem::builder().item(3_u32).build());
    register(database, &registration)
        .await
        .expect("the first item targets are registered");

    let outcome = record_open_item(database, &write)
        .await
        .expect("the claim and outcome can commit together");

    for item in &mut registration.items {
        item.target_ids = Some(vec![Uuid::now_v7()]);
    }
    let repeated = register(database, &registration)
        .await
        .expect("duplicates resolve to the original registration");
    assert_eq!(
        repeated,
        [
            (3, ItemState::Done),
            (4, ItemState::Open),
            (5, ItemState::Refused),
            (3, ItemState::Done),
        ],
        "a repeated registration reads each item's first row"
    );
    assert!(
        matches!(claim(database, &write).await, Ok(ItemClaim::Recorded(saved)) if saved == outcome),
        "a replay answers the recorded status and IDs"
    );

    assert_item_mismatches(database, &registration, write).await;
}

#[expect(
    clippy::expect_used,
    reason = "a valid digest isolates the changed request"
)]
async fn assert_item_mismatches(
    database: &Database,
    registration: &BulkRegistration,
    write: ItemCall,
) {
    let mut changed_request = write;
    changed_request.digest = RequestDigest::of(&changed_request.call, &TWO)
        .expect("the changed item body can be digested");
    let mut moved_item = bulk_item_call(registration, 4).await;
    moved_item.target_ids = vec![Uuid::now_v7()];
    let mut refused = bulk_item_call(registration, 5).await;
    assert!(
        matches!(claim(database, &refused).await, Ok(ItemClaim::Refused)),
        "a destination refused at registration stays refused"
    );
    refused.call.tenant_id = Some(Uuid::now_v7());
    for (item, rationale) in [
        (
            changed_request,
            "a finished item binds its original request",
        ),
        (
            moved_item,
            "even an open item binds the targets as registered",
        ),
        (
            refused,
            "the tenant must match before an item's registration state is revealed",
        ),
    ] {
        assert!(
            matches!(
                claim(database, &item).await,
                Err(WriteError::Operation(IdempotencyError::KeyReused))
            ),
            "{rationale}"
        );
    }
}

#[tokio::test]
async fn claim_item_bounds_wait_and_restores_lock_timeout() {
    if backend() == Backend::Sqlite {
        return;
    }
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let registration = bulk_registration(fixture.state.clock.now(), 3..5);
    register(database, &registration)
        .await
        .expect("both items can be claimed");
    let write = bulk_item_call(&registration, 3).await;
    let other = bulk_item_call(&registration, 4).await;
    let holding = fixture
        .admin
        .begin()
        .await
        .expect("the lock outlives a bounded write");
    let setting = Func::cust(Alias::new("set_config")).args([
        "lock_timeout".into(),
        "1750ms".into(),
        true.into(),
    ]);
    holding
        .execute(&Query::select().expr(setting).to_owned())
        .await
        .expect("the transaction has its own lock budget");
    assert!(
        matches!(claim_item(&holding, &write).await, Ok(ItemClaim::Fresh(_))),
        "the first writer holds its item"
    );
    let setting = Func::cust(Alias::new("current_setting")).arg("lock_timeout");
    let restored: String = holding
        .query_one(&Query::select().expr(setting).to_owned())
        .await
        .expect("the transaction remains usable after a successful claim")
        .expect("the setting is visible in the transaction")
        .try_get_by_index(0)
        .expect("the setting is returned as text");
    assert_eq!(
        restored, "1750ms",
        "later statements use the transaction's prior lock budget"
    );

    record_open_item(database, &other)
        .await
        .expect("claiming one item leaves the rest of the run available");
    assert!(
        matches!(
            claim(database, &write).await,
            Err(WriteError::Operation(IdempotencyError::InProgress))
        ),
        "the claim answers in progress before the overall write deadline"
    );
    holding
        .rollback()
        .await
        .expect("the abandoned writer releases its claim");
    record_open_item(database, &write)
        .await
        .expect("a rolled-back claim leaves the item available");
}

#[tokio::test]
async fn retention_deletes_expired_records_and_counters() -> Result<()> {
    let expired = SystemTime::now() - EXPIRED_RECEIPT_AGE;
    let fixture = notes_database_at(expired).await;
    let database = &fixture.state.database;
    let router = notes_router(fixture.state.clone());
    created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    let registration = bulk_registration(expired, 0..2);
    assert_eq!(
        register(database, &registration).await?,
        open_items(0..2),
        "expired bulk runs can have children to sweep"
    );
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
    let runner = JobRunner::start(
        settings,
        jobs(retention_rules(&Config::default()), Arc::new(SystemClock)),
    )
    .await?;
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

#[tokio::test]
async fn claim_write_treats_key_as_fresh_when_expired_run_disappears() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let fixture = notes_database_at(SystemTime::now() - EXPIRED_RECEIPT_AGE).await;
    let router = notes_router(fixture.state.clone());
    let expired = created(call(router.clone(), note_request(NOTES, ACCOUNT, ONE)).await);
    fixture.state.clock.advance(EXPIRED_RECEIPT_AGE);
    remove_expired_run_after_conflict(&fixture.admin).await?;

    let answer = call(router.clone(), note_request(NOTES, ACCOUNT, TWO)).await;
    assert_eq!(
        answer.0,
        StatusCode::CREATED,
        "a key can own a fresh write once the expired run is gone"
    );
    let fresh = created(answer);
    assert_ne!(fresh, expired, "the fresh write owns a distinct outcome");
    let replay = created(call(router.clone(), note_request(NOTES, ACCOUNT, TWO)).await);
    assert_eq!(replay, fresh, "the new run keeps its first outcome");
    assert_count(&router, 2).await;
    Ok(())
}

const KEY: &str = "019afab0-c42b-7000-8000-000000000000";
const BULK_KEY: &str = "019afab0-c42b-7000-8000-000000000002";
const ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001a";
const OTHER_ACCOUNT: &str = "019afab0-c42b-7000-8000-00000000001b";
const BULK_TENANT: Uuid = uuid!("019afab0-c42b-7000-8000-00000000001c");
const BULK_SPACE: Uuid = uuid!("019afab0-c42b-7000-8000-00000000001d");
const NOTES: &str = "/v1/notes";
const ONE: &str = r#"{"text":"one"}"#;
const TWO: &str = r#"{"text":"two"}"#;
const KEY_AGE: Duration = Duration::from_secs(30 * 86_400);
const EXPIRED_RECEIPT_AGE: Duration = Duration::from_secs(31 * 86_400);
const FIXTURE_DEADLINE: Duration = Duration::from_secs(3);
const CURRENT_LIMIT_KEY: &str = "sign-in:current";
const EXPIRED_LIMIT_KEY: &str = "sign-in:expired";

#[derive(DeriveIden)]
enum IdempotencyRun {
    RequestHash,
    Table,
}

#[derive(DeriveIden)]
enum RateLimit {
    Key,
    Table,
}

fn open_items(indices: Range<u32>) -> Vec<(u32, ItemState)> {
    indices.map(|item| (item, ItemState::Open)).collect()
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
    clippy::disallowed_methods,
    reason = "SeaQuery has no statement trigger with a transition table"
)]
async fn remove_expired_run_after_conflict(admin: &impl ConnectionTrait) -> Result<(), DbErr> {
    admin
        .execute_unprepared(
            "CREATE FUNCTION remove_expired_run_after_conflict() RETURNS trigger
            LANGUAGE plpgsql AS $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM inserted_runs) THEN
                    DELETE FROM idempotency_run WHERE expires_at < clock_timestamp();
                END IF;
                RETURN NULL;
            END;
            $$;

            CREATE TRIGGER remove_expired_run_after_conflict AFTER INSERT ON idempotency_run
            REFERENCING NEW TABLE AS inserted_runs
            FOR EACH STATEMENT EXECUTE FUNCTION remove_expired_run_after_conflict();",
        )
        .await?;
    Ok(())
}

#[expect(
    clippy::expect_used,
    reason = "a valid bulk fixture is needed for the scenarios"
)]
fn bulk_registration(received_at: SystemTime, indices: Range<u32>) -> BulkRegistration {
    let account = ACCOUNT
        .parse::<Uuid>()
        .expect("the fixture account has a UUID");
    let call = RouteCall::builder()
        .method("POST")
        .route(NOTES)
        .tenant_id(BULK_TENANT)
        .object_ids(vec![BULK_SPACE])
        .build();
    BulkRegistration::builder()
        .caller(IdempotencyCaller::Account(account))
        .key(IdempotencyKey::parse(BULK_KEY).expect("the scenario uses a valid key"))
        .input_digest(RequestDigest::of(&call, &ONE).expect("the fixture input can be digested"))
        .call(call)
        .items(
            indices
                .map(|item| {
                    BulkItem::builder()
                        .item(item)
                        .target_ids(vec![BULK_SPACE])
                        .build()
                })
                .collect::<Vec<_>>(),
        )
        .received_at(received_at)
        .build()
}

#[expect(
    clippy::expect_used,
    reason = "each fixture claim uses its registered arguments"
)]
async fn bulk_item_call(registration: &BulkRegistration, item: u32) -> ItemCall {
    let call = RouteCall {
        object_ids: vec![],
        ..registration.call.clone()
    };
    ItemCall::builder()
        .caller(registration.caller)
        .key(registration.key)
        .item(extract_item(item).await)
        .digest(RequestDigest::route_only(&call).expect("the fixture call can be digested"))
        .call(call)
        .target_ids(vec![BULK_SPACE])
        .received_at(registration.received_at)
        .build()
}

#[expect(clippy::expect_used, reason = "a valid header must reach the handler")]
async fn extract_item(item: u32) -> IdempotencyItem {
    let router = Router::new()
        .route(
            "/inspection",
            post(async |item: Option<IdempotencyItem>| {
                item.map(Extension).ok_or(StatusCode::UNPROCESSABLE_ENTITY)
            }),
        )
        .layer(idempotency_layer());
    let request = Request::post("/inspection")
        .header("Idempotency-Item", item)
        .body(Body::empty())
        .expect("the fixture sends a valid item index");
    let response = router
        .oneshot(request)
        .await
        .expect("the in-process request reaches the route");
    *response
        .extensions()
        .get::<IdempotencyItem>()
        .expect("the item is validated before extraction")
}

async fn register(
    database: &Database,
    registration: &BulkRegistration,
) -> Result<Vec<(u32, ItemState)>, WriteError<IdempotencyError>> {
    database
        .write(async |tx| register_bulk_run(tx, registration).await)
        .await
}

async fn claim(
    database: &Database,
    call: &ItemCall,
) -> Result<ItemClaim, WriteError<IdempotencyError>> {
    database.write(async |tx| claim_item(tx, call).await).await
}

async fn record_open_item(
    database: &Database,
    call: &ItemCall,
) -> Result<RecordedOutcome, WriteError<IdempotencyError>> {
    let outcome = RecordedOutcome::builder()
        .status(201_u16)
        .result_ids(vec![Uuid::now_v7()])
        .build();
    database
        .write(async |tx| {
            let ItemClaim::Fresh(item) = claim_item(tx, call).await? else {
                return Err(
                    DbErr::Custom("only an open item can commit a new outcome".into()).into(),
                );
            };
            item.record(tx, &outcome).await
        })
        .await?;
    Ok(outcome)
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
    let key = IdempotencyKey::parse(KEY).unwrap();
    let proposal = Uuid::now_v7();
    let entry_id = Uuid::now_v7();
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/private")
        .tenant_id(BULK_TENANT)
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
async fn secret_write_refuses_bulk_runs() -> Result<()> {
    let fixture = notes_database().await;
    let database = &fixture.state.database;
    let registration = bulk_registration(fixture.state.clock.now(), 0..1);
    register(database, &registration).await?;
    let single = KeyedWrite::builder()
        .caller(registration.caller)
        .key(registration.key)
        .call(registration.call.clone())
        .digest(RequestDigest::route_only(&registration.call)?)
        .received_at(registration.received_at)
        .build();
    assert!(matches!(
        database
            .write(async |tx| claim_write(tx, &single).await)
            .await,
        Err(WriteError::Operation(IdempotencyError::KeyReused))
    ));
    let item_call = bulk_item_call(&registration, 0).await;
    let outcome = RecordedOutcome {
        status: 201_u16,
        result_ids: vec![Uuid::now_v7()],
        erasure_entry_id: Some(Uuid::now_v7()),
    };
    let rejected = database
        .write(async |tx| {
            let ItemClaim::Fresh(item) = claim_item(tx, &item_call).await? else {
                return Err(IdempotencyError::KeyReused);
            };
            let result = item.record(tx, &outcome).await;
            assert!(matches!(result, Err(IdempotencyError::Database(_))));
            Ok(())
        })
        .await;
    assert!(rejected.is_ok());
    assert!(matches!(
        claim(database, &item_call).await?,
        ItemClaim::Fresh(_)
    ));
    Ok(())
}

fn inspection_router() -> Router {
    Router::new()
        .route("/inspection", any(inspect_headers))
        .layer(idempotency_layer())
}

async fn inspect_headers(
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
) -> Json<Value> {
    Json(json!({
        "key": key.map(|value| value.get().to_string()),
        "item": item.map(IdempotencyItem::get)
    }))
}
