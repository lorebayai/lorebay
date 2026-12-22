use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::fs::{self, File};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::thread;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::State;
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{StreamExt, stream};
use lorebay_config::{SectionSources, SectionsError};
use lorebay_http::RouteLimits;
use lorebay_notifications::{EmailClass, default_notifier};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, MethodSurface, Server, ServerConfig, SignatureCheck};
use lorebay_types::{Released, Surface};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use utoipa::openapi::OpenApi;

use crate::auth_boundary::{
    SESSION_DEVICE, mounted_body, mounted_request, mounted_request_at, with_auth,
};
use crate::helpers::{
    Fixture, TEST_HASH_KEY, network_cli_credentials, sign_in, sign_in_config, users_file_builder,
    write_users_file,
};
use crate::listeners::{configure, serve};
use crate::sign_in_cleanup::{approve_code, exchange_code, register_client, sign_in_session};

#[tokio::test]
async fn default_release_set_holds_released_surfaces() {
    assert_release_documents().await;
    let fixture = Fixture::new().await;
    let actual = reported(fixture.config.clone(), &[]).await;
    let expected = CORE_SURFACES
        .split_whitespace()
        .map(|name| {
            (
                name.to_owned(),
                !DEFAULT_OFF_SURFACES
                    .split_whitespace()
                    .any(|off| off == name),
            )
        })
        .chain(
            ABSENT_SURFACES
                .split_whitespace()
                .map(|name| (name.to_owned(), false)),
        )
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected);
    for overrides in [
        json!({"figures": true}),
        Value::Object(
            ABSENT_SURFACES
                .split_whitespace()
                .map(|name| (name.to_owned(), json!(true)))
                .collect(),
        ),
    ] {
        let sources = configuration_sources(&fixture, overrides);
        assert_eq!(
            reported(ServerConfig::load(&sources).unwrap(), &[]).await,
            expected
        );
    }
    fixture.close().await;
}

#[tokio::test]
async fn release_override_turns_a_default_off_surface_on() {
    let fixture = Fixture::new().await;
    let sources = configuration_sources(
        &fixture,
        json!({"personal_spaces": true, "inbox": false, "web_api": false, "previews": true, "rich_previews": true}),
    );
    let config = ServerConfig::load(&sources).unwrap();
    let actual = reported(config, &[]).await;
    assert!(actual["personal_spaces"]);
    assert!(actual["previews"]);
    assert!(actual["rich_previews"]);
    assert!(!actual["inbox"]);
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
        let activity_email = default_notifier(&config.notifier)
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
        assert_config_documents(
            public,
            internal,
            &json!({}),
            &discovery,
            HOST_DOCUMENTED_ROUTES,
        )
        .await;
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
            .split_whitespace()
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
    for name in ABSENT_SURFACES.split_whitespace() {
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

pub(super) const CORE_SURFACES: &str = "mcp oauth web_api uploads api_reference cli_sign_in web
    sign_in sign_up recovery social_sign_in second_step sign_in_security
    profile notifications unsubscribe inbox me_tab
    live presence short_links focused_view namespace_page namespace_settings members audit_log my_agents
    agent_view agent_registry connector space_pages files_page space_settings comments pins personal_spaces feed activity seen_state previews rich_previews";
pub(super) const DEFAULT_OFF_SURFACES: &str = "comments personal_spaces previews rich_previews";
const ABSENT_SURFACES: &str = "account_deletion appearance single_key_shortcuts
    webhooks track_record lenses layout_versions quick_cards
    canvas nudges system_sources recent_files passkey host_surface another_host_surface unknown_surface
    knowledge_search file_search space_looks
    knowledge_view library_view web_uploads trim figures
    home overview live_view goal_page goals_timeline goal_check_forms
    copy_done_condition achievement_requests template_suggestions step_up
    mutes space_order admin_links search_by_key search_by_name tokens server_settings
    suggestions board goal_map returned_failed target_readings opened_signal";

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
    fixture.config.release.insert("audit_log".into(), false);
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
        ("GET", "/mcp/team", "mcp"),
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
#[expect(
    clippy::too_many_lines,
    reason = "one callback signature scenario covers gate states and bounded body inputs"
)]
#[expect(
    clippy::result_large_err,
    reason = "the signature callback's public contract returns the shared Problem type"
)]
async fn callback_signature_is_checked_before_the_release_gate() {
    let signature = SignatureCheck::new(|headers, body| {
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
    let request = |path: &str, signature: Option<&str>, body: Body| {
        let mut builder =
            Request::post(format!("/api/v1/ref/{path}")).header("content-type", "application/json");
        if let Some(signature) = signature {
            builder = builder.header("ref-signature", signature);
        }
        builder.body(body).unwrap()
    };
    let body = r#"{"ref":1}"#;
    let signed = Some(r#"signed:{"ref":1}"#);
    let wrong_method = |mut request: Request<Body>| {
        *request.method_mut() = "GET".parse().unwrap();
        request
    };
    let empty_stream = || {
        Body::from_stream(stream::poll_fn(|_| {
            Poll::Ready(None::<Result<Bytes, Infallible>>)
        }))
    };
    let mut failures = Vec::new();
    for released in [false, true] {
        let mut fixture = Fixture::new().await;
        if !released {
            fixture.config.release.insert("ref_callbacks".into(), false);
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let declared_polls = Arc::new(AtomicUsize::new(0));
        let routes = [
            ("/v1/ref/callbacks", Some(Surface("ref_callbacks"))),
            ("/v1/ref/plain", None),
            ("/v1/ref/bounded", Some(Surface("ref_callbacks"))),
            ("/v1/ref/idle", Some(Surface("ref_callbacks"))),
            ("/v1/ref/zero", Some(Surface("ref_callbacks"))),
            ("/v1/ref/completion", Some(Surface("ref_callbacks"))),
            ("/v1/ref/ended", None),
            ("/v1/ref/delayed", None),
            ("/v1/ref/handler", None),
            ("/v1/ref/custom", None),
        ]
        .into_iter()
        .map(|(path, surface)| {
            let calls = calls.clone();
            let mut limits = RouteLimits::builder().build();
            match path.rsplit('/').next().unwrap() {
                "bounded" => {
                    limits.body_limit = 8;
                    limits.body_idle = Duration::from_millis(50);
                    limits.body_whole = Some(Duration::from_millis(100));
                }
                "idle" => {
                    limits.body_idle = Duration::from_millis(50);
                    limits.body_whole = None;
                }
                "zero" | "ended" => limits.body_whole = Some(Duration::ZERO),
                "completion" | "delayed" => {
                    limits.body_whole = Some(Duration::from_millis(20));
                    limits.timeout = Duration::from_millis(300);
                }
                "handler" => limits.timeout = Duration::from_millis(20),
                _ => {}
            }
            let delay = if path.ends_with("delayed") || path.ends_with("handler") {
                Duration::from_millis(80)
            } else {
                Duration::ZERO
            };
            let fallback_calls = calls.clone();
            let handler = post(move |request: Request<Body>| async move {
                calls.fetch_add(1, Ordering::SeqCst);
                sleep(delay).await;
                to_bytes(request.into_body(), usize::MAX).await.unwrap()
            });
            let custom_fallback = move || async move {
                fallback_calls.fetch_add(1, Ordering::SeqCst);
                (StatusCode::IM_A_TEAPOT, "custom fallback")
            };
            let handler = if path.ends_with("custom") {
                handler.fallback(custom_fallback)
            } else {
                handler
            };
            HostRoute::builder()
                .listener(Listener::Public)
                .path(path)
                .surface(surface)
                .signature(Some(signature.clone()))
                .limits(limits)
                .router(Router::new().route("/", handler))
                .build()
        })
        .collect();
        let router = Server::builder(fixture.config.clone())
            .release(&[Surface("ref_callbacks")])
            .routes(routes)
            .build()
            .await
            .unwrap();
        let mut media = request("callbacks", Some("signed:"), empty_stream());
        media
            .headers_mut()
            .insert("content-type", "text/plain".parse().unwrap());
        let mut missing_media = request("callbacks", Some("signed:"), empty_stream());
        missing_media.headers_mut().remove("content-type");
        let mut cases = if released {
            vec![
                (
                    "g",
                    request("callbacks", Some("wrong"), Body::from(body)),
                    401,
                ),
                ("h", request("callbacks", signed, Body::from(body)), 200),
                (
                    "open_method_bad",
                    wrong_method(request("callbacks", Some("wrong"), Body::from(body))),
                    401,
                ),
                (
                    "open_method_good",
                    wrong_method(request("callbacks", signed, Body::from(body))),
                    405,
                ),
                ("open_empty_media", media, 415),
                ("open_empty_missing_media", missing_media, 415),
            ]
        } else {
            let mut bearer = request("callbacks", signed, Body::from(body));
            bearer
                .headers_mut()
                .insert("authorization", "Bearer bad".parse().unwrap());
            let mut wrong_media = request("callbacks", signed, Body::from(body));
            wrong_media
                .headers_mut()
                .insert("content-type", "text/plain".parse().unwrap());
            let polls = declared_polls.clone();
            let mut declared_bytes = Some(Bytes::from_static(b"123456789"));
            let unread = Body::from_stream(stream::poll_fn(move |_| {
                polls.fetch_add(1, Ordering::SeqCst);
                Poll::Ready(declared_bytes.take().map(Ok::<_, Infallible>))
            }));
            let mut declared = request("bounded", Some("signed:123456789"), unread);
            declared
                .headers_mut()
                .insert("content-length", "9".parse().unwrap());
            let chunks = Body::from_stream(stream::iter([
                Ok::<_, Infallible>(Bytes::from_static(b"1234")),
                Ok(Bytes::from_static(b"56789")),
            ]));
            let idle = Body::from_stream(stream::pending::<Result<Bytes, Infallible>>());
            let empty_frames = Body::from_stream(stream::unfold((), |()| async {
                sleep(Duration::from_millis(20)).await;
                Some((Ok::<_, Infallible>(Bytes::new()), ()))
            }));
            let slow = Body::from_stream(stream::iter(0..7).then(|_| async {
                sleep(Duration::from_millis(20)).await;
                Ok::<_, Infallible>(Bytes::from_static(b"x"))
            }));
            let late_eof = Body::from_stream(stream::poll_fn(|_| {
                thread::sleep(Duration::from_millis(30));
                Poll::Ready(None::<Result<Bytes, Infallible>>)
            }));
            let late_error = Body::from_stream(stream::poll_fn(|_| {
                thread::sleep(Duration::from_millis(30));
                Poll::Ready(Some(Err::<Bytes, _>(io::Error::other("body read failed"))))
            }));
            vec![
                ("a", request("callbacks", None, Body::from(body)), 401),
                (
                    "b",
                    request("callbacks", Some("wrong"), Body::from(body)),
                    401,
                ),
                ("c", request("callbacks", signed, Body::from(body)), 501),
                ("d", bearer, 501),
                ("e", wrong_media, 501),
                (
                    "f",
                    wrong_method(request("callbacks", signed, Body::from(body))),
                    501,
                ),
                ("i", request("plain", Some("wrong"), Body::from(body)), 401),
                ("j", request("plain", signed, Body::from(body)), 200),
                (
                    "plain_method_bad",
                    wrong_method(request("plain", Some("wrong"), Body::from(body))),
                    401,
                ),
                (
                    "plain_method_good",
                    wrong_method(request("plain", signed, Body::from(body))),
                    405,
                ),
                (
                    "custom_method_bad",
                    wrong_method(request("custom", Some("wrong"), Body::from(body))),
                    401,
                ),
                (
                    "custom_method_good",
                    wrong_method(request("custom", signed, Body::from(body))),
                    418,
                ),
                (
                    "k",
                    request("bounded", Some("signed:123456789"), chunks),
                    413,
                ),
                ("k2", declared, 413),
                ("l", request("idle", Some("signed:"), idle), 408),
                (
                    "empty_frames",
                    request("idle", Some("signed:"), empty_frames),
                    408,
                ),
                ("m", request("bounded", Some("signed:xxxxxxx"), slow), 408),
                ("zero_ready", request("zero", signed, Body::from(body)), 408),
                (
                    "late_eof",
                    request("completion", Some("signed:"), late_eof),
                    408,
                ),
                (
                    "late_error",
                    request("completion", Some("signed:"), late_error),
                    408,
                ),
                (
                    "ended",
                    request("ended", Some("signed:"), Body::empty()),
                    200,
                ),
                ("delayed", request("delayed", signed, Body::from(body)), 200),
                (
                    "handler_timeout",
                    request("handler", signed, Body::from(body)),
                    503,
                ),
                ("closed_empty_media", media, 501),
                ("closed_empty_missing_media", missing_media, 501),
            ]
        };
        if !released {
            let mut plain_media = request("plain", Some("signed:"), empty_stream());
            plain_media
                .headers_mut()
                .insert("content-type", "text/plain".parse().unwrap());
            cases.push(("plain_empty_media", plain_media, 415));
        }
        for (row, request, expected) in cases {
            let path = request.uri().path().to_owned();
            let before = calls.load(Ordering::SeqCst);
            let response = timeout(Duration::from_secs(1), router.clone().oneshot(request)).await;
            let Ok(response) = response else {
                failures.push(format!(
                    "row {row}: expected {expected}, reached the finite test guard"
                ));
                continue;
            };
            let response = response.unwrap();
            if response.status().as_u16() != expected {
                failures.push(format!(
                    "row {row}: expected {expected}, got {}",
                    response.status()
                ));
                continue;
            }
            let entered = usize::from(matches!(expected, 200 | 418 | 503));
            assert_eq!(calls.load(Ordering::SeqCst), before + entered, "row {row}");
            assert_eq!(
                declared_polls.load(Ordering::SeqCst),
                0,
                "row k2 body must remain unpolled"
            );
            if expected == 501 {
                assert_unsupported(response, "ref_callbacks").await;
                continue;
            }
            if expected == 200 || expected == 418 {
                let expected_body = match row {
                    "ended" => "",
                    "custom_method_good" => "custom fallback",
                    _ => body,
                };
                assert_eq!(
                    to_bytes(response.into_body(), usize::MAX).await.unwrap(),
                    expected_body,
                    "row {row}"
                );
                continue;
            }
            assert_eq!(
                response.headers()["content-type"],
                "application/problem+json"
            );
            if expected == 503 {
                assert_eq!(response.headers()["retry-after"], "1");
            }
            let media_detail = if row.ends_with("missing_media") {
                "This call doesn't take a body without a Content-Type."
            } else {
                "This call doesn't take text/plain."
            };
            let expected = match expected {
                401 => json!({"type":"about:blank", "title":"Invalid signature", "status":401,
                    "code":"ref.signature_invalid", "exit_code":3,
                    "detail":"The callback signature is missing or invalid."}),
                405 => json!({"type":"about:blank", "title":"Method not allowed", "status":405,
                    "code":"validation.method_not_allowed", "exit_code":2,
                    "detail":format!("{path} doesn't take GET.")}),
                413 => json!({"type":"about:blank", "title":"Payload too large", "status":413,
                    "code":"validation.payload_too_large", "exit_code":2,
                    "detail":"This is larger than 8 bytes, the most this call takes."}),
                415 => json!({"type":"about:blank", "title":"Unsupported media type", "status":415,
                    "code":"validation.unsupported_media_type", "exit_code":2, "detail":media_detail}),
                408 => json!({"type":"about:blank", "title":"Request timeout", "status":408,
                    "code":"request.timeout", "exit_code":8,
                    "detail":"The call took too long to arrive. Try again."}),
                503 => json!({"type":"about:blank", "title":"Server busy", "status":503,
                    "code":"server.timeout", "exit_code":8,
                    "detail":"Lorebay is busy. Try again in a moment."}),
                _ => panic!("unexpected case"),
            };
            assert_eq!(response_json(response).await, expected, "row {row}");
        }
        fixture.close().await;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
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
        ("GET", LISTING_STUB),
        ("GET", "/api/v1/namespaces/team/audit-events"),
    ] {
        assert_unsupported(call(&router, method, path, None).await, "web_api").await;
        for (cred, expected_code, expected_detail) in [
            ("bad", "auth.unauthorized", "Sign in to continue."),
            (ended_token.as_str(), "cli_sign_in.ended", "was signed out"),
            (dep.as_str(), "agent_sign_in.ended", "was removed from Team"),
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
    assert_unsupported(call(&router, "POST", "/mcp/team", None).await, "mcp").await;
    let response = call(&router, "POST", "/mcp/team", Some("bad")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp/team\"",
            "http://127.0.0.1:8080"
        )
    );
    fixture.close().await;
    for overrides in [json!({}), json!({"previews": true, "rich_previews": true})] {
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
        for overrides in [json!({}), json!({"previews": true, "rich_previews": true})] {
            assert_public_previews(base, overrides).await;
        }
    }
}

const LISTING_STUB: &str =
    "/api/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview/listing";

const PREVIEW_OPERATIONS: &[&str] = &[
    "/v1/namespaces/team/preview-grants",
    "/v1/namespaces/team/preview-grants/renewals",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview/text",
    "/v1/namespaces/team/spaces/unknown/files/unknown/versions/unknown/preview/listing",
];

async fn assert_preview_operations(overrides: Value) {
    let previews_released = overrides["previews"] == true;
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
        let read = !path.ends_with("/preview/listing");
        if read && prefix == "/api" {
            assert_eq!(mounted_body(&response, 404)["code"], "not_found.generic");
        } else if read && previews_released {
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
        for path in &PREVIEW_OPERATIONS[2..4] {
            let request = ("GET", *path, Some(bearer), "", "");
            let response = mounted_request_at(address, authority, request).await;
            assert_eq!(mounted_body(&response, 403)["code"], "caller.browser_only");
        }
    }
    assert_preview_grant_bearers(address, prefix, authority, bearer).await;
}

async fn assert_preview_grant_bearers(
    address: SocketAddr,
    prefix: &str,
    authority: &str,
    bearer: &str,
) {
    let path = format!("{prefix}{}", PREVIEW_OPERATIONS[4]);
    for token in ["bad", bearer] {
        let response = mounted_request_at(
            address,
            authority,
            (
                "POST",
                &path,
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
        let path = format!("{prefix}/previews/invalid-token/{suffix}");
        let response =
            mounted_request_at(public, authority, ("GET", &path, Some("bad"), "", "")).await;
        assert_preview_problem(&response, surface, None);
    }
    assert_preview_http_ordering(public, authority, prefix).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_preview_http_ordering(address: SocketAddr, authority: &str, prefix: &str) {
    for suffix in ["display", "media"] {
        let path = format!("{prefix}/previews/invalid-token/{suffix}");
        let response = mounted_request_at(
            address,
            authority,
            (
                "PATCH",
                &path,
                Some("bad"),
                "Content-Type: text/plain\r\n",
                "invalid JSON",
            ),
        )
        .await;
        assert_preview_problem(
            &response,
            if suffix == "display" {
                "previews"
            } else {
                "rich_previews"
            },
            None,
        );
        let response = mounted_request_at(address, authority, ("HEAD", &path, None, "", "")).await;
        assert!(response.starts_with("HTTP/1.1 501 "), "{response}");
        assert!(
            response
                .to_ascii_lowercase()
                .contains("content-type: application/problem+json\r\n"),
            "{response}"
        );
        assert_eq!(response.split_once("\r\n\r\n").unwrap().1, "");
    }
    let response = mounted_request_at(
        address,
        authority,
        ("GET", &format!("{prefix}/previews/x"), None, "", ""),
    )
    .await;
    mounted_body(&response, 404);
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
    for surface in CORE_SURFACES.split_whitespace() {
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
                "/.well-known/oauth-protected-resource/mcp/team",
                bearer,
            )
            .await;
            assert!(!response.headers().contains_key("www-authenticate"));
            if mcp {
                assert_eq!(response.status(), StatusCode::OK);
                assert_eq!(
                    response_json(response).await,
                    json!({
                        "resource": format!("{}/mcp/team", "http://127.0.0.1:8080"),
                        "authorization_servers": ["http://127.0.0.1:8080/api"],
                        "bearer_methods_supported": ["header"],
                    })
                );
            } else {
                assert_unsupported(response, "mcp").await;
            }
        }
        let response = call(&router, "POST", "/mcp/team", None).await;
        if mcp {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers().contains_key("www-authenticate"));
        } else {
            assert_unsupported(response, "mcp").await;
        }
        fixture.close().await;
    }
}

async fn assert_release_documents() {
    for overrides in [
        json!({}),
        json!({"web_api":false}),
        json!({"profile":false}),
        json!({"notifications":false}),
        json!({"unsubscribe":false}),
        json!({"notifications":false,"unsubscribe":false}),
        json!({"sign_in":false}),
        json!({"sign_in":false,"sign_up":false}),
        json!({"sign_in":false,"sign_up":false,"recovery":false}),
        json!({"sign_in_security":false}),
        json!({"sign_in":false,"sign_in_security":false}),
        json!({"web_api":false,"sign_in":false}),
        json!({"cli_sign_in":false}),
        json!({"oauth":false}),
        json!({"inbox":false}),
        json!({"comments":true}),
        json!({"pins":false}),
        json!({"feed":false,"activity":false}),
        json!({"feed":false}),
        json!({"activity":false}),
        json!({"seen_state":false}),
        json!({"previews":true}),
        json!({"audit_log":false}),
        json!({"live":false}),
        json!({"presence":false}),
        json!({"api_reference":false}),
    ] {
        assert_release_configuration(overrides).await;
    }
}

async fn assert_release_configuration(overrides: Value) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    for (surface, on) in overrides.as_object().unwrap() {
        fixture
            .config
            .release
            .insert(surface.clone(), on.as_bool().unwrap());
    }
    let (serving, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
    let discovery = mounted_body(
        &mounted_request(internal, ("GET", "/v1/discovery", None, "", "")).await,
        200,
    );
    assert_eq!(surfaces_on(&discovery, "pins"), overrides["pins"] != false);
    assert_config_documents(public.unwrap(), internal, &overrides, &discovery, "").await;
    let activity_email = default_notifier(&fixture.config.notifier)
        .capabilities()
        .offers_email(EmailClass::Activity);
    assert_documented_routes(
        public.unwrap(),
        internal,
        &discovery,
        DOCUMENTED_ROUTES,
        activity_email,
    )
    .await;
    if overrides["sign_in"] == false {
        assert_closed_setup_link_routes(internal).await;
    }
    assert_current_session_surface(internal, &discovery).await;
    assert_settings_basic_auth(internal, &overrides).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_closed_setup_link_routes(internal: SocketAddr) {
    for (method, path) in [
        ("GET", "/v1/me/setup-links/by-code?code=unknown"),
        (
            "POST",
            "/v1/me/setup-links/00000000-0000-7000-8000-000000000001/confirm-links",
        ),
    ] {
        let absent = mounted_request(internal, (method, path, None, "", "")).await;
        let body = mounted_body(&absent, 501);
        assert_eq!(
            body["detail"],
            "This Lorebay server doesn't support sign-in."
        );
        assert!(body.get("exit_code").is_none());
        let bad = mounted_request(internal, (method, path, Some("bad"), "", "")).await;
        let body = mounted_body(&bad, 401);
        assert_eq!(body["code"], "auth.unauthorized");
        assert!(body.get("exit_code").is_none());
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

async fn assert_config_documents(
    public: SocketAddr,
    internal: SocketAddr,
    overrides: &Value,
    discovery: &Value,
    host_routes: &str,
) {
    let mut previous = None;
    for (address, url, public_only) in [
        (internal, "/openapi.json", false),
        (internal, "/v1/openapi.json", true),
        (public, "/api/v1/openapi.json", true),
    ] {
        let response = mounted_request(address, ("GET", url, None, "", "")).await;
        if public_only && overrides["api_reference"] == false {
            assert_eq!(
                mounted_body(&response, 501)["code"],
                "server.feature_unsupported"
            );
            continue;
        }
        let document = mounted_body(&response, 200);
        let mut expected = expected_operations(DOCUMENTED_ROUTES, discovery, public_only);
        expected.extend(expected_operations(host_routes, discovery, public_only));
        assert_eq!(
            document_operations(&document),
            expected,
            "{overrides} {url}"
        );
        assert_document_schemas(&document);
        if surfaces_on(discovery, "web_api,pins") {
            assert_pin_documents(&document);
        }
        if surfaces_on(discovery, "web_api") {
            let start_properties =
                document["components"]["schemas"]["NamedStartResponse"]["properties"]
                    .as_object()
                    .unwrap();
            for field in ["waiting_on", "destination", "request_id"] {
                assert!(!start_properties.contains_key(field), "{field}");
            }
        }
        if overrides["profile"] == false {
            assert_eq!(
                document["components"]["schemas"]["AccountRecord"].is_object(),
                !public_only
            );
        }
        assert_settings_document(&document, overrides);
        if public_only {
            if let Some(previous) = &previous {
                assert_eq!(previous, &document);
            }
            previous = Some(document);
        }
    }
}

fn assert_pin_documents(document: &Value) {
    let pins = "/v1/namespaces/{namespace}/spaces/{space}/pins";
    for (suffix, method, status) in [
        ("", "get", "200"),
        ("", "post", "201"),
        ("/{record}/move", "post", "200"),
        ("/{record}", "delete", "200"),
    ] {
        let responses = &document["paths"][format!("{pins}{suffix}")][method]["responses"];
        assert!(responses[status]["content"]["application/json"]["schema"]["$ref"].is_string());
        for (status, code, applies) in [
            ("400", "validation.malformed", method != "delete"),
            ("413", "validation.payload_too_large", method == "post"),
            ("415", "validation.unsupported_media_type", method == "post"),
            ("500", "server.internal", true),
            ("503", "server.timeout", true),
            ("503", "idempotency.in_progress", method != "get"),
        ] {
            let description = responses[status]["description"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                description.contains(code),
                applies,
                "{method} {suffix} {status} {code}"
            );
        }
    }
}

fn assert_settings_document(document: &Value, overrides: &Value) {
    for (off, schema_a, schema_b, keep, drop) in [
        (
            "notifications",
            "NotificationSettingsResponse",
            "ChangeNotificationSettingsRequest",
            "unsubscribe_token",
            "bearer",
        ),
        (
            "unsubscribe",
            "UnsubscribeResponse",
            "UnsubscribeTokenRequest",
            "bearer",
            "unsubscribe_token",
        ),
    ] {
        if overrides[off] != false {
            continue;
        }
        assert!(!document["components"]["schemas"][schema_a].is_object());
        assert!(!document["components"]["schemas"][schema_b].is_object());
        if let Some(desc) =
            document["paths"]["/v1/me/notification-settings"]["patch"]["requestBody"]["description"]
                .as_str()
        {
            assert!(desc.contains(keep) && !desc.contains(drop), "{desc}");
        }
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

fn assert_knowledge_decision_responses(document: &Value) {
    let path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}";
    for (action, allowed, absent) in [
        ("approve", "request.relay_not_allowed", "caller.person_only"),
        ("dismiss", "caller.person_only", "request.relay_not_allowed"),
    ] {
        let responses = &document["paths"][format!("{path}/{action}")]["post"]["responses"];
        if responses.is_null() {
            continue;
        }
        assert!(
            responses["200"]
                .to_string()
                .contains("#/components/schemas/DeclinedRequestResponse"),
            "{action}: {}",
            responses["200"]
        );
        let description = responses["403"]["description"].as_str().unwrap();
        assert!(description.contains(allowed), "{action}: {description}");
        assert!(!description.contains(absent), "{action}: {description}");
        if action == "dismiss" {
            let conflict = responses["409"]["description"].as_str().unwrap();
            assert!(!conflict.contains("knowledge.proposal_changed"));
            assert!(conflict.contains("space.archived"));
        }
    }
}

fn assert_outline_schema(document: &Value) {
    let outline = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline";
    if let Some(route) = document["paths"].get(outline) {
        let read = &route["get"];
        let params = read["parameters"].as_array().unwrap();
        for field in ["chapter", "order", "limit", "cursor", "since"] {
            assert!(
                params
                    .iter()
                    .any(|param| param["in"] == "query" && param["name"] == field)
            );
        }
        let param = |name| params.iter().find(|param| param["name"] == name).unwrap();
        assert_eq!(param("chapter")["schema"]["minimum"], 1.0);
        assert_eq!(
            param("order")["schema"]["enum"],
            json!(["newest", "oldest"])
        );
        assert_ne!(param("order")["required"], true);
        assert_eq!(
            read["responses"]["200"]["content"]["application/json"]["schema"]["allOf"][0]["$ref"],
            "#/components/schemas/TaskOutlineResponse"
        );
        let properties = &document["components"]["schemas"]["TaskOutlineResponse"]["properties"];
        for field in [
            "kind",
            "task_id",
            "key",
            "header",
            "revision",
            "chapters",
            "objects",
            "next_cursor",
        ] {
            assert!(properties[field].is_object(), "{field}");
        }
        assert!(properties.get("items").is_none());
        assert_outline_field_options(&document["components"]["schemas"]);
    }
}

fn assert_outline_field_options(schemas: &Value) {
    for (name, nullable, optional) in [
        ("TaskOutlineResponse", &["next_cursor"][..], &["header"][..]),
        ("OutlineChapter", &["closed_at"], &[]),
        ("OutlineObject", &[], &["result_version", "item_key"]),
    ] {
        let schema = &schemas[name];
        let object = schema["allOf"].as_array().map_or(schema, |parts| {
            parts
                .iter()
                .find(|part| part["properties"].is_object())
                .unwrap()
        });
        let required = object["required"].as_array().unwrap();
        for (fields, required_nullable) in [(nullable, true), (optional, false)] {
            for field in fields {
                let property = &object["properties"][field];
                assert!(property.is_object(), "{name}.{field}");
                assert_eq!(
                    required.contains(&json!(field)),
                    required_nullable,
                    "{name}.{field}"
                );
                assert_eq!(
                    outline_nullable(property),
                    required_nullable,
                    "{name}.{field}: {property}"
                );
            }
        }
    }
    let header = &schemas["OutlineHeader"];
    assert!(header.get("required").is_none());
    for (fields, nullable) in [
        (
            &["started_at", "ended_at", "latest_chapter", "draft"][..],
            true,
        ),
        (
            &[
                "summary",
                "waits",
                "proposals",
                "request_links",
                "files",
                "children",
            ][..],
            false,
        ),
    ] {
        for field in fields {
            let property = &header["properties"][field];
            assert!(property.is_object(), "OutlineHeader.{field}");
            assert_eq!(
                outline_nullable(property),
                nullable,
                "OutlineHeader.{field}"
            );
        }
    }
}

fn outline_nullable(schema: &Value) -> bool {
    schema["type"] == "null"
        || schema["type"]
            .as_array()
            .is_some_and(|types| types.contains(&json!("null")))
        || ["anyOf", "oneOf"].into_iter().any(|key| {
            schema[key]
                .as_array()
                .is_some_and(|parts| parts.iter().any(outline_nullable))
        })
}

fn assert_document_schemas(document: &Value) {
    let schemas = &document["components"]["schemas"];
    if schemas["RequestResolution"].is_object() {
        for (field, schema) in [("relay", "RequestRelay"), ("not_me", "NotMe")] {
            assert!(
                schemas["RequestResolution"]["properties"][field]
                    .to_string()
                    .contains(&format!("#/components/schemas/{schema}"))
            );
        }
        for schema in [
            "RejectRequest",
            "NotMeRequestInput",
            "NotMeKnowledgeInput",
            "KnowledgeProposalDecisionRequest",
            "RequestRelay",
        ] {
            assert!(
                schemas[schema]["properties"]["quote"].is_object(),
                "{schema}"
            );
        }
    }
    if schemas["NotMe"].is_object() {
        for field in ["entry", "version"] {
            assert!(schemas["NotMe"]["properties"][field].is_object());
        }
    }
    assert_outline_schema(document);
    assert_knowledge_decision_responses(document);
    let mut pending = vec![&document["paths"]];
    let mut seen = BTreeSet::new();
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                pending.extend(object.values());
                if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                    let pointer = reference.strip_prefix('#').unwrap();
                    let target = document
                        .pointer(pointer)
                        .unwrap_or_else(|| panic!("clients need the schema at {reference}"));
                    if seen.insert(pointer) {
                        pending.push(target);
                    }
                }
            }
            Value::Array(values) => pending.extend(values),
            _ => {}
        }
    }
    for name in document["components"]["schemas"]
        .as_object()
        .unwrap()
        .keys()
    {
        assert!(
            seen.contains(format!("/components/schemas/{name}").as_str()),
            "{name}"
        );
    }
}

const DOCUMENTED_ROUTES: &str = "get /v1/namespaces/{namespace}/changes web_api,live internal-only
post /v1/namespaces/{namespace}/preview-grants web_api,previews internal-only
post /v1/namespaces/{namespace}/preview-grants/renewals web_api,previews internal-only
get /v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview web_api,previews internal-only
get /v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text web_api,previews internal-only
get /v1/namespaces/{namespace}/feed web_api,feed|activity public
get /v1/namespaces/{namespace}/spaces/{space}/changes web_api,live internal-only
get /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers web_api,presence internal-only
get /v1/namespaces/{namespace}/spaces/{space}/viewers web_api,presence internal-only
get /v1/discovery - public
post /v1/me/cli-steps web_api,cli_sign_in public
get /v1/me/cli-steps/{id} web_api,cli_sign_in public
get /v1/me/device-requests/{user_code} cli_sign_in internal-only
post /v1/me/device-requests/{user_code} cli_sign_in internal-only
get /v1/me/notification-settings web_api,notifications public email
patch /v1/me/notification-settings web_api,notifications|unsubscribe public email
get /v1/me/profile web_api,profile public
patch /v1/me/profile web_api,profile public
post /v1/me/account sign_in|sign_up internal-only
post /v1/me/bot-checks sign_in|sign_up|recovery internal-only
get /v1/me/sessions web_api,sign_in_security public
delete /v1/me/sessions/{session} web_api,sign_in,sign_in_security public
post /v1/me/sessions sign_in internal
post /v1/me/sessions/refresh sign_in internal
get /v1/me/setup-links/by-code sign_in internal-only
post /v1/me/setup-links/{link}/confirm-links sign_in internal-only activity-email
get /v1/me/sign-in-requests/authorize oauth internal-only
get /v1/me/sign-in-requests/{request} oauth internal-only
post /v1/me/username/accept sign_in internal-only
get /v1/namespaces web_api public
get /v1/namespaces/{namespace} web_api public
get /v1/namespaces/{namespace}/agents web_api public
get /v1/namespaces/{namespace}/agents/{agent} web_api public
get /v1/namespaces/{namespace}/agents/{agent}/arrivals web_api public
post /v1/namespaces/{namespace}/agents/{agent}/decline web_api public
post /v1/namespaces/{namespace}/agents/{agent}/disconnect web_api public
post /v1/namespaces/{namespace}/agents/{agent}/ok web_api public
get /v1/namespaces/{namespace}/agents/{agent}/prompt web_api public
get /v1/namespaces/{namespace}/agents/{agent}/session-start web_api public
get /v1/namespaces/{namespace}/agents/{agent}/sign-ins web_api public
get /v1/namespaces/{namespace}/audit-events web_api,audit_log public
get /v1/namespaces/{namespace}/exports web_api public
post /v1/namespaces/{namespace}/exports web_api public
get /v1/namespaces/{namespace}/exports/{export} web_api public
get /v1/namespaces/{namespace}/exports/{export}/content web_api public
get /v1/namespaces/{namespace}/goals web_api public
get /v1/namespaces/{namespace}/inbox web_api,inbox public
get /v1/namespaces/{namespace}/inbox/counts web_api,inbox internal-only
post /v1/namespaces/{namespace}/inbox/mark-read web_api,inbox internal-only
get /v1/namespaces/{namespace}/inbox/{update} web_api,inbox public
get /v1/namespaces/{namespace}/since-you-looked web_api,seen_state internal-only
post /v1/namespaces/{namespace}/mark-seen web_api,seen_state internal-only
post /v1/namespaces/{namespace}/spaces/{space}/mark-seen web_api,seen_state internal-only
get /v1/namespaces/{namespace}/links/{token} web_api,short_links public
get /v1/namespaces/{namespace}/people web_api public
post /v1/namespaces/{namespace}/people web_api internal
delete /v1/namespaces/{namespace}/people/{person} web_api public
patch /v1/namespaces/{namespace}/people/{person} web_api public
get /v1/namespaces/{namespace}/requests web_api public
get /v1/namespaces/{namespace}/requests/{request} web_api public
post /v1/namespaces/{namespace}/requests/{request}/answer web_api public
post /v1/namespaces/{namespace}/requests/{request}/approve web_api public
post /v1/namespaces/{namespace}/requests/{request}/decline web_api public
post /v1/namespaces/{namespace}/requests/{request}/withdraw web_api public
get /v1/namespaces/{namespace}/session-start web_api public
get /v1/namespaces/{namespace}/sign-ins web_api public
post /v1/namespaces/{namespace}/sign-ins oauth internal
post /v1/namespaces/{namespace}/sign-ins/current/claim-renewals web_api public
post /v1/namespaces/{namespace}/sign-ins/current/renewal-token web_api public
get /v1/namespaces/{namespace}/sign-ins/{sign_in} web_api public
post /v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect web_api public
get /v1/namespaces/{namespace}/spaces web_api public
post /v1/namespaces/{namespace}/spaces web_api public
get /v1/namespaces/{namespace}/spaces/{space} web_api public
patch /v1/namespaces/{namespace}/spaces/{space} web_api public
delete /v1/namespaces/{namespace}/spaces/{space} web_api public
delete /v1/namespaces/{namespace}/spaces/{space}/agents/{agent} web_api public
post /v1/namespaces/{namespace}/spaces/{space}/archive web_api public
get /v1/namespaces/{namespace}/spaces/{space}/files web_api public
get /v1/namespaces/{namespace}/spaces/{space}/files/{file} web_api public
get /v1/namespaces/{namespace}/spaces/{space}/files/{file}/content web_api public
post /v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload web_api public
get /v1/namespaces/{namespace}/spaces/{space}/goals web_api public
post /v1/namespaces/{namespace}/spaces/{space}/goals web_api public
get /v1/namespaces/{namespace}/spaces/{space}/goals/{goal} web_api public
patch /v1/namespaces/{namespace}/spaces/{space}/goals/{goal} web_api public
patch /v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates web_api public
post /v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop web_api public
post /v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen web_api public
post /v1/namespaces/{namespace}/spaces/{space}/join web_api public
post /v1/namespaces/{namespace}/spaces/{space}/join-as-owner web_api public
get /v1/namespaces/{namespace}/spaces/{space}/join-prompt web_api public
get /v1/namespaces/{namespace}/spaces/{space}/knowledge web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge web_api public
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals web_api public
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/rules web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/propose web_api public
delete /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry} web_api public
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry} web_api public
patch /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry} web_api public
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me web_api public
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule web_api public
get /v1/namespaces/{namespace}/spaces/{space}/members web_api public
post /v1/namespaces/{namespace}/spaces/{space}/members web_api public
delete /v1/namespaces/{namespace}/spaces/{space}/members/{member} web_api public
patch /v1/namespaces/{namespace}/spaces/{space}/members/{member} web_api public
get /v1/namespaces/{namespace}/spaces/{space}/personal-context web_api public
post /v1/namespaces/{namespace}/spaces/{space}/personal-context web_api public
delete /v1/namespaces/{namespace}/spaces/{space}/personal-context web_api public
post /v1/namespaces/{namespace}/spaces/{space}/personal-context/propose web_api public
post /v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals web_api public
post /v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve web_api public
post /v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline web_api public
get /v1/namespaces/{namespace}/spaces/{space}/requests web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/ask web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval web_api public
get /v1/namespaces/{namespace}/spaces/{space}/requests/{request} web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions web_api public
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw web_api public
post /v1/namespaces/{namespace}/spaces/{space}/restore web_api public
post /v1/namespaces/{namespace}/spaces/{space}/rotate-join-code web_api public
get /v1/namespaces/{namespace}/spaces/{space}/tasks web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks web_api public
get /v1/namespaces/{namespace}/spaces/{space}/tasks/{task} web_api public
patch /v1/namespaces/{namespace}/spaces/{space}/tasks/{task} web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish web_api public
get /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link web_api public
get /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload web_api public
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify web_api public
get /v1/namespaces/{namespace}/tasks web_api public
get /v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments web_api,comments public 401
post /v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments web_api,comments public 401
patch /v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}/text web_api,comments public 401
get /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments web_api,comments public 401
post /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments web_api,comments public 401
patch /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text web_api,comments public 401
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments web_api,comments public 401
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments web_api,comments public 401
patch /v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}/text web_api,comments public 401
get /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments web_api,comments public 401
post /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments web_api,comments public 401
patch /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment} web_api,comments public 401
delete /v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}/text web_api,comments public 401
post /v1/namespaces/{namespace}/spaces/{space}/requests/{request}/comments web_api,comments public 401
get /v1/namespaces/{namespace}/spaces/{space}/pins web_api,pins public 401
post /v1/namespaces/{namespace}/spaces/{space}/pins web_api,pins public 401
post /v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move web_api,pins public 401
delete /v1/namespaces/{namespace}/spaces/{space}/pins/{record} web_api,pins public 401
get /v1/openapi.json api_reference public
delete /v1/sign-in web_api public";

const HOST_DOCUMENTED_ROUTES: &str = "get /v1/ref/always - public 200
get /v1/ref/split host_surface public 200
post /v1/ref/split another_host_surface public 200
get /v1/ref-whole/value host_surface,another_host_surface public 200
get /v1/ref-internal/value - internal-only 200";

async fn assert_current_session_surface(internal: SocketAddr, discovery: &Value) {
    let response = mounted_request(
        internal,
        ("DELETE", "/v1/me/sessions/current", None, "", ""),
    )
    .await;
    if surfaces_on(discovery, "web_api,sign_in") {
        assert!(
            response.starts_with("HTTP/1.1 401"),
            "current stays callable: {response}"
        );
    } else {
        assert_eq!(
            mounted_body(&response, 501)["code"],
            "server.feature_unsupported"
        );
    }
}

async fn assert_settings_basic_auth(internal: SocketAddr, overrides: &Value) {
    if overrides["notifications"] != false || overrides["unsubscribe"] == false {
        return;
    }
    let headers = "Authorization: Basic eA==\r\nContent-Type: application/json\r\n";
    let res = mounted_request(
        internal,
        ("PATCH", "/v1/me/notification-settings", None, headers, "{}"),
    )
    .await;
    assert!(res.contains("www-authenticate: Bearer\r\n"), "{res}");
    assert_eq!(mounted_body(&res, 401)["code"], "auth.unauthorized");
}
