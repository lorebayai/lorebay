use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::fs::{self, File};
use std::future::pending;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::State;
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use lorebay_config::{SectionSources, SectionsError};
use lorebay_http::RouteLimits;
use lorebay_notifications::{EmailClass, EmailSettings, default_notifier};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, MethodSurface, Server, ServerConfig, SignatureCheck};
use lorebay_types::{Released, Surface};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use utoipa::openapi::OpenApi;

use crate::audit_events::support::personal_namespace_slug;
use crate::auth_boundary::{
    SESSION_DEVICE, mounted_body, mounted_request, mounted_request_at, with_auth,
};
use crate::helpers::{
    Fixture, TEST_HASH_KEY, browser_session, json_call, network_cli_credentials, sign_in,
    sign_in_config, users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};
use crate::sign_in_cleanup::{approve_code, exchange_code, register_client, sign_in_session};

#[tokio::test]
async fn release_override_turns_a_default_off_surface_on() {
    let fixture = Fixture::new().await;
    let sources = configuration_sources(
        &fixture,
        json!({"personal_spaces": true, "inbox": false, "web_api": false, "previews": false, "rich_previews": false, "live_view": false}),
    );
    let config = ServerConfig::load(&sources).unwrap();
    let actual = reported(config, &[]).await;
    assert!(actual["personal_spaces"]);
    assert!(!actual["previews"]);
    assert!(!actual["rich_previews"]);
    assert!(!actual["inbox"]);
    assert!(!actual["web_api"]);
    assert!(!actual["live_view"]);
    assert!(actual["live"]);
    assert!(actual["mcp"]);
    let mut sources = configuration_sources(&fixture, json!({"personal_spaces": 1, "mcp": "yes"}));
    let dotenv = fixture.directory.path().join("release.env");
    fs::write(
        &dotenv,
        "LOREBAY__RELEASE__PERSONAL_SPACES=false\nLOREBAY__RELEASE__MCP=true\n",
    )
    .unwrap();
    sources.dotenv_file = Some(dotenv);
    let actual = reported(ServerConfig::load(&sources).unwrap(), &[]).await;
    assert!(!actual["personal_spaces"]);
    assert!(actual["mcp"]);
    sources
        .environment
        .insert("LOREBAY__RELEASE__MCP".into(), "false".into());
    sources
        .environment
        .insert("LOREBAY__RELEASE__PERSONAL_SPACES".into(), "true".into());
    let actual = reported(ServerConfig::load(&sources).unwrap(), &[]).await;
    assert!(actual["personal_spaces"]);
    assert!(!actual["mcp"]);
    fixture.close().await;
}

#[tokio::test]
async fn host_surface_from_release_is_on_and_can_be_turned_off() {
    let fixture = Fixture::new().await;
    let host = &[
        Surface("host_surface"),
        Surface("another_host_surface"),
        Surface("personal_spaces"),
    ];
    let actual = reported(fixture.config.clone(), host).await;
    assert!(actual["host_surface"]);
    assert!(actual["another_host_surface"]);
    assert!(!actual["personal_spaces"]);
    let sources = configuration_sources(
        &fixture,
        json!({"host_surface": false, "personal_spaces": true}),
    );
    let config = ServerConfig::load(&sources).unwrap();
    let actual = reported(config.clone(), host).await;
    assert!(!actual["host_surface"]);
    assert!(actual["another_host_surface"]);
    assert!(actual["personal_spaces"]);
    assert!(actual["web_api"]);

    assert_host_route_documents(config, host).await;
    fixture.close().await;
}

fn documented_host_routes() -> (Vec<HostRoute>, OpenApi) {
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref")
        .router(
            Router::new()
                .route("/split", get(|| async { "get" }).post(|| async { "post" }))
                .route("/always", get(|| async { "always" })),
        )
        .method_surfaces(vec![
            MethodSurface::builder()
                .method(Method::GET)
                .path("split/")
                .surface(Surface("host_surface"))
                .build(),
            MethodSurface::builder()
                .method(Method::POST)
                .path("/split")
                .surface(Surface("another_host_surface"))
                .build(),
            MethodSurface::builder()
                .method(Method::DELETE)
                .path("/split")
                .surface(Surface("host_surface"))
                .build(),
        ])
        .build();
    let document = serde_json::from_value(json!({"openapi":"3.1.0", "info":{"title":"Host","version":"1"},
        "paths":{
            "/v1/ref/split":{"get":{"responses":{"200":{"description":"get"}}},"post":{"responses":{"200":{"description":"post"}}}},
            "/v1/ref/always":{"get":{"responses":{"200":{"description":"always"}}}},
            "/v1/ref-whole/value":{"get":{"responses":{"200":{"description":"gated"}}}},
            "/v1/ref-internal/value":{"get":{"responses":{"200":{"description":"internal"}}}}
        }})).unwrap();
    let whole = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref-whole")
        .surface(Some(Surface("host_surface")))
        .method_surfaces(vec![
            MethodSurface::builder()
                .method(Method::GET)
                .path("/value")
                .surface(Surface("another_host_surface"))
                .build(),
        ])
        .router(Router::new().route("/value", get(|| async { "whole" })))
        .build();
    let internal = HostRoute::builder()
        .listener(Listener::Internal)
        .path("/v1/ref-internal")
        .router(Router::new().route("/value", get(|| async { "internal" })))
        .build();
    (vec![route, whole, internal], document)
}

async fn assert_host_route_documents(config: ServerConfig, host: &'static [Surface]) {
    for (whole, method) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut config = config.clone();
        configure(&mut config);
        config.release.insert("host_surface".into(), whole);
        config.release.insert("another_host_surface".into(), method);
        let (routes, document) = documented_host_routes();
        let activity_email = default_notifier(&config.notifier, &EmailSettings::default())
            .capabilities()
            .offers_email(EmailClass::Activity);
        let builder = Server::builder(config)
            .release(host)
            .openapi(document)
            .routes(routes);
        let (serving, (public, internal, _)) = serve(builder).await;
        let public = public.unwrap();
        let discovery = mounted_body(
            &mounted_request(internal, ("GET", "/v1/discovery", None, "", "")).await,
            200,
        );
        assert_eq!(surfaces_on(&discovery, "host_surface"), whole);
        assert_eq!(surfaces_on(&discovery, "another_host_surface"), method);
        assert_host_documents(public, internal, &discovery).await;
        assert_documented_routes(
            public,
            internal,
            &discovery,
            HOST_DOCUMENTED_ROUTES,
            activity_email,
        )
        .await;
        let status = if surfaces_on(&discovery, "host_surface") {
            405
        } else {
            501
        };
        for (address, path) in [(internal, "/v1/ref/split"), (public, "/api/v1/ref/split")] {
            let response = mounted_request(address, ("DELETE", path, None, "", "")).await;
            mounted_body(&response, status);
        }
        serving.abort();
        let _ = serving.await;
    }
}

#[tokio::test]
async fn unknown_release_surface_starts_and_names_it() {
    let fixture = Fixture::new().await;
    let log_path = fixture.directory.path().join("release.log");
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(File::create(&log_path).unwrap())
        .finish();
    let mut overrides = Value::Object(
        ABSENT_SURFACES
            .iter()
            .copied()
            .map(|name| (name.to_owned(), json!(true)))
            .collect(),
    );
    overrides["web_api"] = json!(false);
    let sources = configuration_sources(&fixture, overrides.clone());
    let actual = reported(ServerConfig::load(&sources).unwrap(), &[])
        .with_subscriber(subscriber)
        .await;
    for name in overrides.as_object().unwrap().keys() {
        assert!(!actual[name], "{name} must remain off");
    }
    assert!(actual["mcp"]);
    let output = fs::read_to_string(log_path).unwrap();
    assert!(output.contains("release.unknown_surface"), "{output}");
    assert!(
        output.contains("release.webhooks is ignored: unknown surface"),
        "{output}"
    );
    for name in ABSENT_SURFACES {
        assert!(
            output.contains(&format!("release.{name} is ignored: unknown surface")),
            "{output}"
        );
    }
    fixture.close().await;
}

#[tokio::test]
async fn non_boolean_release_override_refuses_loading_with_its_key() {
    let fixture = Fixture::new().await;
    for value in ["true", "false"] {
        for values in [
            json!({"release": {"personal_spaces": value}}),
            json!({"release.personal_spaces": value}),
        ] {
            let sources = configuration_values(&fixture, values);
            let actual = reported(ServerConfig::load(&sources).unwrap(), &[]).await;
            assert_eq!(actual["personal_spaces"], value == "true");
        }
    }
    for value in [
        json!(1),
        json!(0.5),
        json!("yes"),
        json!(null),
        json!([]),
        json!({}),
    ] {
        for values in [
            json!({"release": {"personal_spaces": value}}),
            json!({"release.personal_spaces": value}),
        ] {
            let sources = configuration_values(&fixture, values);
            let error = ServerConfig::load(&sources).unwrap_err();
            assert!(
                matches!(&error, SectionsError::Invalid { key, .. } if key == "release.personal_spaces"),
                "{error}"
            );
        }
    }
    let mut sources = configuration_sources(&fixture, json!({}));
    sources
        .environment
        .insert("LOREBAY__RELEASE__WEB_API".into(), "1".into());
    let error = ServerConfig::load(&sources).unwrap_err();
    assert!(
        matches!(&error, SectionsError::Invalid { key, .. } if key == "release.web_api"),
        "{error}"
    );
    fixture.close().await;
}

pub(super) const CORE_SURFACES: &[&str] = &[
    "account_deletion",
    "achievement_requests",
    "activity",
    "agent_registry",
    "agent_view",
    "api_reference",
    "appearance",
    "audit_log",
    "cli_sign_in",
    "comments",
    "connector",
    "feed",
    "figures",
    "files_page",
    "focused_view",
    "home",
    "inbox",
    "live",
    "live_view",
    "mcp",
    "me_tab",
    "members",
    "my_agents",
    "namespace_page",
    "namespace_settings",
    "notifications",
    "oauth",
    "opened_signal",
    "overview",
    "personal_spaces",
    "pins",
    "presence",
    "previews",
    "profile",
    "recovery",
    "returned_failed",
    "rich_previews",
    "search_by_key",
    "search_by_name",
    "second_step",
    "seen_state",
    "server_settings",
    "short_links",
    "sign_in",
    "sign_in_security",
    "sign_up",
    "single_key_shortcuts",
    "social_sign_in",
    "space_pages",
    "space_settings",
    "step_up",
    "suggestions",
    "unsubscribe",
    "uploads",
    "web",
    "web_api",
    "web_uploads",
];
pub(super) const DEFAULT_OFF_SURFACES: &str = "comments personal_spaces";
const REMOVED_FROM_ORG: &str = "was removed from Our organization";
const ABSENT_SURFACES: &[&str] = &[
    "admin_links",
    "another_host_surface",
    "board",
    "canvas",
    "copy_done_condition",
    "file_search",
    "goal_check_forms",
    "goal_map",
    "goal_page",
    "goals_timeline",
    "host_surface",
    "knowledge_search",
    "knowledge_view",
    "layout_versions",
    "lenses",
    "library_view",
    "mutes",
    "nudges",
    "passkey",
    "quick_cards",
    "recent_files",
    "space_looks",
    "space_order",
    "system_sources",
    "target_readings",
    "template_suggestions",
    "tokens",
    "track_record",
    "trim",
    "unknown_surface",
    "webhooks",
];

fn configuration_sources(fixture: &Fixture, release: Value) -> SectionSources {
    configuration_values(fixture, json!({"release": release}))
}

fn configuration_values(fixture: &Fixture, values: Value) -> SectionSources {
    let path = fixture.directory.path().join("release.json");
    let mut config = json!({
        "database_url": fixture.config.database_url,
        "data_directory": fixture.config.data_directory,
        "identity": {"hash_key": TEST_HASH_KEY},
    });
    config
        .as_object_mut()
        .unwrap()
        .extend(values.as_object().unwrap().clone());
    fs::write(&path, config.to_string()).unwrap();
    SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(path))
        .build()
}

async fn reported(config: ServerConfig, host: &'static [Surface]) -> BTreeMap<String, bool> {
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/docs")
        .router(Router::new().route("/released", get(report_released)))
        .build();
    let router = Server::builder(config)
        .release(host)
        .routes(vec![route])
        .build()
        .await
        .unwrap();
    let response = router
        .clone()
        .oneshot(Request::get("/docs/released").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let released: BTreeMap<String, bool> = serde_json::from_slice(&body).unwrap();
    let response = call(&router, "GET", "/api/v1/discovery", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer = response_json(response).await;
    let mut expected = Vec::new();
    for name in CORE_SURFACES
        .iter()
        .copied()
        .chain(host.iter().map(|surface| surface.0))
    {
        if released[name] && !expected.contains(&name) {
            expected.push(name);
        }
    }
    let mut surfaces = answer["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|surface| surface.as_str().unwrap())
        .collect::<Vec<_>>();
    surfaces.sort_unstable();
    expected.sort_unstable();
    assert_eq!(surfaces, expected);
    released
}

async fn report_released(State(released): State<Released>) -> Json<BTreeMap<&'static str, bool>> {
    Json(
        CORE_SURFACES
            .iter()
            .copied()
            .chain(ABSENT_SURFACES.iter().copied())
            .map(|name| (name, released.contains(Surface(name))))
            .collect(),
    )
}

#[tokio::test]
async fn unreleased_surface_answers_not_released() {
    let mut fixture = Fixture::new().await;
    let token = sign_in(&mut fixture).await;
    for name in ["mcp", "audit_log", "sign_in_security", "social_sign_in"] {
        fixture.config.release.insert(name.into(), false);
    }
    let host = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref")
        .surface(Some(Surface("personal_spaces")))
        .limits(
            RouteLimits::builder()
                .body_limit(1_usize)
                .media_types(vec!["application/octet-stream"])
                .build(),
        )
        .router(Router::new().route(
            "/closed",
            post(|Json(body): Json<Value>| async { Json(body) }),
        ))
        .build();
    let router = Server::builder(fixture.config.clone())
        .routes(vec![host])
        .build()
        .await
        .unwrap();
    for (method, path, feature) in [
        (
            "GET",
            "/mcp/team/00000000-0000-7000-8000-000000000001",
            "mcp",
        ),
        ("GET", "/api/v1/ref/closed", "personal_spaces"),
        ("GET", "/api/v1/namespaces/team/audit-events", "audit_log"),
    ] {
        let response = call(&router, method, path, None).await;
        assert_unsupported(response, feature).await;
    }
    for bearer in [None, Some(token.as_str())] {
        assert_unsupported(
            call(&router, "POST", "/api/v1/ref/closed", bearer).await,
            "personal_spaces",
        )
        .await;
    }
    assert_closed_comment_routes(&router).await;
    assert_closed_identity_routes(&router, &fixture.config).await;
    let denied = call(&router, "POST", "/api/v1/ref/closed", Some("bad")).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()["www-authenticate"], "Bearer");
    assert_eq!(response_json(denied).await["code"], "auth.unauthorized");
    let oversized = Request::builder()
        .method("POST")
        .uri("/api/v1/ref/closed")
        .header("content-type", "application/octet-stream")
        .header("content-length", "2")
        .body(Body::from("{}"))
        .unwrap();
    assert_unsupported(router.oneshot(oversized).await.unwrap(), "personal_spaces").await;
    fixture.close().await;
}

#[tokio::test]
async fn server_settings_off_hides_setup_link_command_and_refuses_route() {
    let mut fixture = Fixture::new().await;
    fixture
        .config
        .release
        .insert("server_settings".into(), false);
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let path = "/api/v1/server/accounts/alice/setup-links";
    assert_unsupported(call(&router, "POST", path, None).await, "server_settings").await;
    let discovery = response_json(call(&router, "GET", "/v1/discovery", None).await).await;
    let commands = discovery["commands"].as_array().unwrap();
    assert!(
        !commands
            .iter()
            .any(|command| { command["group"] == "server" && command["verb"] == "setup-link" })
    );
    fixture.close().await;
}

#[tokio::test]
async fn returned_failed_off_refuses_the_matched_route_on_both_listeners() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture
        .config
        .release
        .insert("returned_failed".into(), false);
    let (serving, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
    for path in [
        "/v1/namespaces/team/figures/returned-failed?limit=invalid",
        "/v1/namespaces/team/spaces/operations/tasks/outcomes?limit=invalid",
    ] {
        for (address, path) in [
            (public.unwrap(), format!("/api{path}")),
            (internal, path.to_owned()),
        ] {
            let response = mounted_request(address, ("POST", &path, None, "", "")).await;
            assert!(response.starts_with("HTTP/1.1 501"), "{response}");
            assert_preview_problem(&response, "returned_failed", Some(7));
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn returned_failed_refuses_invalid_paging_by_field() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "figure-users.json",
        &["alice"],
    ));
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let figure = "/v1/namespaces/team/figures/returned-failed?space=operations";
    for (query, field) in [("limit=-1", "limit"), ("cursor=one&cursor=two", "cursor")] {
        let refusal = json_call(
            internal,
            ("GET", &format!("{figure}&{query}")),
            &alice,
            Value::Null,
            422,
        )
        .await;
        assert_eq!(refusal["code"], "validation.failed");
        assert_eq!(refusal["errors"][0]["field"], field);
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_closed_identity_routes(router: &Router, config: &ServerConfig) {
    for (method, path) in [
        ("GET", "/api/v1/me/identities"),
        ("POST", "/api/v1/me/identities"),
        ("DELETE", "/api/v1/me/identities/id"),
    ] {
        assert_unsupported(call(router, method, path, None).await, "sign_in_security").await;
    }
    for (method, path) in [
        ("PUT", "/api/v1/me/identities"),
        ("GET", "/api/v1/me/identities/id"),
    ] {
        let response = call(router, method, path, None).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response_json(response).await["code"],
            "validation.method_not_allowed"
        );
    }
    let mut social_off = config.clone();
    configure(&mut social_off);
    social_off.release.insert("sign_in_security".into(), true);
    social_off.release.insert("social_sign_in".into(), false);
    let (serving, (public, internal, _)) = serve(Server::builder(social_off)).await;
    for (address, path) in [
        (public.unwrap(), "/api/v1/me/identities"),
        (internal, "/v1/me/identities"),
    ] {
        let response = mounted_request(address, ("POST", path, None, "", "")).await;
        assert_preview_problem(&response, "social_sign_in", Some(7));
    }
    serving.abort();
    let _ = serving.await;
}

async fn assert_closed_comment_routes(router: &Router) {
    for record in [
        "files/F-1",
        "knowledge/%6B-999",
        "knowledge/proposals/00000000-0000-7000-8000-000000000001",
        "tasks/T-1",
    ] {
        let path = format!("/api/v1/namespaces/team/spaces/team/{record}/comments");
        for (method, suffix) in [("GET", ""), ("POST", ""), ("PATCH", "/1"), ("DELETE", "/1")] {
            assert_unsupported(
                call(router, method, &format!("{path}{suffix}"), None).await,
                "comments",
            )
            .await;
        }
        let head = call(router, "HEAD", &path, None).await;
        assert_eq!(head.status(), StatusCode::NOT_IMPLEMENTED);
    }
    let entry = "/api/v1/namespaces/team/spaces/team/knowledge/K-999/comments/bad";
    assert_unsupported(call(router, "PUT", entry, None).await, "comments").await;
    let invalid_bearer = call(router, "PATCH", entry, Some("bad")).await;
    assert_eq!(invalid_bearer.status(), StatusCode::UNAUTHORIZED);
    assert_unsupported(
        call(
            router,
            "POST",
            "/api/v1/namespaces/team/spaces/team/requests/R-1/comments",
            None,
        )
        .await,
        "comments",
    )
    .await;
}

#[tokio::test]
async fn callback_signature_is_checked_before_the_release_gate() {
    for released in [false, true] {
        let mut fixture = Fixture::new().await;
        fixture
            .config
            .release
            .insert("ref_callbacks".into(), released);
        let (router, calls) = callback_router(&fixture).await;
        for (method, signature, expected) in [
            (Method::POST, None, 401),
            (Method::POST, Some("wrong"), 401),
            (Method::GET, Some("wrong"), 401),
            (
                Method::POST,
                Some("signed:{\"ref\":1}"),
                if released { 200 } else { 501 },
            ),
            (
                Method::GET,
                Some("signed:{\"ref\":1}"),
                if released { 405 } else { 501 },
            ),
        ] {
            let before = calls.load(Ordering::SeqCst);
            let response = router
                .clone()
                .oneshot(callback_request(method, signature))
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            assert_eq!(
                calls.load(Ordering::SeqCst),
                before + usize::from(expected == 200)
            );
            match expected {
                200 => assert_eq!(
                    to_bytes(response.into_body(), usize::MAX).await.unwrap(),
                    r#"{"ref":1}"#
                ),
                401 => assert_eq!(
                    response_json(response).await["code"],
                    "ref.signature_invalid"
                ),
                501 => assert_unsupported(response, "ref_callbacks").await,
                _ => {}
            }
        }
        fixture.close().await;
    }
}

#[tokio::test]
async fn callback_closes_http_connection_before_oversized_body_arrives() {
    let fixture = Fixture::new().await;
    let (router, _) = callback_router(&fixture).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder().http1_only().build().unwrap();
    let url = format!("http://{address}/api/v1/ref/callbacks");
    let response = client
        .post(&url)
        .header("content-length", "10")
        .header("content-type", "application/json")
        .body(reqwest::Body::wrap_stream(stream::pending::<
            Result<Bytes, Infallible>,
        >()))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(response.headers()["connection"], "close");
    let response = client
        .post(&url)
        .header("ref-signature", "signed:{\"ref\":1}")
        .header("content-type", "application/json")
        .body("{\"ref\":1}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn callback_refuses_oversized_body_before_checking_signature() {
    let fixture = Fixture::new().await;
    let limits = RouteLimits::builder().body_limit(9_usize).build();
    let (router, calls, checks) = callback_router_with(&fixture, limits, false).await;
    let mut declared = callback_request(Method::POST, None);
    declared
        .headers_mut()
        .insert("content-length", "10".parse().unwrap());
    let chunked = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/ref/callbacks")
        .header("content-type", "application/json")
        .body(Body::from_stream(stream::iter([
            Ok::<_, Infallible>(Bytes::from_static(b"12345")),
            Ok(Bytes::from_static(b"67890")),
        ])))
        .unwrap();
    for request in [declared, chunked] {
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(response.headers()["connection"], "close");
        assert_eq!(
            response_json(response).await["code"],
            "validation.payload_too_large"
        );
    }
    let mut wrong_type = callback_request(Method::POST, Some("signed:{\"ref\":1}"));
    wrong_type
        .headers_mut()
        .insert("content-type", "text/plain".parse().unwrap());
    let response = router.oneshot(wrong_type).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        response_json(response).await["code"],
        "validation.unsupported_media_type"
    );
    assert_eq!(checks.load(Ordering::SeqCst), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    fixture.close().await;
}

#[tokio::test]
async fn callback_bounds_body_and_handler_waits() {
    let fixture = Fixture::new().await;
    assert_callback_timeouts(&fixture).await;
    fixture.close().await;
}

async fn assert_callback_timeouts(fixture: &Fixture) {
    let short = Duration::from_millis(25);
    let long = Duration::from_millis(500);
    for (body_idle, body_whole) in [(short, long), (long, short)] {
        let limits = RouteLimits::builder()
            .body_limit(9_usize)
            .body_idle(body_idle)
            .body_whole(body_whole)
            .build();
        let (router, calls, checks) = callback_router_with(fixture, limits, false).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::builder().http1_only().build().unwrap();
        let url = format!("http://{address}/api/v1/ref/callbacks");
        let response = client
            .post(&url)
            .header("content-type", "application/json")
            .body(reqwest::Body::wrap_stream(stream::pending::<
                Result<Bytes, Infallible>,
            >()))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::REQUEST_TIMEOUT);
        assert_eq!(response.headers()["connection"], "close");
        let body: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(body["code"], "request.timeout");
        assert_eq!(checks.load(Ordering::SeqCst), 0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let next = client
            .post(&url)
            .header("ref-signature", "signed:")
            .send()
            .await
            .unwrap();
        assert_eq!(next.status(), reqwest::StatusCode::OK);
        serving.abort();
        let _ = serving.await;
    }
    let limits = RouteLimits::builder()
        .body_limit(9_usize)
        .timeout(long)
        .build();
    let (router, calls, checks) = callback_router_with(fixture, limits, true).await;
    let response = router
        .oneshot(callback_request(Method::POST, Some("signed:{\"ref\":1}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response_json(response).await["code"], "server.timeout");
    assert_eq!(checks.load(Ordering::SeqCst), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

fn callback_request(method: Method, signature: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/v1/ref/callbacks")
        .header("content-type", "application/json");
    if let Some(signature) = signature {
        request = request.header("ref-signature", signature);
    }
    request.body(Body::from(r#"{"ref":1}"#)).unwrap()
}

async fn callback_router(fixture: &Fixture) -> (Router, Arc<AtomicUsize>) {
    let limits = RouteLimits::builder().body_limit(9_usize).build();
    let (router, calls, _) = callback_router_with(fixture, limits, false).await;
    (router, calls)
}

#[expect(
    clippy::result_large_err,
    reason = "the signature callback returns the shared Problem type"
)]
async fn callback_router_with(
    fixture: &Fixture,
    limits: RouteLimits,
    hang: bool,
) -> (Router, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let checks = Arc::new(AtomicUsize::new(0));
    let checked = checks.clone();
    let signature = SignatureCheck::new(move |headers, body| {
        checked.fetch_add(1, Ordering::SeqCst);
        if headers.get("ref-signature").map(|value| value.as_bytes())
            == Some([b"signed:", body].concat().as_slice())
        {
            return Ok(());
        }
        Err(Problem::builder()
            .code(
                ErrorCode::builder()
                    .code("ref.signature_invalid")
                    .status(401_u16)
                    .title("Invalid signature")
                    .exit_code(3_u8)
                    .build(),
            )
            .detail("The callback signature is missing or invalid.")
            .build())
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let handler = post(move |body: Bytes| async move {
        if hang {
            pending::<()>().await;
        }
        counter.fetch_add(1, Ordering::SeqCst);
        body
    });
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/ref/callbacks")
        .surface(Some(Surface("ref_callbacks")))
        .signature(Some(signature))
        .limits(limits)
        .router(Router::new().route("/", handler))
        .build();
    let router = Server::builder(fixture.config.clone())
        .release(&[Surface("ref_callbacks")])
        .routes(vec![route])
        .build()
        .await
        .unwrap();
    (router, calls, checks)
}

async fn departed_agent_token(fixture: &mut Fixture) -> String {
    let token = Arc::new(Mutex::new(String::new()));
    let out = token.clone();
    with_auth(fixture, async |auth, _| {
        let sess = sign_in_session(&auth).await?;
        let cid = register_client(&auth, "Rel").await?;
        let code = approve_code(&auth, &cid, sess["access_token"].as_str().unwrap()).await?;
        let tok = exchange_code(&auth, &cid, &code).await?;
        *out.lock().await = tok["access_token"].as_str().unwrap().to_owned();
        Ok(())
    })
    .await
    .unwrap();
    let users = write_users_file(fixture.directory.path(), "release-users.json", &["bob"]);
    fixture.config.users_file = Some(users);
    token.lock().await.clone()
}

#[tokio::test]
async fn unreleased_surface_verifies_a_sent_credential_first() {
    let mut fixture = Fixture::new().await;
    let dep = departed_agent_token(&mut fixture).await;
    let token = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let ended_token = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let open = users_file_builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let logout = call(&open, "DELETE", "/api/v1/sign-in", Some(&ended_token)).await;
    assert_eq!(logout.status(), StatusCode::OK);
    drop(open);
    fixture.config.release.insert("web_api".into(), false);
    fixture.config.release.insert("mcp".into(), false);
    fixture.config.release.insert("audit_log".into(), false);
    let router = users_file_builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    for (method, path) in [
        ("POST", "/api/v1/namespaces/team/spaces"),
        ("POST", "/api/v1/sign-in"),
        ("GET", "/api/v1/namespaces"),
        ("GET", "/api/v1/namespaces/team/audit-events"),
    ] {
        assert_unsupported(call(&router, method, path, None).await, "web_api").await;
        for (cred, expected_code, expected_detail) in [
            ("bad", "auth.unauthorized", "Sign in to continue."),
            (ended_token.as_str(), "cli_sign_in.ended", "was signed out"),
            (dep.as_str(), "agent_sign_in.ended", REMOVED_FROM_ORG),
        ] {
            let response = call(&router, method, path, Some(cred)).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(response.headers()["www-authenticate"], "Bearer");
            let body = response_json(response).await;
            assert_eq!(body["code"], expected_code);
            assert!(
                body["detail"].as_str().unwrap().contains(expected_detail),
                "{body}"
            );
            assert_eq!(body["exit_code"], 3);
        }
        assert_unsupported(call(&router, method, path, Some(&token)).await, "web_api").await;
    }
    assert_no_bootstrap_browser_off_gate().await;
    let mcp_path = "/mcp/team/00000000-0000-7000-8000-000000000001";
    assert_unsupported(call(&router, "POST", mcp_path, None).await, "mcp").await;
    let response = call(&router, "POST", mcp_path, Some("bad")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{mcp_path}\"",
            "http://127.0.0.1:8080"
        )
    );
    fixture.close().await;
    for overrides in [json!({}), json!({"previews": false, "rich_previews": true})] {
        assert_preview_operations(overrides).await;
    }
}

#[tokio::test]
async fn surface_without_a_caller_verifier_answers_501_before_credentials() {
    let mut fixture = Fixture::new().await;
    fixture.config.release.insert("oauth".into(), false);
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    for path in [
        "/api/oauth/token",
        "/api/oauth/jwks",
        "/api/oauth/register",
        "/.well-known/oauth-authorization-server/api",
    ] {
        assert_unsupported(call(&router, "DELETE", path, Some("bad")).await, "oauth").await;
    }
    fixture.close().await;
    for base in [None, Some("https://lorebay.test/previews/edge")] {
        for overrides in [
            json!({}),
            json!({"previews": false, "rich_previews": false}),
        ] {
            assert_public_previews(base, overrides).await;
        }
    }
}

const PREVIEW_OPERATIONS: &[&str] = &[
    "/v1/namespaces/team/preview-grants",
    "/v1/namespaces/team/preview-grants/renewals",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview/text",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview/listing",
];

async fn assert_preview_operations(overrides: Value) {
    let previews_released = overrides["previews"] != false;
    let fixture = Fixture::new().await;
    let sources = configuration_sources(&fixture, overrides);
    let mut config = ServerConfig::load(&sources).unwrap();
    configure(&mut config);
    config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "previews-users.json",
        &["alice"],
    ));
    let api_base = "http://127.0.0.1:8080/api";
    let (serving, addresses) = serve(users_file_builder(config)).await;
    let public = addresses.0.unwrap();
    let internal = addresses.1;
    let tokens = network_cli_credentials(public, internal, api_base).await;
    let bearer = tokens["access_token"].as_str().unwrap();
    for (address, prefix, authority) in [
        (public, "/api", "127.0.0.1:8080".to_owned()),
        (internal, "", internal.to_string()),
    ] {
        assert_preview_operation_listener(address, prefix, &authority, bearer, previews_released)
            .await;
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_preview_operation_listener(
    address: SocketAddr,
    prefix: &str,
    authority: &str,
    bearer: &str,
    previews_released: bool,
) {
    for path in PREVIEW_OPERATIONS {
        let response = mounted_request_at(
            address,
            authority,
            (
                "DELETE",
                &format!("{prefix}{path}"),
                None,
                "Content-Type: text/plain\r\n",
                "invalid JSON",
            ),
        )
        .await;
        if prefix == "/api" {
            assert_eq!(mounted_body(&response, 404)["code"], "not_found.generic");
        } else if previews_released {
            assert_eq!(
                mounted_body(&response, 405)["code"],
                "validation.method_not_allowed"
            );
        } else {
            assert_preview_problem(&response, "previews", Some(7));
        }
    }
    if prefix.is_empty() {
        for path in &PREVIEW_OPERATIONS[0..2] {
            let request = (
                "POST",
                *path,
                Some(bearer),
                "Content-Type: application/json\r\n",
                "{}",
            );
            let response = mounted_request_at(address, authority, request).await;
            if previews_released {
                assert_eq!(mounted_body(&response, 403)["code"], "caller.browser_only");
            } else {
                assert_preview_problem(&response, "previews", Some(7));
            }
        }
    }
    if previews_released && prefix.is_empty() {
        for path in &PREVIEW_OPERATIONS[2..5] {
            let request = ("GET", *path, Some(bearer), "", "");
            let response = mounted_request_at(address, authority, request).await;
            assert_eq!(mounted_body(&response, 403)["code"], "caller.browser_only");
        }
    }
    // With previews off, the gate checks the sign-in before it answers 501.
    if !previews_released && prefix.is_empty() {
        assert_preview_grant_bearers(address, authority, bearer).await;
    }
}

async fn assert_preview_grant_bearers(address: SocketAddr, authority: &str, bearer: &str) {
    let path = PREVIEW_OPERATIONS[4];
    for token in ["bad", bearer] {
        let response = mounted_request_at(
            address,
            authority,
            (
                "POST",
                path,
                Some(token),
                "Content-Type: application/json\r\n",
                r#"{"purpose":"media"}"#,
            ),
        )
        .await;
        if token == "bad" {
            assert!(
                response
                    .to_ascii_lowercase()
                    .contains("www-authenticate: bearer\r\n"),
                "{response}"
            );
            assert_eq!(mounted_body(&response, 401)["code"], "auth.unauthorized");
        } else {
            assert_preview_problem(&response, "previews", Some(7));
        }
    }
}

async fn assert_public_previews(base: Option<&str>, overrides: Value) {
    let previews_released = overrides["previews"] != false;
    let rich_released = overrides["rich_previews"] != false;
    let fixture = Fixture::new().await;
    let sources = configuration_sources(&fixture, overrides);
    let mut config = ServerConfig::load(&sources).unwrap();
    config.bases.previews = base.map(str::to_owned);
    configure(&mut config);
    let (serving, addresses) = serve(Server::builder(config)).await;
    let public = addresses.0.unwrap();
    let (authority, prefix) = base.map_or(("127.0.0.1:8080", ""), |_| {
        ("lorebay.test", "/previews/edge")
    });
    for (suffix, surface) in [
        ("still/not-a-width", "previews"),
        ("display", "previews"),
        ("pages/not-a-page", "previews"),
        ("pages/not-a-page/strip", "previews"),
        ("sprite", "previews"),
        ("media", "rich_previews"),
        ("live", "rich_previews"),
        ("tab", "rich_previews"),
        ("tab/renewals", "rich_previews"),
    ] {
        // The routes that serve images, media and live frames are checked below.
        if previews_released && surface == "previews"
            || rich_released && matches!(suffix, "media" | "live" | "tab" | "tab/renewals")
        {
            continue;
        }
        let path = format!("{prefix}/previews/invalid-token/{suffix}");
        let response =
            mounted_request_at(public, authority, ("GET", &path, Some("bad"), "", "")).await;
        assert_preview_problem(&response, surface, None);
    }
    let released = (previews_released, rich_released);
    assert_preview_http_ordering(public, authority, (prefix, released)).await;
    assert_render_source(
        [public, addresses.1, addresses.2.unwrap()],
        previews_released,
    )
    .await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_render_source([public, internal, render]: [SocketAddr; 3], released: bool) {
    let path = "/render-sources/not-an-attempt";
    for (method, status, code) in [
        ("GET", 403, "render.grant_refused"),
        ("PATCH", 405, "validation.method_not_allowed"),
    ] {
        let call = (method, path, Some("bad"), "", "");
        let response = mounted_request_at(render, &render.to_string(), call).await;
        if released {
            let problem = mounted_body(&response, status);
            assert_eq!(problem["code"], code);
            assert!(problem.get("exit_code").is_none(), "{response}");
        } else {
            assert_preview_problem(&response, "previews", None);
        }
    }
    for address in [public, internal] {
        let call = ("GET", path, Some("bad"), "", "");
        let response = mounted_request_at(address, &address.to_string(), call).await;
        mounted_body(&response, 404);
    }
}

async fn assert_preview_http_ordering(
    address: SocketAddr,
    authority: &str,
    (prefix, (previews_released, rich_released)): (&str, (bool, bool)),
) {
    let text = "Content-Type: text/plain\r\n";
    let ended = "This preview has ended. Open the file again in Lorebay.";
    for (method, headers, body, status, detail) in [
        ("GET", "", "", 403, ended),
        ("HEAD", "", "", 403, ""),
        (
            "PATCH",
            text,
            "invalid JSON",
            405,
            "This preview doesn't take PATCH.",
        ),
        ("GET", text, "x", 415, "This call doesn't take text/plain."),
    ] {
        for (suffix, released) in [
            ("still/240", previews_released),
            ("display", previews_released),
            ("pages/1", previews_released),
            ("pages/1/strip", previews_released),
            ("sprite", previews_released),
            ("media", rich_released),
        ] {
            let path = format!("{prefix}/previews/invalid-token/{suffix}");
            let call = (method, path.as_str(), Some("bad"), headers, body);
            let response = mounted_request_at(address, authority, call).await;
            let status = if released { status } else { 501 };
            let (head, sent) = response.split_once("\r\n\r\n").unwrap();
            assert!(
                head.starts_with(&format!("HTTP/1.1 {status} ")),
                "{response}"
            );
            assert!(!response.contains("invalid-token"), "{response}");
            // The web base adds a second policy, a preview base of its own doesn't.
            assert_preview_headers(head, if prefix.is_empty() { 2 } else { 1 });
            if method == "HEAD" {
                assert_eq!(sent, "");
                continue;
            }
            let problem = mounted_body(&response, status);
            assert!(problem.get("exit_code").is_none(), "{response}");
            assert!(!released || problem["detail"] == detail, "{response}");
        }
    }
    assert_live_http_ordering(address, authority, prefix, rich_released).await;
    assert_tab_http_ordering(address, authority, prefix, rich_released).await;
    let unknown = format!("{prefix}/previews/x");
    let response = mounted_request_at(address, authority, ("GET", &unknown, None, "", "")).await;
    mounted_body(&response, 404);
}

async fn assert_tab_http_ordering(
    address: SocketAddr,
    authority: &str,
    prefix: &str,
    rich_released: bool,
) {
    let text = "Content-Type: text/plain\r\n";
    let ended = "This preview has ended. Open the file again in Lorebay.";
    let policies = if prefix.is_empty() { 2 } else { 1 };
    let cases = [
        ("tab", "GET", "", "", 403, "previews.grant_refused", ended),
        ("tab", "HEAD", "", "", 403, "", ""),
        (
            "tab",
            "PATCH",
            text,
            "invalid JSON",
            405,
            "validation.method_not_allowed",
            "This preview doesn't take PATCH.",
        ),
        (
            "tab",
            "GET",
            text,
            "x",
            415,
            "validation.unsupported_media_type",
            "This call doesn't take text/plain.",
        ),
        (
            "tab/renewals",
            "POST",
            "",
            "",
            403,
            "previews.grant_refused",
            ended,
        ),
        (
            "tab/renewals",
            "GET",
            "",
            "",
            405,
            "validation.method_not_allowed",
            "This preview doesn't take GET.",
        ),
        (
            "tab/renewals",
            "POST",
            text,
            "x",
            415,
            "validation.unsupported_media_type",
            "This call doesn't take text/plain.",
        ),
    ];
    for (suffix, method, headers, body, status, code, detail) in cases {
        let path = format!("{prefix}/previews/invalid-token/{suffix}");
        let case = (path.as_str(), method, headers, body, status, code, detail);
        assert_tab_ordering_case(address, authority, policies, rich_released, case).await;
    }
}

async fn assert_tab_ordering_case(
    address: SocketAddr,
    authority: &str,
    policies: usize,
    rich_released: bool,
    (path, method, headers, body, status, code, detail): (&str, &str, &str, &str, u16, &str, &str),
) {
    let call = (method, path, Some("bad"), headers, body);
    let response = mounted_request_at(address, authority, call).await;
    let expected_status = if rich_released { status } else { 501 };
    let (head, sent) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        head.starts_with(&format!("HTTP/1.1 {expected_status} ")),
        "{response}"
    );
    assert_preview_headers(head, policies);
    if method == "HEAD" {
        assert_eq!(sent, "");
        return;
    }
    let problem = mounted_body(&response, expected_status);
    assert!(problem.get("exit_code").is_none(), "{response}");
    if rich_released {
        assert_eq!(problem["code"], code, "{response}");
        if !detail.is_empty() {
            assert_eq!(problem["detail"], detail, "{response}");
        }
    }
}

async fn assert_live_http_ordering(
    address: SocketAddr,
    authority: &str,
    prefix: &str,
    rich_released: bool,
) {
    let text = "Content-Type: text/plain\r\n";
    let ended = "This preview has ended. Open the file again in Lorebay.";
    let live = format!("{prefix}/previews/invalid-token/live");
    for (method, headers, body, status, code, detail) in [
        ("GET", "", "", 404, "not_found.generic", ""),
        ("HEAD", "", "", 404, "", ""),
        (
            "GET",
            "Sec-Fetch-Dest: iframe\r\n",
            "",
            403,
            "previews.grant_refused",
            ended,
        ),
        ("HEAD", "Sec-Fetch-Dest: iframe\r\n", "", 403, "", ""),
        (
            "PATCH",
            text,
            "invalid JSON",
            405,
            "validation.method_not_allowed",
            "This preview doesn't take PATCH.",
        ),
        (
            "GET",
            text,
            "x",
            415,
            "validation.unsupported_media_type",
            "This call doesn't take text/plain.",
        ),
    ] {
        let call = (method, live.as_str(), Some("bad"), headers, body);
        let response = mounted_request_at(address, authority, call).await;
        let expected_status = if rich_released { status } else { 501 };
        let (head, sent) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            head.starts_with(&format!("HTTP/1.1 {expected_status} ")),
            "{response}"
        );
        assert_preview_headers(head, if prefix.is_empty() { 2 } else { 1 });
        if method == "HEAD" {
            assert_eq!(sent, "");
            continue;
        }
        let problem = mounted_body(&response, expected_status);
        assert!(problem.get("exit_code").is_none(), "{response}");
        if rich_released {
            assert_eq!(problem["code"], code, "{response}");
            if !detail.is_empty() {
                assert_eq!(problem["detail"], detail, "{response}");
            }
        }
    }
}

fn assert_preview_headers(head: &str, policies: usize) {
    let head = head.to_ascii_lowercase() + "\r\n";
    for line in [
        "content-type: application/problem+json",
        "cache-control: no-store",
        "referrer-policy: no-referrer",
        "x-content-type-options: nosniff",
        "content-security-policy: sandbox; default-src 'none'",
    ] {
        assert!(head.contains(&format!("\r\n{line}\r\n")), "{head}");
    }
    assert_eq!(head.matches("content-security-policy:").count(), policies);
}

fn assert_preview_problem(response: &str, surface: &str, exit_code: Option<u8>) {
    assert!(
        response
            .to_ascii_lowercase()
            .contains("content-type: application/problem+json\r\n"),
        "{response}"
    );
    let mut expected = json!({
        "type": "about:blank", "title": "Feature unsupported", "status": 501,
        "code": "server.feature_unsupported",
        "detail": format!("This Lorebay server doesn't support {}.", surface.replace('_', "-")),
    });
    if let Some(code) = exit_code {
        expected["exit_code"] = json!(code);
    }
    assert_eq!(mounted_body(response, 501), expected);
}

#[tokio::test]
async fn health_is_never_gated() {
    let mut fixture = Fixture::new().await;
    for surface in CORE_SURFACES.iter().copied() {
        fixture.config.release.insert(surface.into(), false);
    }
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    for path in ["/healthz", "/readyz"] {
        let response = call(&router, "GET", path, Some("bad")).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await, json!({"status":"ok"}));
    }
    let response = call(&router, "GET", "/api/v1/discovery", Some("bad")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["surfaces"], json!([]));
    fixture.close().await;
}

async fn assert_no_bootstrap_browser_off_gate() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "off-gate-alice-bob.json",
        &["alice", "bob"],
    ));
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let session = mounted_body(
        &mounted_request(
            internal,
            (
                "POST",
                "/v1/me/sessions",
                None,
                &format!(
                    "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\n\
                     Lorebay-Client-Address: 127.0.0.1\r\n"
                ),
                r#"{"method":"password","login":"alice","password":"test-password"}"#,
            ),
        )
        .await,
        201,
    );
    let token = session["access_token"].as_str().unwrap();
    serving.abort();
    let _ = serving.await;
    let mut config = fixture.config.clone();
    config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "off-gate-bob.json",
        &["bob"],
    ));
    config.release.insert("web_api".into(), false);
    let (serving, (_, internal, _)) = serve(users_file_builder(config)).await;
    assert_off_gate_internal_responses(internal, token).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_off_gate_internal_responses(internal: SocketAddr, token: &str) {
    let headers = "Content-Type: application/json\r\nLorebay-Client-Address: 127.0.0.1\r\n";
    let username = mounted_body(
        &mounted_request(
            internal,
            ("POST", "/v1/me/username/accept", Some(token), headers, "{}"),
        )
        .await,
        422,
    );
    assert_eq!(username["code"], "validation.failed");
    assert_eq!(
        username["errors"],
        json!([{"field":"username","code":"required","detail":"Give a username."}])
    );
    for path in [
        "/v1/me/profile",
        "/v1/namespaces/missing/changes",
        "/v1/namespaces/missing/spaces/missing/changes",
        "/v1/namespaces/missing/spaces/missing/tasks/missing/viewers",
        "/v1/namespaces/missing/spaces/missing/viewers",
    ] {
        let profile = mounted_request(internal, ("GET", path, Some(token), headers, "")).await;
        assert_eq!(
            mounted_body(&profile, 501),
            json!({
                "type": "about:blank", "title": "Feature unsupported", "status": 501,
                "code": "server.feature_unsupported", "exit_code": 7,
                "detail": "This Lorebay server doesn't support web-api."
            })
        );
        let bad = mounted_request(internal, ("GET", path, Some("bad"), headers, "")).await;
        assert!(bad.contains("www-authenticate: Bearer\r\n"), "{bad}");
        assert_eq!(mounted_body(&bad, 401)["code"], "auth.unauthorized");
    }
    let namespaces = mounted_request(
        internal,
        ("GET", "/v1/namespaces", Some(token), headers, ""),
    )
    .await;
    assert_eq!(
        mounted_body(&namespaces, 501)["code"],
        "server.feature_unsupported"
    );
}

async fn call(router: &Router, method: &str, path: &str, bearer: Option<&str>) -> Response {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(bearer) = bearer {
        request = request.header("authorization", format!("Bearer {bearer}"));
    }
    router
        .clone()
        .oneshot(request.body(Body::from("invalid JSON")).unwrap())
        .await
        .unwrap()
}

async fn response_json(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

async fn assert_unsupported(response: Response, feature: &str) {
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(
        response_json(response).await,
        json!({
            "type": "about:blank", "title": "Feature unsupported", "status": 501,
            "code": "server.feature_unsupported", "exit_code": 7,
            "detail": format!("This Lorebay server doesn't support {}.", feature.replace('_', "-")),
        })
    );
}

#[tokio::test]
async fn create_space_refuses_personal_namespace_when_personal_spaces_is_off() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "release-users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    for released in [false, true] {
        if released {
            let surface = "personal_spaces".to_owned();
            fixture.config.release.insert(surface, true);
        }
        let builder = users_file_builder(fixture.config.clone());
        let (serving, (_, internal, _)) = serve(builder).await;
        assert_personal_space_creation(internal, released).await;
        serving.abort();
        let _ = serving.await;
    }
    fixture.close().await;
}

async fn assert_personal_space_creation(internal: SocketAddr, released: bool) {
    let alice = browser_session(internal, "alice").await;
    let namespace = personal_namespace_slug(internal, &alice).await;
    let spaces = format!("/v1/namespaces/{namespace}/spaces");
    let mine = json!({"name": "Mine"});
    if released {
        json_call(internal, ("POST", &spaces), &alice, mine, 201).await;
    } else {
        let open = json!({"name": "Mine", "visibility": "open"});
        for body in [mine, open] {
            let answer = json_call(internal, ("POST", &spaces), &alice, body, 501).await;
            assert_eq!(answer["code"], "server.feature_unsupported", "{answer}");
            let detail = "This Lorebay server doesn't support personal-spaces.";
            assert_eq!(answer["detail"], detail, "{answer}");
        }
    }
    let listed = json_call(internal, ("GET", &spaces), &alice, Value::Null, 200).await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), usize::from(released), "{listed}");
    let team = ("POST", "/v1/namespaces/team/spaces");
    let name = json!({"name": format!("Team {released}")});
    json_call(internal, team, &alice, name, 201).await;
}

#[tokio::test]
async fn protected_resource_metadata_follows_the_mcp_gate() {
    let sample_id = "00000000-0000-7000-8000-000000000001";
    let mcp_path = format!("/mcp/team/{sample_id}");
    for (mcp, oauth) in [(false, true), (true, false)] {
        let mut fixture = Fixture::new().await;
        fixture.config.release.insert("mcp".into(), mcp);
        fixture.config.release.insert("oauth".into(), oauth);
        let builder = Server::builder(fixture.config.clone());
        let router = builder.build().await.unwrap();
        for bearer in [None, Some("bad")] {
            let response = call(
                &router,
                "GET",
                &format!("/.well-known/oauth-protected-resource{mcp_path}"),
                bearer,
            )
            .await;
            assert!(!response.headers().contains_key("www-authenticate"));
            if mcp {
                assert_eq!(response.status(), StatusCode::OK);
                assert_eq!(
                    response_json(response).await,
                    json!({
                        "resource": format!("{}{mcp_path}", "http://127.0.0.1:8080"),
                        "authorization_servers": ["http://127.0.0.1:8080/api"],
                        "bearer_methods_supported": ["header"],
                    })
                );
            } else {
                assert_unsupported(response, "mcp").await;
            }
        }
        let response = call(&router, "POST", &mcp_path, None).await;
        if mcp {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers().contains_key("www-authenticate"));
        } else {
            assert_unsupported(response, "mcp").await;
            for bearer in [None, Some("bad")] {
                assert_eq!(
                    call(&router, "POST", "/mcp/team", bearer).await.status(),
                    StatusCode::NOT_FOUND
                );
            }
        }
        fixture.close().await;
    }
}

fn surfaces_on(discovery: &Value, surfaces: &str) -> bool {
    let listed = discovery["surfaces"].as_array().unwrap();
    surfaces.split(',').all(|group| {
        group == "-"
            || group
                .split('|')
                .any(|surface| listed.contains(&json!(surface)))
    })
}

async fn assert_host_documents(public: SocketAddr, internal: SocketAddr, discovery: &Value) {
    for (address, url, public_only) in [
        (internal, "/openapi.json", false),
        (internal, "/v1/openapi.json", true),
        (public, "/api/v1/openapi.json", true),
    ] {
        let response = mounted_request(address, ("GET", url, None, "", "")).await;
        let document = mounted_body(&response, 200);
        let operations = document_operations(&document)
            .into_iter()
            .filter(|operation| operation.contains(" /v1/ref"))
            .collect::<BTreeSet<_>>();
        assert_eq!(
            operations,
            expected_operations(HOST_DOCUMENTED_ROUTES, discovery, public_only)
        );
    }
}

fn expected_operations(routes: &str, discovery: &Value, public_only: bool) -> BTreeSet<String> {
    routes
        .lines()
        .filter_map(|row| {
            let columns: Vec<_> = row.split_whitespace().collect();
            (surfaces_on(discovery, columns[2]) && (!public_only || columns[3] == "public"))
                .then(|| format!("{} {}", columns[0], columns[1]))
        })
        .collect()
}

fn email_offered(discovery: &Value) -> bool {
    discovery["capabilities"]["notifier_channels"]
        .as_array()
        .is_some_and(|channels| channels.contains(&json!("email")))
}

async fn assert_documented_routes(
    public: SocketAddr,
    internal: SocketAddr,
    discovery: &Value,
    routes: &str,
    activity_email: bool,
) {
    for row in routes.lines() {
        let columns: Vec<_> = row.split_whitespace().collect();
        let feature = unavailable_feature(discovery, &columns, activity_email);
        let mut path = filled_path(&columns[1].replace("{namespace}", "team"));
        if path.ends_with("/feed") && surfaces_on(discovery, "activity") {
            path.push_str("?space=team");
        }
        for (address, prefix) in [(internal, ""), (public, "/api")] {
            if address == public && columns[3] == "internal" {
                continue;
            }
            let response = mounted_request(
                address,
                (
                    &columns[0].to_uppercase(),
                    &format!("{prefix}{path}"),
                    None,
                    "Content-Type: application/json\r\n",
                    "{}",
                ),
            )
            .await;
            if address == public && columns[3] == "internal-only" {
                mounted_body(&response, 404);
                continue;
            }
            assert_documented_outcome(&response, row, &columns, prefix, feature.as_deref());
        }
    }
}

fn unavailable_feature(
    discovery: &Value,
    columns: &[&str],
    activity_email: bool,
) -> Option<String> {
    let surfaces = if columns[0] == "patch" && columns[1] == "/v1/me/notification-settings" {
        "web_api,unsubscribe"
    } else {
        columns[2]
    };
    let disabled = surfaces
        .split(',')
        .find(|surface| !surfaces_on(discovery, surface))
        .map(|group| group.split('|').next().unwrap_or(group));
    disabled
        .map(|surface| surface.replace('_', "-"))
        .or_else(|| match columns.get(4).copied() {
            Some("email") if !email_offered(discovery) => Some("email".into()),
            Some("activity-email") if !activity_email => Some("email".into()),
            _ => None,
        })
}

fn assert_documented_outcome(
    response: &str,
    row: &str,
    columns: &[&str],
    prefix: &str,
    feature: Option<&str>,
) {
    assert_eq!(
        response.starts_with("HTTP/1.1 501"),
        feature.is_some(),
        "{prefix} {row}: {response}"
    );
    if let Some(feature) = feature {
        let body = mounted_body(response, 501);
        assert_eq!(body["code"], "server.feature_unsupported");
        assert_eq!(
            body["detail"],
            format!("This Lorebay server doesn't support {feature}.")
        );
        if columns[1].contains("/personal-context") {
            assert!(
                response
                    .to_ascii_lowercase()
                    .contains("cache-control: private, no-store"),
                "the 501 carries private cache headers: {response}"
            );
        }
    } else if let Some(status) = columns
        .get(4)
        .filter(|&&flag| !matches!(flag, "email" | "activity-email"))
    {
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "enabled operations remain callable: {response}"
        );
    }
}

fn filled_path(path: &str) -> String {
    let mut path = path.replace("{comment}", "1").replace("{key}", "K-1");
    while let Some(start) = path.find('{') {
        let end = path[start..].find('}').unwrap() + start;
        path.replace_range(start..=end, "00000000-0000-7000-8000-000000000001");
    }
    path
}

fn document_operations(document: &Value) -> BTreeSet<String> {
    document["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, item)| {
            let methods: Vec<_> = item
                .as_object()
                .unwrap()
                .keys()
                .filter(|method| {
                    [
                        "get", "post", "put", "patch", "delete", "head", "options", "trace",
                    ]
                    .contains(&method.as_str())
                })
                .map(|method| format!("{method} {path}"))
                .collect();
            assert!(!methods.is_empty());
            methods
        })
        .collect()
}

const HOST_DOCUMENTED_ROUTES: &str = "get /v1/ref/always - public 200
get /v1/ref/split host_surface public 200
post /v1/ref/split another_host_surface public 200
get /v1/ref-whole/value host_surface,another_host_surface public 200
get /v1/ref-internal/value - internal-only 200";
