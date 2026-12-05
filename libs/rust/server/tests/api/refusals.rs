use std::env;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode};
use lorebay_notifications::core_types;
use lorebay_server::{HostRoute, Listener, Server, ServerError};
use lorebay_storage::purge_functions;
use serde_json::Value;
use tower::ServiceExt;

use crate::helpers::Fixture;

const MOUNTED_PATHS: &[&str] = &[
    "/api/v1/agents",
    "/api/v1/users",
    "/api/v1/device-sign-in-request",
    "/api/v1/device-sign-in-decision",
    "/api/v1/authorization-request",
    "/api/v1/authorization-decision",
    "/api/v1/sign-in",
    "/api/v1/spaces",
    "/oauth/authorize",
    "/oauth/token",
    "/oauth/device",
    "/oauth/device/verify",
    "/oauth/register",
    "/.well-known/oauth-authorization-server",
    "/mcp",
    "/.well-known/oauth-protected-resource/mcp",
    "/files/probe",
    "/healthz",
    "/readyz",
];

fn route(path: &'static str) -> HostRoute {
    HostRoute::builder()
        .listener(Listener::Public)
        .path(path)
        .router(Router::new().route("/ping", get(|| async { "pong" })))
        .build()
}

#[tokio::test]
async fn invalid_host_route_path_fails_startup_with_its_path() {
    let fixture = Fixture::new().await;
    for path in ["", "/", "docs", "/docs/"] {
        let error = Server::builder(fixture.config.clone())
            .routes(vec![route(path)])
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<ServerError>(), Some(ServerError::InvalidRoutePath { path: invalid }) if invalid == path)
        );
        assert!(error.to_string().contains(path));
    }
    fixture.close().await;
}

#[tokio::test]
async fn duplicate_route_fails_startup_with_its_name() {
    let fixture = Fixture::new().await;
    for (first, second) in [("/docs", "/docs"), ("/docs", "/docs/a")] {
        let error = Server::builder(fixture.config.clone())
            .routes(vec![route(first), route(second)])
            .build()
            .await
            .unwrap_err();
        match error.downcast_ref::<ServerError>().unwrap() {
            ServerError::DuplicateRoute { path } => {
                assert_eq!(first, second);
                assert_eq!(path, first);
            }
            ServerError::OverlappingRoutes {
                first: a,
                second: b,
            } => {
                assert_ne!(first, second);
                assert_eq!(a, first);
                assert_eq!(b, second);
            }
            other => panic!("unexpected error: {other}"),
        }
        assert!(error.to_string().contains(first));
        assert!(error.to_string().contains(second));
    }
    let router = Server::builder(fixture.config.clone())
        .routes(vec![route("/do"), route("/docs")])
        .build()
        .await
        .unwrap();
    drop(router);
    fixture.close().await;
}

#[tokio::test]
async fn host_route_outside_reserved_roots_fails_startup_with_its_path() {
    let fixture = Fixture::new().await;
    let error = Server::builder(fixture.config.clone())
        .routes(vec![route("/team")])
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostRouteOutsideReservedRoots { path }) if path == "/team")
    );
    assert!(error.to_string().contains("/team"));
    fixture.close().await;
}

#[tokio::test]
async fn host_route_colliding_with_an_oss_route_fails_startup_with_its_path() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    let fixture = Fixture::new().await;
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    for &path in MOUNTED_PATHS {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), 65536).await.unwrap();
        assert_ne!(
            serde_json::from_slice::<Value>(&body)
                .ok()
                .map(|value| value["code"].clone()),
            Some(Value::from("http.not_found")),
            "{path}"
        );
        assert_collision(&fixture, path, None).await;
    }
    assert_collision(&fixture, "/oauth", Some("/oauth/")).await;
    assert_collision(&fixture, "/api/v1/spaces/x", Some("/api/v1/spaces")).await;
    let host = Server::builder(fixture.config.clone())
        .routes(vec![route("/api/v1/ref")])
        .build()
        .await
        .unwrap();
    let response = host
        .oneshot(
            Request::get("/api/v1/ref/ping")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    drop(router);
    fixture.close().await;
}

async fn assert_collision(fixture: &Fixture, path: &'static str, expected: Option<&str>) {
    let error = Server::builder(fixture.config.clone())
        .routes(vec![route(path)])
        .build()
        .await
        .unwrap_err();
    match error.downcast_ref::<ServerError>().unwrap() {
        ServerError::HostRouteCollidesWithOssRoute {
            path: actual,
            oss_route,
        } => {
            assert_eq!(actual, path);
            if let Some(expected) = expected {
                assert!(oss_route.starts_with(expected));
            }
            assert!(error.to_string().contains(oss_route));
        }
        other => panic!("unexpected error: {other}"),
    }
    assert!(error.to_string().contains(path));
}

#[tokio::test]
async fn duplicate_job_fails_startup_with_its_key() {
    let fixture = Fixture::new().await;
    let jobs: Vec<Arc<dyn Job>> = vec![
        Arc::new(HostJob("ref.job", 1)),
        Arc::new(HostJob("ref.job", 2)),
    ];
    let error = Server::builder(fixture.config.clone())
        .jobs(jobs)
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::DuplicateJob { key }) if key == "ref.job")
    );
    assert!(error.to_string().contains("ref.job"));
    let jobs: Vec<Arc<dyn Job>> = vec![
        Arc::new(HostJob("ref.one", 1)),
        Arc::new(HostJob("ref.two", 1)),
    ];
    let error = Server::builder(fixture.config.clone())
        .jobs(jobs)
        .build()
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ServerError>(),
        Some(ServerError::DuplicateLeaseKey { class: 123, key: 1 })
    ));
    assert!(error.to_string().contains("123"));
    assert!(error.to_string().contains('1'));
    fixture.close().await;
}

#[tokio::test]
async fn duplicate_notification_type_fails_startup_with_its_key() {
    let fixture = Fixture::new().await;
    let declaration = core_types().remove(0);
    let key = declaration.key.clone();
    let error = Server::builder(fixture.config.clone())
        .notification_types(vec![declaration])
        .build()
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ServerError>(),
        Some(ServerError::NotificationType(_))
    ));
    assert!(error.to_string().contains(&key));
    fixture.close().await;
}

#[tokio::test]
async fn duplicate_purge_function_fails_startup_with_its_scope_kind_and_cause() {
    let fixture = Fixture::new().await;
    let function = purge_functions().remove(0);
    let scope = format!("{:?}", function.scope_kind());
    let cause = format!("{:?}", function.cause());
    let name = function.name();
    let error = Server::builder(fixture.config.clone())
        .purge_functions(vec![function])
        .build()
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ServerError>(),
        Some(ServerError::DuplicatePurgeFunction { .. })
    ));
    for item in [&scope, &cause, name] {
        assert!(error.to_string().contains(item));
    }
    fixture.close().await;
}

struct HostJob(&'static str, i32);

impl Job for HostJob {
    fn key(&self) -> &str {
        self.0
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(LeaseKey::in_class(123, self.1))
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            context.stopped().await;
            Ok(())
        })
    }
}
