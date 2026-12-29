use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::FromRef;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use lorebay_auth::AuthState;
use lorebay_config::{Checks, SectionSources, load_sections};
use lorebay_server::{HostRoute, Listener, Server, ServerCommand, ServerConfig, ServerError};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::helpers::{Fixture, TEST_HASH_KEY};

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
async fn host_route_colliding_with_an_oss_route_fails_startup_with_its_path() {
    let fixture = Fixture::new().await;
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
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
    let host = Server::builder(fixture.config.clone())
        .routes(vec![route("/v1/ref")])
        .build()
        .await
        .unwrap();
    let request = Request::get("/api/v1/ref/ping").header("host", "lorebay.test");
    let response = host
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(to_bytes(response.into_body(), 65536).await.unwrap(), "pong");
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
            "capacity": {"advanced": {"paces": {
                "extract_retry": "0s", "office_report_poll": "3s"
            }}},
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file.clone()))
        .environment(BTreeMap::from([(
            "LOREBAY__TELEMETRY__EXPORT_EVERY".to_owned(),
            "0s".to_owned(),
        )]))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    for line in [
        "sign_in.advanced.device.poll is \"1m\". Allowed: less than 30s, because sign_in.advanced.device.code is 30s.",
        "live.replay_seconds is 0. Allowed: 1 or more.",
        "capacity.advanced.paces.extract_retry is \"0s\". Allowed: 1s to 1h.",
        "capacity.advanced.paces.office_report_poll is \"3s\". Allowed: 50ms to 2s.",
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
        "server.capacity.advanced.paces.extract_retry is \"0s\". Allowed: 1s to 1h.",
        "server.capacity.advanced.paces.office_report_poll is \"3s\". Allowed: 50ms to 2s.",
        "server.telemetry.export_every is \"0s\". Allowed: 1s to 3650d.",
    ] {
        assert!(prefixed.contains(line), "{prefixed}");
    }
    assert_office_paces(&file, database_url);
    fixture.close().await;
}

fn assert_office_paces(file: &Path, database_url: &str) {
    fs::write(
        file,
        json!({
            "database_url": database_url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "capacity": {"advanced": {"paces": {
                "extract_retry": "90s", "office_report_poll": "125ms"
            }}}
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file.to_path_buf()))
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
fn load_refuses_wrong_text_lengths_and_skips_org_name_when_name_limit_fails() {
    assert_text_defaults_match_explicit_configuration();
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("texts.json");
    fs::write(
        &file,
        json!({
            "database_url": "sqlite::memory:",
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false},
            "texts": {"knowledge_entry": 600_000, "advanced": {"reason": 10}}
        })
        .to_string(),
    )
    .unwrap();
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(file.clone()))
        .build();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    assert!(
        message.contains("texts.knowledge_entry is 600000. Allowed: 20 to 100000.")
            && message.contains("texts.advanced.reason is 10. Allowed: 200 to 100000."),
        "{message}"
    );
    fs::write(
        &file,
        json!({
            "database_url": "sqlite::memory:",
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"name": "Long org name", "bootstrap": false},
            "texts": {"advanced": {"name": 5}}
        })
        .to_string(),
    )
    .unwrap();
    let message = ServerConfig::load(&sources).unwrap_err().to_string();
    assert!(
        message.contains("texts.advanced.name is 5. Allowed: 20 to 500.")
            && !message.contains("org.name"),
        "{message}"
    );
}

#[test]
fn load_refuses_out_of_range_remaining_capacity_settings_together() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("capacity.json");
    fs::write(
        &file,
        json!({
            "database_url": "sqlite::memory:",
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false},
            "capacity": {"advanced": {
                "searches_at_once": 0,
                "paces": {
                    "preview_down_wait": "0s",
                    "preview_outage_pause": "2h",
                    "preview_warning_gap": "0s",
                    "preview_backfill": "30s",
                    "outbox_age": "50ms",
                    "key_rotation_retry": "1ms",
                    "search_wait": "50ms"
                },
                "batches": {
                    "preview_backfill": 0,
                    "live_outbox": 5,
                    "digest_page": 5,
                    "export_index": 0,
                    "deletion_journal_page": 1001,
                    "notification_clean_up": 5,
                    "previous_email_clean_up": 5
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
    for line in [
        "capacity.advanced.searches_at_once is 0. Allowed: 1 to 64.",
        "capacity.advanced.paces.preview_down_wait is \"0s\". Allowed: 1s to 1h.",
        "capacity.advanced.paces.preview_outage_pause is \"2h\". Allowed: 1s to 1h.",
        "capacity.advanced.paces.preview_warning_gap is \"0s\". Allowed: 1s to 1h.",
        "capacity.advanced.paces.preview_backfill is \"30s\". Allowed: 1m to 7d.",
        "capacity.advanced.paces.outbox_age is \"50ms\". Allowed: 100ms to 1m.",
        "capacity.advanced.paces.key_rotation_retry is \"1ms\". Allowed: 10ms to 10s.",
        "capacity.advanced.paces.search_wait is \"50ms\". Allowed: 100ms to 1m.",
        "capacity.advanced.batches.preview_backfill is 0. Allowed: 1 to 1000.",
        "capacity.advanced.batches.live_outbox is 5. Allowed: 10 to 1000.",
        "capacity.advanced.batches.digest_page is 5. Allowed: 10 to 1000.",
        "capacity.advanced.batches.export_index is 0. Allowed: 1 to 1000.",
        "capacity.advanced.batches.deletion_journal_page is 1001. Allowed: 1 to 1000.",
        "capacity.advanced.batches.notification_clean_up is 5. Allowed: 10 to 1000.",
        "capacity.advanced.batches.previous_email_clean_up is 5. Allowed: 10 to 1000.",
    ] {
        assert!(message.contains(line), "{message}");
    }
}

fn assert_text_defaults_match_explicit_configuration() {
    let explicit: lorebay_core::TextsConfig = serde_json::from_value(json!({
        "title":200, "note":20000, "knowledge_entry":50000, "rules":10000,
        "advanced": {
            "name":100, "about":120, "summary":500, "reason":2000, "brief":4000,
            "comment":5000, "personal_context":2000, "knowledge_path":200,
            "link":{"address":"2KiB", "detail":"255B"}, "passage":300, "unit":32
        }
    }))
    .unwrap();
    let mut checks = Checks::new(Vec::new());
    let a = lorebay_core::TextsConfig::default()
        .check(&mut checks.root().group("texts"))
        .0;
    let b = explicit.check(&mut checks.root().group("texts")).0;
    checks.finish().unwrap();
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    assert_eq!(
        format!("{a:?}"),
        format!("{:?}", lorebay_core::TextSettings::default())
    );
}
