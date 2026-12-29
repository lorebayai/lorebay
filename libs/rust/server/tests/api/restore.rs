use std::fs::{self, File, FileTimes};
use std::net::SocketAddr;
use std::time::UNIX_EPOCH;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use lorebay_database::{Backend, Database, DatabaseOptions};
use lorebay_jobs::ProcessRole;
use lorebay_server::{Server, ServerCommand};
use lorebay_storage::{BlobStoreKind, S3Config, current_restore};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use tokio::net::TcpListener;
use tokio::task::yield_now;
use tokio::time::timeout;
use tower::ServiceExt;

use crate::STARTUP_TIMEOUT;
use crate::helpers::{Fixture, host_job};
use crate::listeners::{configure, request, serve};

#[tokio::test]
async fn restore_detects_only_a_store_ahead_of_the_database() {
    let mut active = Fixture::new().await;
    let mut restored = Fixture::new().await;
    configure(&mut active.config);
    restored.config.storage.path = Some(active.directory.path().join("blobs"));
    let marks = active.directory.path().join("blobs/lorebay/marks");
    observe_sqlite_mark_commits(&active).await;
    let (running, _) = serve(Server::builder(active.config.clone())).await;
    timeout(STARTUP_TIMEOUT, async {
        while !fs::read_dir(&marks).is_ok_and(|mut entries| entries.next().is_some()) {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_durable_sqlite_mark(&active).await;
    assert_accepting_requests(&active).await;
    running.abort();
    let _ = running.await;
    assert_accepting_requests(&active).await;

    advance_sequence(&active).await;
    assert_accepting_requests(&active).await;

    let router = Server::builder(restored.config.clone())
        .build()
        .await
        .unwrap();
    let response = router.oneshot(discovery()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let database = connect(&restored).await;
    assert!(current_restore(&database).await.unwrap().is_some());
    database.connection().clone().close().await.unwrap();
    restored.close().await;
    active.close().await;
}

#[tokio::test]
async fn restore_unlistable_marks_exits_so_the_service_manager_can_retry() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.capacity.advanced.retry_after.outage = Some("1s".into());
    fixture.config.capacity.advanced.shutdown.drain = Some("100ms".into());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    fixture.config.storage.blob_store = BlobStoreKind::S3;
    fixture.config.storage.s3 = S3Config::builder()
        .bucket("restore-marks".to_owned())
        .endpoint(format!("http://{}", listener.local_addr().unwrap()))
        .region("us-east-1".to_owned())
        .access_key_id("example".to_owned())
        .secret_access_key("example".to_owned())
        .build();
    let endpoint = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(async || StatusCode::FORBIDDEN),
        )
        .await
        .unwrap();
    });
    let (running, _) = serve(
        Server::builder(fixture.config.clone())
            .initialize(|_| panic!("startup initialized while marks could not be listed")),
    )
    .await;
    let error = timeout(STARTUP_TIMEOUT, running)
        .await
        .expect("startup did not exit to retry restore mark listing")
        .unwrap()
        .unwrap_err();
    assert!(
        error.to_string().contains("could not list restore marks"),
        "{error:#}"
    );
    endpoint.abort();
    let _ = endpoint.await;
    fixture.close().await;
}

#[tokio::test]
async fn restore_held_server_only_answers_health_and_leaves_files_alone() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let root = fixture.directory.path().join("blobs/lorebay");
    let marks = root.join("marks");
    fs::create_dir_all(&marks).unwrap();
    let mark = marks.join("00000000000000000001");
    advance_sequence(&fixture).await;
    fs::write(&mark, []).unwrap();
    let orphan = root.join("newer");
    fs::write(&orphan, b"saved after the restore point").unwrap();
    File::open(&orphan)
        .unwrap()
        .set_times(FileTimes::new().set_modified(UNIX_EPOCH))
        .unwrap();
    for command in ["hold", "status"] {
        let command = ServerCommand::try_parse_from(["lorebayd", "restore", command]).unwrap();
        Server::builder(fixture.config.clone())
            .command(command)
            .run()
            .await
            .unwrap();
    }
    let job = host_job("host.restore_witness", ProcessRole::Work, 1, |_| Ok(()));
    let (running, (public, internal, render)) = serve(
        Server::builder(fixture.config.clone())
            .mcp_server_name("Example Lorebay")
            .initialize(|_| panic!("held server initialized accounts"))
            .jobs(vec![job]),
    )
    .await;
    for address in [public.unwrap(), internal, render.unwrap()] {
        assert_held(address).await;
    }
    let database = connect(&fixture).await;
    let leases = database
        .connection()
        .query_all(
            Query::select()
                .column(Alias::new("job"))
                .from(Alias::new("job_lease")),
        )
        .await
        .unwrap();
    assert!(leases.is_empty());
    assert_eq!(fs::read(&orphan).unwrap(), b"saved after the restore point");
    assert_eq!(fs::read_dir(&marks).unwrap().count(), 1);
    assert!(mark.exists());
    database.connection().clone().close().await.unwrap();
    running.abort();
    let _ = running.await;
    fixture.close().await;
}

async fn assert_held(address: SocketAddr) {
    assert!(
        request(address, "GET", "/readyz", "")
            .await
            .starts_with("HTTP/1.1 200")
    );
    let response = request(address, "POST", "/callback", "").await;
    assert!(response.starts_with("HTTP/1.1 503"), "{response}");
    assert!(response.contains("server.restored"), "{response}");
    assert!(
        response.contains("Example Lorebay was put back"),
        "{response}"
    );
    assert!(response.contains("retry-after: 5"), "{response}");
}

async fn assert_accepting_requests(fixture: &Fixture) {
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let response = router.oneshot(discovery()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

fn discovery() -> Request<Body> {
    Request::builder()
        .uri("/api/v1/discovery")
        .body(Body::empty())
        .unwrap()
}

async fn advance_sequence(fixture: &Fixture) {
    let database = connect(fixture).await;
    database
        .write(async |tx| {
            let seq = Alias::new("seq");
            tx.execute(
                Query::update()
                    .table(Alias::new("restore_state"))
                    .value(seq.clone(), Expr::col(seq).add(1)),
            )
            .await
        })
        .await
        .unwrap();
    database.connection().clone().close().await.unwrap();
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot create a SQLite trigger"
)]
async fn observe_sqlite_mark_commits(fixture: &Fixture) {
    let database = connect(fixture).await;
    if database.backend() == Backend::Sqlite {
        database
            .connection()
            .execute_unprepared(
                "CREATE TABLE restore_sync (mode INTEGER);\
                 CREATE TRIGGER record_restore_sync AFTER UPDATE OF marked_at ON restore_state \
                 BEGIN INSERT INTO restore_sync SELECT synchronous FROM pragma_synchronous; END;",
            )
            .await
            .unwrap();
    }
    database.connection().clone().close().await.unwrap();
}

async fn assert_durable_sqlite_mark(fixture: &Fixture) {
    let database = connect(fixture).await;
    if database.backend() == Backend::Sqlite {
        for (table, column, expected) in [
            ("restore_sync", "mode", 2),
            ("pragma_synchronous", "synchronous", 1),
        ] {
            let row = database
                .connection()
                .query_one(
                    Query::select()
                        .column(Alias::new(column))
                        .from(Alias::new(table)),
                )
                .await
                .unwrap()
                .expect("missing SQLite synchronous measurement");
            assert_eq!(row.try_get::<i32>("", column).unwrap(), expected, "{table}");
        }
    }
    database.connection().clone().close().await.unwrap();
}

async fn connect(fixture: &Fixture) -> Database {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    Database::connect(&options).await.unwrap()
}

#[tokio::test]
async fn restore_release_rejects_wrong_hold_id_and_finishes_after_interruption() {
    use lorebay_storage::restore_released_at;
    use uuid::Uuid;

    let (fixture, database, hold_id) = prepare_held_server().await;
    let session_id = seed_restore_session(&database).await;
    let wrong = Uuid::now_v7().to_string();
    assert!(
        run_restore_cmd(&fixture, &["release", &wrong])
            .await
            .is_err()
    );
    assert_eq!(
        current_restore(&database).await.unwrap().unwrap().id,
        hold_id
    );
    assert_eq!(session_end_reason(&database, session_id).await, None);

    interrupt_release(&database, hold_id).await;
    assert!(current_restore(&database).await.unwrap().is_some());
    assert_eq!(session_end_reason(&database, session_id).await, None);
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    assert_eq!(
        router.oneshot(discovery()).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    let id_text = hold_id.to_string();
    run_restore_cmd(&fixture, &["release", &id_text])
        .await
        .unwrap();
    assert!(current_restore(&database).await.unwrap().is_none());
    let released_at = restore_released_at(database.connection()).await.unwrap();
    assert!(released_at.is_some());
    assert_eq!(
        session_end_reason(&database, session_id).await.as_deref(),
        Some("restored")
    );
    run_restore_cmd(&fixture, &["release", &id_text])
        .await
        .unwrap();
    assert_eq!(
        restore_released_at(database.connection()).await.unwrap(),
        released_at
    );
    assert_accepting_requests(&fixture).await;
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn restore_release_refreshes_stale_hold_and_publishes_next_mark() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let marks = fixture.directory.path().join("blobs/lorebay/marks");
    fs::create_dir_all(&marks).unwrap();
    let database = connect(&fixture).await;
    set_sequence(&database, 4).await;
    run_restore_cmd(&fixture, &["hold"]).await.unwrap();
    let stale_id = current_restore(&database).await.unwrap().unwrap().id;
    fs::write(marks.join("00000000000000000009"), []).unwrap();
    let stale_text = stale_id.to_string();
    assert!(
        run_restore_cmd(&fixture, &["release", &stale_text])
            .await
            .is_err()
    );
    let refreshed_id = current_restore(&database).await.unwrap().unwrap().id;
    assert_ne!(refreshed_id, stale_id);
    let refreshed_text = refreshed_id.to_string();
    run_restore_cmd(&fixture, &["release", &refreshed_text])
        .await
        .unwrap();
    assert!(marks.join("00000000000000000010").exists());
    assert_accepting_requests(&fixture).await;
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn interrupt_release(database: &Database, hold_id: uuid::Uuid) {
    use lorebay_storage::begin_release;
    use std::time::{Duration, SystemTime};
    begin_release(
        database,
        hold_id,
        None,
        (SystemTime::now(), Duration::from_secs(35 * 86_400)),
        None,
    )
    .await
    .unwrap();
}

async fn set_sequence(database: &Database, seq: i64) {
    database
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(Alias::new("restore_state"))
                    .value(Alias::new("seq"), seq),
            )
            .await
        })
        .await
        .unwrap();
}

async fn prepare_held_server() -> (Fixture, Database, uuid::Uuid) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let marks = fixture.directory.path().join("blobs/lorebay/marks");
    fs::create_dir_all(&marks).unwrap();
    advance_sequence(&fixture).await;
    fs::write(marks.join("00000000000000000001"), []).unwrap();
    run_restore_cmd(&fixture, &["hold"]).await.unwrap();
    let database = connect(&fixture).await;
    let hold_id = current_restore(&database).await.unwrap().unwrap().id;
    (fixture, database, hold_id)
}

async fn run_restore_cmd(fixture: &Fixture, args: &[&str]) -> anyhow::Result<()> {
    let mut full = vec!["lorebayd", "restore"];
    full.extend_from_slice(args);
    let command = ServerCommand::try_parse_from(full).unwrap();
    Server::builder(fixture.config.clone())
        .command(command)
        .run()
        .await
}

async fn seed_restore_session(database: &Database) -> uuid::Uuid {
    use chrono::Utc;
    use uuid::Uuid;
    let now = Utc::now().fixed_offset();
    let (account, session_id) = (insert_restore_account(database, now).await, Uuid::now_v7());
    database
        .write(async |tx| {
            tx.execute(
                Query::insert()
                    .into_table(Alias::new("session"))
                    .columns(
                        [
                            "id",
                            "account_id",
                            "method",
                            "device_hash",
                            "new_device",
                            "signed_in_at",
                            "last_used_at",
                        ]
                        .map(Alias::new),
                    )
                    .values_panic([
                        session_id.into(),
                        account.into(),
                        "password".into(),
                        "dev".into(),
                        false.into(),
                        now.into(),
                        now.into(),
                    ]),
            )
            .await
        })
        .await
        .unwrap();
    session_id
}

async fn insert_restore_account(
    database: &Database,
    now: chrono::DateTime<chrono::FixedOffset>,
) -> uuid::Uuid {
    use uuid::Uuid;
    let (account, tenant) = (Uuid::now_v7(), Uuid::now_v7());
    database
        .write(async |tx| {
            tx.execute(
                Query::insert()
                    .into_table(Alias::new("space_tenant"))
                    .columns(["id", "name", "slug", "created_at"].map(Alias::new))
                    .values_panic([
                        tenant.into(),
                        "Restore".into(),
                        "restore".into(),
                        now.into(),
                    ]),
            )
            .await?;
            tx.execute(
                Query::insert()
                    .into_table(Alias::new("account"))
                    .columns(
                        [
                            "id",
                            "namespace_tenant_id",
                            "name",
                            "time_zone",
                            "signed_in_before",
                            "display_revision",
                            "created_at",
                            "updated_at",
                        ]
                        .map(Alias::new),
                    )
                    .values_panic([
                        account.into(),
                        tenant.into(),
                        "Alice".into(),
                        "UTC".into(),
                        true.into(),
                        0_i64.into(),
                        now.into(),
                        now.into(),
                    ]),
            )
            .await
        })
        .await
        .unwrap();
    account
}

async fn session_end_reason(database: &Database, session_id: uuid::Uuid) -> Option<String> {
    database
        .connection()
        .query_one(
            Query::select()
                .column(Alias::new("end_reason"))
                .from(Alias::new("session"))
                .and_where(Expr::col(Alias::new("id")).eq(session_id)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}
