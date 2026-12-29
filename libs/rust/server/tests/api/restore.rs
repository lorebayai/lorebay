use std::fs::{self, File, FileTimes};
use std::net::SocketAddr;
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_jobs::ProcessRole;
use lorebay_server::{Server, ServerCommand};
use lorebay_storage::current_restore;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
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
    let (running, _) = serve(Server::builder(active.config.clone())).await;
    timeout(STARTUP_TIMEOUT, async {
        while !fs::read_dir(&marks).is_ok_and(|mut entries| entries.next().is_some()) {
            yield_now().await;
        }
    })
    .await
    .unwrap();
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

async fn connect(fixture: &Fixture) -> Database {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    Database::connect(&options).await.unwrap()
}
