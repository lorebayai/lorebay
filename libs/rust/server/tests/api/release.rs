use std::collections::BTreeMap;
use std::fs::{self, File};

use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_config::{SectionSources, SectionsError};
use lorebay_http::RouteLimits;
use lorebay_server::{HostRoute, Listener, Server, ServerConfig};
use lorebay_types::{Released, Surface};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;

use crate::helpers::{Fixture, sign_in};

#[tokio::test]
async fn default_release_set_holds_every_surface_but_personal_spaces() {
    let fixture = Fixture::new().await;
    let actual = reported(fixture.config.clone(), &[]).await;
    let expected = CORE_SURFACES
        .split_whitespace()
        .map(|name| (name.to_owned(), name != "personal_spaces"))
        .chain(
            ABSENT_SURFACES
                .split_whitespace()
                .map(|name| (name.to_owned(), false)),
        )
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected);
    fixture.close().await;
}

#[tokio::test]
async fn release_override_turns_a_default_off_surface_on() {
    let fixture = Fixture::new().await;
    let sources =
        configuration_sources(&fixture, json!({"personal_spaces": true, "web_api": false}));
    let config = ServerConfig::load(&sources).unwrap();
    let actual = reported(config, &[]).await;
    assert!(actual["personal_spaces"]);
    assert!(!actual["web_api"]);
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
    let actual = reported(ServerConfig::load(&sources).unwrap(), host).await;
    assert!(!actual["host_surface"]);
    assert!(actual["another_host_surface"]);
    assert!(actual["personal_spaces"]);
    assert!(actual["web_api"]);
    fixture.close().await;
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
    let overrides = json!({
        "unknown_surface": true, "web_api": false,
        "webhooks": true, "track_record": true, "lenses": true,
        "layout_versions": true, "quick_cards": true, "canvas": true,
        "nudges": true, "system_sources": true, "recent_files": true,
    });
    let sources = configuration_sources(&fixture, overrides.clone());
    let actual = reported(ServerConfig::load(&sources).unwrap(), &[])
        .with_subscriber(subscriber)
        .await;
    for name in overrides.as_object().unwrap().keys() {
        assert!(!actual[name], "{name} must remain off");
    }
    assert!(!actual["personal_spaces"]);
    assert!(actual["mcp"]);
    let output = fs::read_to_string(log_path).unwrap();
    assert!(output.contains("release.unknown_surface"), "{output}");
    assert!(
        output.contains("release.webhooks is ignored: unknown surface"),
        "{output}"
    );
    assert!(output.contains("ignored: unknown surface"), "{output}");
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

pub(super) const CORE_SURFACES: &str = "mcp oauth web_api uploads api_reference cli_sign_in web
    sign_in sign_up recovery social_sign_in second_step sign_in_security
    account_deletion profile appearance single_key_shortcuts tokens notifications
    unsubscribe server_settings inbox feed home seen_state mutes me_tab
    opened_signal live presence short_links focused_view step_up namespace_page
    namespace_settings members audit_log admin_links my_agents agent_view
    agent_registry connector search_by_key search_by_name knowledge_search
    file_search comments pins figures target_readings returned_failed space_pages
    live_view overview files_page activity space_settings goal_page
    achievement_requests board goal_check_forms copy_done_condition goal_map
    goals_timeline suggestions template_suggestions space_looks space_order
    knowledge_view library_view personal_spaces previews rich_previews web_uploads trim";
const ABSENT_SURFACES: &str = "webhooks track_record lenses layout_versions quick_cards
    canvas nudges system_sources recent_files passkey host_surface another_host_surface unknown_surface";

fn configuration_sources(fixture: &Fixture, release: Value) -> SectionSources {
    configuration_values(fixture, json!({"release": release}))
}

fn configuration_values(fixture: &Fixture, values: Value) -> SectionSources {
    let path = fixture.directory.path().join("release.json");
    let mut config = json!({
        "database_url": fixture.config.database_url,
        "data_directory": fixture.config.data_directory,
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
        .split_whitespace()
        .chain(host.iter().map(|surface| surface.0))
    {
        if released[name] && !expected.contains(&name) {
            expected.push(name);
        }
    }
    assert_eq!(answer["surfaces"], json!(expected));
    released
}

async fn report_released(State(released): State<Released>) -> Json<BTreeMap<&'static str, bool>> {
    Json(
        CORE_SURFACES
            .split_whitespace()
            .chain(ABSENT_SURFACES.split_whitespace())
            .map(|name| (name, released.contains(Surface(name))))
            .collect(),
    )
}

#[tokio::test]
async fn unreleased_surface_answers_not_released() {
    let mut fixture = Fixture::new().await;
    let token = sign_in(&mut fixture).await;
    fixture.config.release.insert("mcp".into(), false);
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
        ("GET", "/mcp", "mcp"),
        ("GET", "/api/v1/ref/closed", "personal_spaces"),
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
async fn unreleased_surface_verifies_a_sent_credential_first() {
    let mut fixture = Fixture::new().await;
    let token = sign_in(&mut fixture).await;
    fixture.config.release.insert("web_api".into(), false);
    fixture.config.release.insert("mcp".into(), false);
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    for path in ["/api/v1/spaces", "/api/v1/sign-in"] {
        assert_unsupported(call(&router, "POST", path, None).await, "web_api").await;
        let response = call(&router, "POST", path, Some("bad")).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        assert_eq!(response_json(response).await["code"], "auth.unauthorized");
        assert_unsupported(call(&router, "POST", path, Some(&token)).await, "web_api").await;
    }
    assert_unsupported(call(&router, "POST", "/mcp", None).await, "mcp").await;
    let response = call(&router, "POST", "/mcp", Some("bad")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"",
            "http://127.0.0.1:8080"
        )
    );
    fixture.close().await;
}

#[tokio::test]
async fn surface_without_a_caller_verifier_answers_501_before_credentials() {
    let mut fixture = Fixture::new().await;
    fixture.config.release.insert("oauth".into(), false);
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    for path in [
        "/api/oauth/token",
        "/api/oauth/register",
        "/.well-known/oauth-authorization-server/api",
    ] {
        assert_unsupported(call(&router, "DELETE", path, Some("bad")).await, "oauth").await;
    }
    fixture.close().await;
}

#[tokio::test]
async fn health_is_never_gated() {
    let mut fixture = Fixture::new().await;
    for surface in CORE_SURFACES.split_whitespace() {
        fixture.config.release.insert(surface.into(), false);
    }
    let builder = Server::builder(fixture.config.clone());
    let router = builder.build().await.unwrap();
    for path in ["/healthz", "/readyz"] {
        let response = call(&router, "GET", path, Some("bad")).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response_json(response).await,
            json!({"data":"ok", "meta":{}})
        );
    }
    let response = call(&router, "GET", "/api/v1/discovery", Some("bad")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["surfaces"], json!([]));
    fixture.close().await;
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
async fn protected_resource_metadata_follows_the_mcp_gate() {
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
                "/.well-known/oauth-protected-resource/mcp",
                bearer,
            )
            .await;
            assert!(!response.headers().contains_key("www-authenticate"));
            if mcp {
                assert_eq!(response.status(), StatusCode::OK);
                assert_eq!(
                    response_json(response).await,
                    json!({
                        "resource": format!("{}/mcp", "http://127.0.0.1:8080"),
                        "authorization_servers": ["http://127.0.0.1:8080/api"],
                    })
                );
            } else {
                assert_unsupported(response, "mcp").await;
            }
        }
        let response = call(&router, "POST", "/mcp", None).await;
        if mcp {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers().contains_key("www-authenticate"));
        } else {
            assert_unsupported(response, "mcp").await;
        }
        fixture.close().await;
    }
}
