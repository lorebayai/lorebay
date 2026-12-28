use std::collections::BTreeMap;
use std::fs::{self, File};
use std::str::from_utf8;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::FromRef;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, default_account_store};
use lorebay_config::{Checks, SectionSources, SectionsError, load_sections};
use lorebay_core::{
    HostRequestKind, KindDecision, KindDecisionAsk, Refusal, RequestForm, RouteAsk, Write,
    moment_fact_purge_functions, personal_context_purge_function,
};
use lorebay_jobs::{Job, ProcessRole};
use lorebay_notifications::{NotifierAdapter, core_types};
use lorebay_problem::ErrorCode;
use lorebay_server::{HostRoute, Listener, Server, ServerCommand, ServerConfig, ServerError};
use lorebay_storage::{StorageError, purge_functions};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::helpers::{Fixture, TEST_HASH_KEY, host_job, write_users_file};

const MOUNTED_PATHS: &[&str] = &[
    "/v1/discovery",
    "/v1/me/notification-settings",
    "/v1/namespaces/team",
    "/v1/sign-in",
    "/oauth/token",
    "/oauth/device",
    "/oauth/jwks",
    "/oauth/register",
    "/.well-known/oauth-authorization-server",
    "/mcp/team/00000000-0000-7000-8000-000000000001",
    "/.well-known/oauth-protected-resource/mcp/team/00000000-0000-7000-8000-000000000001",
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
async fn initializer_binds_host_route_before_build_serves_requests() {
    let fixture = Fixture::new().await;
    let tenant = Arc::new(OnceLock::new());
    let route_tenant = tenant.clone();
    let host = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref")
        .router(Router::new().route(
            "/org",
            get(move || {
                let tenant = route_tenant.clone();
                async move { tenant.get().cloned().ok_or(StatusCode::SERVICE_UNAVAILABLE) }
            }),
        ))
        .build();
    let router = Server::builder(fixture.config.clone())
        .routes(vec![host])
        .initialize(move |state| {
            let auth = AuthState::from_ref(state);
            let id = auth
                .org_tenant
                .get()
                .expect("bootstrap org already initialized");
            tenant.set(id.to_owned()).expect("initializer runs once");
            Ok(())
        })
        .build()
        .await
        .unwrap();
    let response = router
        .oneshot(Request::get("/api/v1/ref/org").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    assert!(Uuid::parse_str(from_utf8(&body).unwrap()).is_ok());
    fixture.close().await;
}

#[tokio::test]
async fn initializer_error_refuses_build_and_run_and_closes_database() {
    let mut fixture = Fixture::new().await;
    fixture.config.listen_address = "127.0.0.1:0".parse().unwrap();
    fixture.config.internal_listen_address = Some("127.0.0.1:0".parse().unwrap());
    fixture.config.render_listen_address = Some("127.0.0.1:0".parse().unwrap());
    for run in [false, true] {
        let database = Arc::new(OnceLock::new());
        let initialized = database.clone();
        let builder = Server::builder(fixture.config.clone())
            .command(ServerCommand::Serve)
            .initialize(move |state| {
                initialized
                    .set(AuthState::from_ref(state).database)
                    .unwrap();
                anyhow::bail!("host adapter refused initialization")
            });
        let error = if run {
            builder.run().await.unwrap_err()
        } else {
            builder.build().await.unwrap_err()
        };
        assert!(
            error
                .to_string()
                .contains("host adapter refused initialization"),
            "{error:#}"
        );
        let database = database
            .get()
            .expect("initializer received opened database");
        assert!(
            database.connection().ping().await.is_err(),
            "startup refusal must close the shared pool"
        );
    }
    fixture.close().await;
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
        (Listener::Public, "/help/:id"),
        (Listener::Internal, "/v1/ref/*rest"),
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
    let mut config = fixture.config.clone();
    config.bases.api = Some("http://127.0.0.1:8080/v2".into());
    config.data_directory = fixture.directory.path().join("refused");
    for path in [
        "/v2/v1/namespaces",
        "/v2/v1/namespaces/child",
        "/v2",
        "/previews/host",
    ] {
        let error = Server::builder(config.clone())
            .routes(vec![route(path)])
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<ServerError>(), Some(ServerError::HostRouteCollidesWithOssRoute { path: actual, .. }) if actual == path)
        );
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
    for run in [false, true] {
        let mut config = fixture.config.clone();
        config.data_directory = fixture.directory.path().join("unregistered-document");
        let document = serde_json::from_value(
            json!({"openapi":"3.1.0","info":{"title":"Host","version":"1"},
            "paths":{"/v1/unknown":{"get":{"responses":{"200":{"description":"unknown"}}}}}}),
        )
        .unwrap();
        let builder = Server::builder(config.clone())
            .openapi(document)
            .command(ServerCommand::Serve);
        let error = if run {
            builder.run().await.unwrap_err()
        } else {
            builder.build().await.unwrap_err()
        };
        assert!(
            matches!(error.downcast_ref::<ServerError>(),Some(ServerError::UnregisteredOpenApiPath{path}) if path == "/v1/unknown")
        );
        assert!(!config.data_directory.exists());
    }
    fixture.close().await;
}

#[tokio::test]
async fn host_route_colliding_with_an_oss_route_fails_startup_with_its_path() {
    let fixture = Fixture::new().await;
    assert_discovery_host_collision(&fixture).await;
    let server = Server::builder(fixture.config.clone());
    let router = server.build().await.unwrap();
    for &path in MOUNTED_PATHS {
        let public_path = public_mount_path(path);
        let response = router
            .clone()
            .oneshot(Request::options(public_path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), 65536).await.unwrap();
        assert_ne!(
            serde_json::from_slice::<Value>(&body)
                .ok()
                .map(|value| value["code"].clone()),
            Some(Value::from("not_found.generic")),
            "{path}"
        );
        assert_collision(&fixture, route(path), None).await;
    }
    assert_collision(&fixture, route("/oauth"), Some("/oauth/")).await;
    assert_collision(&fixture, route("/v1"), Some("/v1/")).await;
    assert_collision(&fixture, route("/v1/me/device-requests"), None).await;
    assert_collision(&fixture, route("/v1/server/accounts"), None).await;
    assert_collision(&fixture, route("/sign-in/code"), None).await;
    assert_collision(&fixture, route("/oauth/authorize"), None).await;
    for listener in [Listener::Public, Listener::Internal] {
        for path in ["/api", "/api/v1", "/api/v1/spaces", "/api/v1/ref"] {
            let mut host = route(path);
            host.listener = listener;
            assert_collision(&fixture, host, Some("/api/v1")).await;
        }
    }
    let mut split = fixture.config.clone();
    split.bases = serde_json::from_value(json!({"web":"https://lorebay.test", "api":"https://lorebay.test/mcp", "mcp":"https://mcp.lorebay.test"})).unwrap();
    for (config, host_path, request_path) in [
        (fixture.config.clone(), "/v1/ref", "/api/v1/ref/ping"),
        (split.clone(), "/v1/ref", "/mcp/v1/ref/ping"),
        (
            split,
            "/v1/namespaces/{namespace}/ref",
            "/mcp/v1/namespaces/team/ref/ping",
        ),
    ] {
        let host = Server::builder(config)
            .routes(vec![route(host_path)])
            .build()
            .await
            .unwrap();
        let request = Request::get(request_path).header("host", "lorebay.test");
        let response = host
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(to_bytes(response.into_body(), 65536).await.unwrap(), "pong");
    }
    drop(router);
    fixture.close().await;
}

fn public_mount_path(path: &str) -> String {
    if path.starts_with("/v1/")
        || matches!(
            path,
            "/oauth/token" | "/oauth/device" | "/oauth/jwks" | "/oauth/register"
        )
    {
        format!("/api{path}")
    } else if path == "/.well-known/oauth-authorization-server" {
        format!("{path}/api")
    } else {
        path.to_owned()
    }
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
    let mut fixture = Fixture::new().await;
    fixture.config.data_directory = fixture.directory.path().join("duplicate-job");
    let jobs: Vec<Arc<dyn Job>> = vec![
        host_job("ref.job", ProcessRole::Work, 1, |_| Ok(())),
        host_job("ref.job", ProcessRole::Work, 2, |_| Ok(())),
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
    assert!(!fixture.config.data_directory.exists());
    fixture.config.data_directory = fixture.directory.path().join("duplicate-lease");
    let jobs: Vec<Arc<dyn Job>> = vec![
        host_job("ref.one", ProcessRole::Work, 1, |_| Ok(())),
        host_job("ref.two", ProcessRole::Work, 1, |_| Ok(())),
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
    assert!(!fixture.config.data_directory.exists());
    fixture.config.data_directory = fixture.directory.path().join("duplicate-built-in");
    let key = lorebay_core::jobs().remove(0).key().to_owned();
    let error = Server::builder(fixture.config.clone())
        .jobs(vec![host_job(
            key.clone(),
            ProcessRole::Work,
            3,
            |_| Ok(()),
        )])
        .build()
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), format!("duplicate job {key}"));
    assert!(!fixture.config.data_directory.exists());
    fixture.close().await;
}

async fn assert_core_message_id_refused(config: ServerConfig, declared: ErrorCode) {
    let error = Server::builder(config)
        .problem_codes(vec![declared])
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(), Some(ServerError::MessageCatalog { faults }) if faults.contains("not-found-generic"))
    );
}

#[tokio::test]
async fn duplicate_notification_type_or_problem_code_fails_startup_with_its_key() {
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
    let declared = |code| ErrorCode {
        code,
        status: 409,
        title: "Conflict",
        exit_code: 1,
    };
    let mut config = fixture.config.clone();
    config.data_directory = fixture.directory.path().join("refused");
    for code in [
        "not_found.generic",
        "notifications.taken",
        "bot_check.failed",
        "export.taken",
    ] {
        let core = Server::builder(config.clone())
            .problem_codes(vec![declared(code)])
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(core.downcast_ref::<ServerError>(), Some(ServerError::HostProblemCodeInCoreCategory { code: actual }) if actual == code)
        );
        assert!(core.to_string().contains(code));
    }
    assert_core_message_id_refused(config.clone(), declared("not.found_generic")).await;
    let twice = Server::builder(config)
        .problem_codes(vec![declared("ref.taken"), declared("ref.taken")])
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(twice.downcast_ref::<ServerError>(), Some(ServerError::DuplicateProblemCode { code }) if code == "ref.taken")
    );
    assert!(twice.to_string().contains("ref.taken"));
    assert!(!fixture.directory.path().join("refused").exists());
    assert_request_kind_registrations(&fixture).await;
    let router = Server::builder(fixture.config.clone())
        .request_kinds(vec![
            Arc::new(RequestKind("ref.taken")),
            Arc::new(RequestKind("ref.other")),
        ])
        .problem_codes(vec![declared("ref.taken"), declared("ref.other")])
        .build()
        .await
        .unwrap();
    drop(router);
    fixture.close().await;
}

#[tokio::test]
async fn duplicate_purge_function_fails_startup_with_its_scope_kind_and_cause() {
    let fixture = Fixture::new().await;
    for function in [
        purge_functions().remove(0),
        moment_fact_purge_functions().remove(0),
    ] {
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
    }
    fixture.close().await;
}

#[tokio::test]
async fn host_personal_context_purge_function_fails_startup() {
    let fixture = Fixture::new().await;
    let error = Server::builder(fixture.config.clone())
        .purge_functions(vec![personal_context_purge_function()])
        .build()
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<StorageError>(),
        Some(StorageError::InvalidScope(_))
    ));
    assert!(error.to_string().contains("core.personal_context"));
    fixture.close().await;
}

#[tokio::test]
async fn base_that_is_not_https_fails_startup_with_its_key() {
    let fixture = Fixture::new().await;
    for key in ["web", "api", "mcp", "previews"] {
        for value in [
            "http://lorebay.test",
            "file:///tmp/x",
            "https:///api",
            "https://user:pass@lorebay.test",
            "https://@lorebay.test",
            "https://lorebay.test/?q=1",
            "https://lorebay.test/#fragment",
            "https://lorebay.test/api/..",
            "https://lorebay.test/api/%2e",
            "https://lorebay.test/api%2Fx",
            "https://lorebay.test/api/:archive",
            "https://lorebay.test/api/*archive",
            "https://lorebay.test/api/it's",
            "https://lorebay.test/healthz",
            "https://lorebay.test/readyz",
        ] {
            let mut config: ServerConfig =
                serde_json::from_value(json!({"bases":{key:value}})).unwrap();
            config.identity.hash_key = fixture.config.identity.hash_key.clone();
            config.database_url = fixture.config.database_url.clone();
            config.data_directory = fixture.directory.path().join("refused");
            let error = Server::builder(config).build().await.unwrap_err();
            let expected = format!("bases.{key}");
            assert!(
                matches!(
                    error.downcast_ref::<SectionsError>(),
                    Some(SectionsError::Problems(problems)) if problems.iter().any(|p| p.key() == expected)
                ),
                "{key}: {value}: {error}"
            );
            assert!(!fixture.directory.path().join("refused").exists());
        }
    }
    for value in ["http://localhost", "http://127.0.0.2:9", "http://[::1]:9"] {
        let mut config: ServerConfig =
            serde_json::from_value(json!({"bases":{"web":value}})).unwrap();
        config.identity.hash_key = fixture.config.identity.hash_key.clone();
        config.database_url = fixture.config.database_url.clone();
        config.data_directory = fixture.directory.path().to_owned();
        drop(Server::builder(config).build().await.unwrap());
    }
    fixture.close().await;
}

#[tokio::test]
async fn base_prefix_outside_reserved_roots_fails_startup_with_its_key() {
    let fixture = Fixture::new().await;
    for key in ["web", "api", "mcp", "previews"] {
        for value in [
            "https://lorebay.test/apiary",
            "https://lorebay.test//unreserved",
        ] {
            let mut config: ServerConfig =
                serde_json::from_value(json!({"bases":{key:value}})).unwrap();
            config.identity.hash_key = fixture.config.identity.hash_key.clone();
            config.database_url = fixture.config.database_url.clone();
            config.data_directory = fixture.directory.path().join("refused");
            let error = Server::builder(config).build().await.unwrap_err();
            let expected = format!("bases.{key}");
            assert!(
                matches!(
                    error.downcast_ref::<SectionsError>(),
                    Some(SectionsError::Problems(problems)) if problems.iter().any(|p| p.key() == expected)
                ),
                "{expected}: {error}"
            );
            assert!(!fixture.directory.path().join("refused").exists());
        }
    }
    let mut config: ServerConfig =
        serde_json::from_value(json!({"bases":{"api":"https://lorebay.test/v2"}})).unwrap();
    config.identity.hash_key = fixture.config.identity.hash_key.clone();
    config.database_url = fixture.config.database_url.clone();
    config.data_directory = fixture.directory.path().to_owned();
    drop(Server::builder(config).build().await.unwrap());
    fixture.close().await;
}

#[tokio::test]
async fn overlapping_bases_fail_startup_with_both_keys() {
    let fixture = Fixture::new().await;
    assert_discovery_mcp_collision(&fixture).await;
    assert_shared_preview_origins(&fixture).await;
    assert_shared_preview_origin_listed_with_an_overlap(&fixture).await;
    for (bases, first, second) in [
        (
            json!({"mcp":"http://127.0.0.1:8080/oauth/authorize"}),
            "mcp",
            "web",
        ),
        (json!({"api":"http://127.0.0.1:8080/sign-in"}), "web", "api"),
        (json!({"api":"https://127.0.0.1:8080/v2"}), "web", "api"),
        (
            json!({"api":"http://[0:0:0:0:0:0:0:1]:8443/v2", "mcp":"https://[::1]:8443/mcp"}),
            "api",
            "mcp",
        ),
        (
            json!({"api":"https://LOREBAY.test:443/api", "mcp":"https://lorebay.test/api/"}),
            "api",
            "mcp",
        ),
        (
            json!({"api":"https://lorebay.test/api", "mcp":"https://lorebay.test/api/mcp"}),
            "api",
            "mcp",
        ),
        (
            json!({"mcp":"https://lorebay.test/mcp", "api":"https://lorebay.test/mcp/api"}),
            "api",
            "mcp",
        ),
        (json!({"web":"https://lorebay.test/api"}), "web", "api"),
        (
            json!({"api":"https://lorebay.test/api", "previews":"https://lorebay.test/api/previews"}),
            "api",
            "previews",
        ),
    ] {
        assert_base_overlap(&fixture, bases, [first, second]).await;
    }
    for bases in [
        json!({"mcp":"https://mcp.lorebay.test/v1/discovery/child"}),
        json!({}),
        json!({"web":"https://lorebay.test/web"}),
        json!({"web":"http://127.0.0.1", "api":"https://127.0.0.1/v2", "mcp":"https://127.0.0.1/mcp"}),
        json!({"api":"http://127.0.0.1:9/api", "mcp":"http://127.0.0.1:10/api"}),
        json!({"api":"https://lorebay.test/account", "mcp":"https://lorebay.test/account-deleted"}),
    ] {
        let mut config = fixture.config.clone();
        config.bases = serde_json::from_value(bases).unwrap();
        config.data_directory = fixture.directory.path().to_owned();
        drop(Server::builder(config).build().await.unwrap());
    }
    fixture.close().await;
}

async fn assert_shared_preview_origins(fixture: &Fixture) {
    for (bases, first) in [
        (
            json!({"web":"https://lorebay.test/web", "previews":"https://lorebay.test/previews"}),
            "web",
        ),
        (
            json!({"api":"https://lorebay.test/api", "previews":"https://lorebay.test/previews"}),
            "api",
        ),
    ] {
        assert_base_overlap(fixture, bases, [first, "previews"]).await;
    }
}

async fn assert_shared_preview_origin_listed_with_an_overlap(fixture: &Fixture) {
    let mut config = fixture.config.clone();
    config.bases = serde_json::from_value(json!({
        "web":"https://lorebay.test/web",
        "mcp":"https://lorebay.test/api/mcp",
        "previews":"https://lorebay.test/previews",
    }))
    .unwrap();
    let error = Server::builder(config).build().await.unwrap_err();
    let Some(SectionsError::Problems(problems)) = error.downcast_ref::<SectionsError>() else {
        panic!("{error}");
    };
    let keys: Vec<_> = problems.iter().map(|problem| problem.key()).collect();
    assert_eq!(keys, ["bases.previews", "bases.api"], "{error}");
}

async fn assert_base_overlap(fixture: &Fixture, bases: Value, keys: [&str; 2]) {
    let mut config = fixture.config.clone();
    config.bases = serde_json::from_value(bases).unwrap();
    config.data_directory = fixture.directory.path().join("refused");
    let error = Server::builder(config).build().await.unwrap_err();
    let error = error.downcast_ref::<SectionsError>().unwrap().to_string();
    for key in keys {
        assert!(error.contains(&format!("bases.{key}")), "{error}");
    }
    assert!(!fixture.directory.path().join("refused").exists());
}

async fn assert_discovery_mcp_collision(fixture: &Fixture) {
    let mut config = fixture.config.clone();
    config.bases.mcp = Some("https://mcp.lorebay.test/v1/discovery".into());
    config.data_directory = fixture.directory.path().join("refused");
    let error = Server::builder(config).build().await.unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<SectionsError>(),
            Some(SectionsError::Problems(problems))
                if problems.iter().any(|p| p.key() == "bases.mcp")
                    && error.to_string().contains("/v1/discovery")
        ),
        "{error}"
    );
    assert!(!fixture.directory.path().join("refused").exists());
}

async fn assert_discovery_host_collision(fixture: &Fixture) {
    let mut config = fixture.config.clone();
    config.bases.web = Some("https://lorebay.test/v1/discovery".into());
    config.data_directory = fixture.directory.path().join("refused");
    let error = Server::builder(config)
        .routes(vec![route("/docs")])
        .build()
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<ServerError>(),
        Some(ServerError::HostRouteCollidesWithOssRoute { path, oss_route })
            if path == "/docs" && oss_route == "/v1/discovery"),
        "{error}"
    );
    assert!(!fixture.directory.path().join("refused").exists());
}

#[tokio::test]
async fn start_refuses_users_file_without_its_account_map() {
    let fixture = Fixture::new().await;
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    let mut config = fixture.config.clone();
    config.users_file = Some(users);
    config.data_directory = fixture.directory.path().join("refused");

    let missing_map = Server::builder(config.clone()).build().await.unwrap_err();
    let missing_map_message = format!("{missing_map:#}");
    assert!(
        missing_map_message.contains("users_file"),
        "{missing_map_message}"
    );
    assert!(!fixture.directory.path().join("refused").exists());

    let account_store = default_account_store();
    let custom_store = Server::builder(config)
        .account_store(account_store)
        .build()
        .await
        .unwrap_err();
    let custom_store_message = format!("{custom_store:#}");
    assert!(
        custom_store_message.contains("users_file")
            && custom_store_message.contains("account_store"),
        "{custom_store_message}"
    );
    assert!(!fixture.directory.path().join("refused").exists());
    fixture.close().await;
}

struct RequestKind(&'static str);

impl HostRequestKind for RequestKind {
    fn name(&self) -> &'static str {
        self.0
    }
    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }
    fn decisions(&self) -> Vec<KindDecision> {
        Vec::new()
    }
    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>> {
        Box::pin(async { Ok(None) })
    }
    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Uuid>> {
        Box::pin(async move { Ok(ask.sponsor) })
    }
}

async fn assert_request_kind_registrations(fixture: &Fixture) {
    for name in ["ref.taken", "approval", "result"] {
        let kinds: Vec<Arc<dyn HostRequestKind>> = if name == "ref.taken" {
            vec![Arc::new(RequestKind(name)), Arc::new(RequestKind(name))]
        } else {
            vec![Arc::new(RequestKind(name))]
        };
        let mut config = fixture.config.clone();
        config.data_directory = fixture.directory.path().join("refused");
        let error = Server::builder(config)
            .request_kinds(kinds)
            .build()
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<ServerError>(), Some(ServerError::DuplicateRequestKind { name: actual }) if actual == name)
        );
        assert_eq!(error.to_string(), format!("duplicate request kind {name}"));
        assert!(!fixture.directory.path().join("refused").exists());
    }
}

#[tokio::test]
async fn bad_unsubscribe_key_starts_server_and_disables_unsubscribe() {
    let mut fixture = Fixture::new().await;
    let secret = "bad-short-secret";
    fixture.config.notifications.unsubscribe_keys = BTreeMap::from([(1, secret.to_owned().into())]);
    fixture.config.notifier.adapter = NotifierAdapter::Mailgun;
    fixture.config.notifier.activity_from = Some("act@act.example.com".into());
    fixture.config.notifier.activity_key = Some("act-k".to_owned().into());
    fixture.config.notifier.mailgun_api_url = Some("http://127.0.0.1:9".parse().unwrap());
    let log = fixture.directory.path().join("bad-unsubscribe-key.log");
    let sub = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(File::create(&log).unwrap())
        .finish();
    let router = Server::builder(fixture.config.clone())
        .build()
        .with_subscriber(sub)
        .await
        .unwrap();
    let out = fs::read_to_string(&log).unwrap();
    assert_eq!(out.matches("notifications.unsubscribe_keys.1").count(), 1);
    assert!(!out.contains(secret));
    let req = Request::patch("/api/v1/me/notification-settings")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"unsubscribe_token":"tok"}"#))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["code"], "notifications.unsubscribe_token_invalid");
    fixture.close().await;
}

#[tokio::test]
async fn invalid_preview_setting_fails_startup_with_its_key() {
    let fixture = Fixture::new().await;
    let secret = "not-a-valid-grant-key-secret";
    let address = "http://lorebay.test/with-a-path";
    for (section, key, value) in [
        ("previews", "grant_key", secret),
        ("previews", "grant_key_previous", secret),
        ("previews", "renderer_url", address),
        ("previews", "render_source_url", address),
        ("identity", "hash_key", secret),
    ] {
        let mut config: ServerConfig =
            serde_json::from_value(json!({section: {key: value}})).unwrap();
        if section != "identity" {
            config.identity.hash_key = fixture.config.identity.hash_key.clone();
        }
        config.database_url = fixture.config.database_url.clone();
        config.data_directory = fixture.directory.path().join("refused");
        let error = Server::builder(config).build().await.unwrap_err();
        let expected = format!("{section}.{key}");
        assert!(
            matches!(
                error.downcast_ref::<SectionsError>(),
                Some(SectionsError::Problems(problems)) if problems.iter().any(|p| p.key() == expected)
            ),
            "{expected}: {error}"
        );
        assert!(!error.to_string().contains(value));
        assert!(!fixture.directory.path().join("refused").exists());
    }
    fixture.close().await;
}

#[tokio::test]
async fn tab_renewal_not_shorter_than_a_grant_fails_startup() {
    let fixture = Fixture::new().await;
    let mut config = fixture.config.clone();
    config.files.advanced.preview_link.renewed_every = Some("60s".into());

    let error = Server::builder(config).build().await.unwrap_err();

    let line = r#"files.advanced.preview_link.renewed_every is "60s". Allowed: less than 1m, because files.advanced.preview_link.lasts is 1m."#;
    assert!(error.to_string().contains(line), "{error}");
    fixture.close().await;
}

#[tokio::test]
async fn load_reports_a_wrong_number_of_three_crates_in_one_error() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {
                "hash_key": TEST_HASH_KEY,
            },
            "sign_in": {"advanced": {"device": {"code": "30s", "poll": "1m"}}},
            "live": {"replay_seconds": 0},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .environment(BTreeMap::from([(
            "LOREBAY__TELEMETRY__EXPORT_EVERY".to_owned(),
            "0s".to_owned(),
        )]))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "sign_in.advanced.device.poll is \"1m\". Allowed: less than 30s, because sign_in.advanced.device.code is 30s.",
        "live.replay_seconds is 0. Allowed: 1 or more.",
        "telemetry.export_every is \"0s\". Allowed: 1s to 3650d.",
    ] {
        assert!(message.contains(line), "{message}");
    }

    let config = load_sections::<ServerConfig>(&sources).unwrap().settings;
    let mut checks = Checks::new(Vec::new());
    config.check(&mut checks.root().group("server"));
    let prefixed = checks.finish().unwrap_err().to_string();
    for line in [
        "server.sign_in.advanced.device.poll is \"1m\". Allowed: less than 30s, because server.sign_in.advanced.device.code is 30s.",
        "server.live.replay_seconds is 0. Allowed: 1 or more.",
        "server.telemetry.export_every is \"0s\". Allowed: 1s to 3650d.",
    ] {
        assert!(prefixed.contains(line), "{prefixed}");
    }
    fixture.close().await;
}

#[test]
fn load_accepts_office_paces() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("config.json");
    let database = directory.path().join("paces.sqlite3");
    fs::write(
        &file,
        json!({
            "database_url": format!("sqlite://{}", database.display()),
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false},
            "capacity": {"advanced": {"paces": {
                "extract_retry": "90s", "office_report_poll": "125ms"
            }}}
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let config = ServerConfig::load(&sources).unwrap();
    let mut checks = Checks::new(Vec::new());
    config.check(&mut checks.root());
    let checked = checks.finish().unwrap();
    for (key, value) in [("extract_retry", "90s"), ("office_report_poll", "125ms")] {
        assert!(checked.contains(&(format!("capacity.advanced.paces.{key}"), value.to_owned())));
    }
}

#[test]
fn load_refuses_wrong_paces_batches_and_tries_together() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("config.json");
    fs::write(
        &file,
        json!({
            "database_url": "sqlite::memory:",
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false},
            "core": {"file_purge_step_rows": 250, "purge_batch_rows": 1000},
            "capacity": {"advanced": {
                "batches": {"clean_up": 5000},
                "tries": {"event": 20},
                "paces": {
                    "lease_round": "1h", "unknown": "1s",
                    "extract_retry": "0s", "office_report_poll": "3s"
                }
            }}
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for expected in [
        "capacity.advanced.batches.clean_up is 5000. Allowed: 10 to 1000.",
        "core.file_purge_step_rows isn't a setting.",
        "core.purge_batch_rows isn't a setting.",
        "capacity.advanced.tries.event is 20. Allowed: 1 to 6.",
        "capacity.advanced.paces.lease_round is \"1h\". Allowed: 1s to 1m.",
        "capacity.advanced.paces.extract_retry is \"0s\". Allowed: 1s to 1h.",
        "capacity.advanced.paces.office_report_poll is \"3s\". Allowed: 50ms to 2s.",
        "capacity.advanced.paces.unknown isn't a setting.",
    ] {
        assert!(message.contains(expected), "{message}");
    }
}

#[tokio::test]
async fn load_refuses_wrong_capacity_numbers() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database = fixture.directory.path().join("capacity.sqlite3");
    fs::write(
        &file,
        json!({
            "database_url": format!("sqlite://{}", database.display()),
            "identity": {"hash_key": TEST_HASH_KEY},
            "capacity": {
                "database_connections": 2,
                "connections_at_once": 63,
                "requests_at_once": 10001,
                "advanced": {
                    "database": {"write_time": "30s"},
                    "ipv6_group": 128,
                    "pages": {"largest": 50},
                    "job_step_time": "2s",
                },
            },
            "core": {"exports_at_once": 2},
            "telemetry": {"export_interval_ms": 1000},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "capacity.database_connections is 2. Allowed: 1 on SQLite.",
        "capacity.connections_at_once is 63. Allowed: 64 to 65536.",
        "capacity.requests_at_once is 10001. Allowed: 4 to 10000.",
        "capacity.advanced.database.write_time is \"30s\". Allowed: 100ms to 5s.",
        "capacity.advanced.ipv6_group is 128. Allowed: 48 to 64.",
        "capacity.advanced.pages.largest is 50. Allowed: 100 to 500.",
        "capacity.advanced.job_step_time is \"2s\". Allowed: more than 5s, because capacity.advanced.storage_timeout is 5s.",
        "capacity.advanced.job_step_time is \"2s\". Allowed: more than 2s, because capacity.advanced.keys.provider_timeout is 1s.",
        "core.exports_at_once isn't a setting.",
        "telemetry.export_interval_ms isn't a setting.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    let short_shutdown = fixture.directory.path().join("shutdown.json");
    let settings = json!({
        "database_url": format!("sqlite://{}", database.display()),
        "identity": {"hash_key": TEST_HASH_KEY},
        "capacity": {"advanced": {"shutdown": {"time": "1s"}}},
    });
    fs::write(&short_shutdown, settings.to_string()).unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(short_shutdown))
        .build();
    ServerConfig::load(&sources).unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_wrong_agent_limits() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY, "agent_sign_in_limit": 25},
            "agents": {"writes_per_minute": 0, "advanced": {"flag_unused_after": "100d"}},
            "timers": {"sign_in_disconnect": "90d"},
            "history": {"advanced": {"ended_sign_ins": "0s"}},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "agents.advanced.flag_unused_after is \"100d\". Allowed: less than 90d, because agents.disconnect_unused_after is 90d.",
        "agents.writes_per_minute is 0. Allowed: 1 to 10000.",
        "timers.sign_in_disconnect isn't a setting.",
        "identity.agent_sign_in_limit isn't a setting.",
        "history.advanced.ended_sign_ins is \"0s\". Allowed: 1s to 3650d.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_wrong_sign_in_limits_beside_an_old_identity_key() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    let advanced = json!({
        "access_token": "48h",
        "step": "90500ms",
        "password_tries": {"per_address": 1000},
        "password_hash": {"rounds": 1, "memory": "20MB"},
    });
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY, "device_rate_limit": 5, "emails_per_address_per_day": 5},
            "sign_in": {"advanced": advanced},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "identity.device_rate_limit isn't a setting.",
        "identity.emails_per_address_per_day isn't a setting.",
        "sign_in.advanced.access_token is \"48h\". Allowed: 1s to 24h.",
        "sign_in.advanced.step is \"90500ms\". Allowed: whole seconds, such as 90s.",
        "sign_in.advanced.password_tries.per_address is 1000. Allowed: 1 to 100.",
        "sign_in.advanced.password_hash.rounds is 1. Allowed: 2 to 10.",
        "sign_in.advanced.password_hash.memory is \"20MB\". Allowed: whole KiB, such as 19531KiB.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_suggests_a_value_that_starts_and_judges_no_key_by_a_refused_one() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    let advanced = json!({
        "access_token": "1900ms",
        "password_hash": {"memory": "20MB", "checks_at_once": 108},
        "device": {"code": "3400ms", "poll": "3s"},
    });
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "sign_in": {"cli_idle": "2s", "advanced": advanced},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "The configuration has 3 problems:",
        "sign_in.advanced.access_token is \"1900ms\". Allowed: whole seconds, such as 1s.",
        "sign_in.advanced.password_hash.memory is \"20MB\". Allowed: whole KiB, such as 19531KiB.",
        "sign_in.advanced.device.code is \"3400ms\". Allowed: whole seconds, such as 4s.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_wrong_task_times_beside_an_old_timer_name() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "tasks": {"claim_lease": "48h", "advanced": {"quiet_factor": -1}},
            "timers": {"lapse": "12h"},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "tasks.claim_lease is \"48h\". Allowed: 24h or less, because tasks.lapse is 24h.",
        "tasks.advanced.quiet_factor is -1. Allowed: 1 to 20.",
        "timers.lapse isn't a setting.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_wrong_history_numbers() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "capacity": {"advanced": {"database": {"write_time": "5s"}}},
            "history": {"catch_up": "100d", "advanced": {"short_code_rest": "60d"}},
            "live": {"advanced": {"reload": {"after": "5s"}}},
            "timers": {"sign_in_retention": "1h"},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "history.catch_up is \"100d\". Allowed: 90d or less, because history.changes is 90d.",
        "history.advanced.short_code_rest is \"60d\". Allowed: 90d or more, because history.changes is 90d.",
        "live.advanced.reload.after is \"5s\". Allowed: more than 5500ms, because capacity.advanced.database.write_time is 5s and capacity.advanced.paces.event_poll is 500ms.",
        "timers.sign_in_retention isn't a setting.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_long_retry_wait_beside_old_digest_timer() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "emails": {"keep_trying_for": "1h", "advanced": {"retry": {"longest": "2h"}}},
            "timers": {"digest": "24h"},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "emails.advanced.retry.longest is \"2h\". Allowed: less than 1h, because emails.keep_trying_for is 1h.",
        "timers.digest isn't a setting.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_wrong_file_numbers() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    fs::write(
        &file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "files": {
                "largest_file": "10MB",
                "largest_preview": "20MB",
                "advanced": {"part_size": "4MiB"},
            },
            "core": {"upload_store_lifetime": "1h", "kept_slugs_max": 5},
            "previews": {"tab_renewed_every": "10s"},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "files.advanced.part_size is \"4MiB\". Allowed: 5MiB to 64MiB.",
        "files.largest_preview is \"20MB\". Allowed: 10MB or less, because files.largest_file is 10MB.",
        "core.upload_store_lifetime isn't a setting.",
        "core.kept_slugs_max isn't a setting.",
        "previews.tab_renewed_every isn't a setting.",
    ] {
        assert!(message.contains(line), "{message}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_refuses_widget_limit_below_shipped_templates() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    for home_widgets in [5, 1, 4, 6] {
        fs::write(
            &file,
            json!({
                "database_url": database_url,
                "identity": {"hash_key": TEST_HASH_KEY},
                "spaces": {"advanced": {"home_widgets": home_widgets, "home_filter_values": 1}},
            })
            .to_string(),
        )
        .unwrap();
        let sources = SectionSources::builder()
            .env_prefix("LOREBAY")
            .json_file(Some(file.clone()))
            .build();
        let loaded = ServerConfig::load(&sources);
        if home_widgets < 6 {
            let Err(error) = loaded else {
                panic!("home_widgets {home_widgets} was accepted");
            };
            let message = error.to_string();
            assert!(
                message.contains(&format!(
                    "spaces.advanced.home_widgets is {home_widgets}. Allowed: 6 to 200."
                )),
                "{message}"
            );
        } else {
            assert_eq!(loaded.unwrap().spaces.advanced.home_widgets, Some(6));
        }
    }
    fixture.close().await;
}

#[tokio::test]
async fn load_judges_inline_upload_only_by_valid_file_limits() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("config.json");
    let database_url = fixture.config.database_url.as_ref().unwrap().expose();
    for (part_size, largest_file, inline_problems) in
        [("6MB", "100MB", 0), ("6MB", "5MB", 1), ("5MiB", "5MB", 2)]
    {
        fs::write(
            &file,
            json!({
                "database_url": database_url,
                "identity": {"hash_key": TEST_HASH_KEY},
                "files": {
                    "largest_file": largest_file,
                    "advanced": {"part_size": part_size, "inline_upload": "7MiB"},
                },
            })
            .to_string(),
        )
        .unwrap();
        let sources = SectionSources::builder()
            .env_prefix("LOREBAY")
            .json_file(Some(file.clone()))
            .build();
        let message = ServerConfig::load(&sources).unwrap_err().to_string();
        if part_size == "6MB" {
            assert!(
                message.contains(
                    "files.advanced.part_size is \"6MB\". Allowed: a whole number of 64KiB frames."
                ),
                "{message}"
            );
            assert!(
                !message.contains("because files.advanced.part_size"),
                "{message}"
            );
        }
        assert_eq!(
            message.matches("files.advanced.inline_upload is").count(),
            inline_problems,
            "{message}"
        );
    }
    fixture.close().await;
}

#[tokio::test]
async fn empty_file_builds_with_database_url_and_hash_key() {
    let fixture = Fixture::new().await;
    let file = fixture.directory.path().join("empty.json");
    fs::write(&file, "{}").unwrap();
    let database_url = fixture
        .config
        .database_url
        .as_ref()
        .unwrap()
        .expose()
        .clone();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file))
        .environment(BTreeMap::from([
            ("LOREBAY__DATABASE_URL".to_owned(), database_url),
            (
                "LOREBAY__IDENTITY__HASH_KEY".to_owned(),
                TEST_HASH_KEY.to_owned(),
            ),
        ]))
        .build();
    let mut config = ServerConfig::load(&sources).unwrap();
    config.data_directory = fixture.directory.path().to_owned();
    drop(Server::builder(config).build().await.unwrap());
    fixture.close().await;
}
