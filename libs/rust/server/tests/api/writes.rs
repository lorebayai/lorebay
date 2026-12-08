use std::fs;
use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use lorebay_auth::hash_password;
use lorebay_core::tenants_without_creator;
use lorebay_database::DatabaseOptions;
use lorebay_server::Server;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{
    ConnectionTrait, DbBackend, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};
use tower::ServiceExt;
use uuid::Uuid;

use crate::helpers::Fixture;

#[tokio::test]
async fn writes_succeed_through_the_server_on_both_backends() {
    let mut fixture = Fixture::new().await;
    let router = signed_in_server(&mut fixture).await;
    let token = sign_in(&router).await;
    let (status, body) = create_space(&router, &token).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], "Bounded team");
    drop(router);
    fixture.close().await;
}

#[tokio::test]
async fn write_held_past_the_bound_answers_timeout() {
    let mut fixture = Fixture::new().await;
    let router = signed_in_server(&mut fixture).await;
    let token = sign_in(&router).await;
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let holder = options.connect_for_migrations().await.unwrap();
    let transaction = holder
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    if holder.get_database_backend() == DbBackend::Postgres {
        let orgs = tenants_without_creator(&transaction).await.unwrap();
        assert_eq!(orgs.len(), 1);
        transaction
            .query_all(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("space_tenant"))
                    .and_where(Expr::col(Alias::new("id")).eq(orgs[0].id.parse::<Uuid>().unwrap()))
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
    }
    let started = Instant::now();
    let (status, body) = timeout(Duration::from_secs(3), create_space(&router, &token))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "server.timeout");
    assert!(started.elapsed() < Duration::from_secs(3));
    transaction.rollback().await.unwrap();
    holder.close().await.unwrap();
    drop(router);
    fixture.close().await;
}

async fn signed_in_server(fixture: &mut Fixture) -> Router {
    let users = fixture.directory.path().join("users.json");
    fs::write(&users, json!([{"username":"alice", "password_hash":hash_password("test-password").unwrap().expose()}]).to_string()).unwrap();
    fixture.config.users_file = Some(users);
    Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap()
}

async fn sign_in(router: &Router) -> String {
    let (status, body) = request(
        router,
        "/api/v1/sign-in",
        json!({"username":"alice", "password":"test-password"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["access_token"].as_str().unwrap().to_owned()
}

async fn create_space(router: &Router, token: &str) -> (StatusCode, Value) {
    request(
        router,
        "/api/v1/namespaces/team/spaces",
        json!({"name":"Bounded team", "summary":"Bounded writes"}),
        Some(token),
    )
    .await
}

async fn request(
    router: &Router,
    path: &str,
    body: Value,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::post(path)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}
