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
    "/v1/agents",
    "/v1/users",
    "/v1/device-sign-in-request",
    "/v1/device-sign-in-decision",
    "/v1/authorization-request",
    "/v1/authorization-decision",
    "/v1/sign-in",
    "/v1/spaces",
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
    for (listener, path) in [
        (Listener::Public, ""),
        (Listener::Public, "/"),
        (Listener::Public, "docs"),
        (Listener::Public, "/docs/"),
        (Listener::Public, "/api/v{version}/ref"),
        (Listener::Internal, "/api/v{version}/ref"),
        (Listener::Public, "/v1/sp{ending}"),
        (Listener::Public, "/v1/ref/{*rest}"),
        (Listener::Public, "/v1/ref/{id*part}"),
    ] {
        let mut host = route(path);
        host.listener = listener;
        let mut config = fixture.config.clone();
        config.data_directory = fixture.directory.path().join("refused");
        let error = Server::builder(config)
            .routes(vec![host])
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<ServerError>(), Some(ServerError::InvalidRoutePath { path: invalid }) if invalid == path)
        );
        assert!(error.to_string().contains(path));
        assert!(!fixture.directory.path().join("refused").exists());
    }
    let host = Server::builder(fixture.config.clone())
        .routes(vec![route("/v1/ref/{id}")])
        .build()
        .await
        .unwrap();
    drop(host);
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
                    .uri(if path.starts_with("/v1/") {
                        format!("/api{path}")
                    } else {
                        path.to_owned()
                    })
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
        assert_collision(&fixture, route(path), None).await;
    }
    assert_collision(&fixture, route("/oauth"), Some("/oauth/")).await;
    assert_collision(&fixture, route("/v1"), Some("/v1/")).await;
    assert_collision(&fixture, route("/v1/spaces/x"), Some("/v1/spaces")).await;
    for listener in [Listener::Public, Listener::Internal] {
        for path in ["/api", "/api/v1", "/api/v1/spaces", "/api/v1/ref"] {
            let mut host = route(path);
            host.listener = listener;
            assert_collision(&fixture, host, Some("/api/v1")).await;
        }
    }
    let host = Server::builder(fixture.config.clone())
        .routes(vec![route("/v1/ref")])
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

async fn assert_collision(fixture: &Fixture, mut host: HostRoute, expected: Option<&str>) {
    let path = host.path;
    host.router = Router::new().route("/", get(|| async { "pong" }));
    let mut config = fixture.config.clone();
    config.data_directory = fixture.directory.path().join("refused");
    let error = Server::builder(config)
        .routes(vec![host])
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
    assert!(!fixture.directory.path().join("refused").exists());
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
    assert!(error.to_string().contains("lease key 1 in class 123"));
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
