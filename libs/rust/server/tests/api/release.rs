use std::convert::Infallible;
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use futures_util::stream;
use lorebay_http::RouteLimits;
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, Server, SignatureCheck};
use lorebay_types::Surface;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tower::ServiceExt;

use crate::auth_boundary::with_auth;
use crate::helpers::{
    Fixture, sign_in, sign_in_config, users_file_builder, verbatim, write_users_file,
};
use crate::sign_in_cleanup::{approve_code, exchange_code, register_client, sign_in_session};

pub(super) const CORE_SURFACES: &[&str] = &[
    "account_deletion",
    "achievement_requests",
    "activity",
    "agent_registry",
    "agent_view",
    "api_reference",
    "appearance",
    "audit_log",
    "board",
    "cli_sign_in",
    "comments",
    "connector",
    "copy_done_condition",
    "feed",
    "figures",
    "file_search",
    "files_page",
    "focused_view",
    "goal_check_forms",
    "goal_page",
    "home",
    "inbox",
    "knowledge_search",
    "live",
    "live_view",
    "mcp",
    "me_tab",
    "members",
    "mutes",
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
    "tokens",
    "trim",
    "unsubscribe",
    "uploads",
    "web",
    "web_api",
    "web_uploads",
];
pub(super) const DEFAULT_OFF_SURFACES: &str = "personal_spaces";
const REMOVED_FROM_ORG: &str = "was removed from the organization";

#[tokio::test]
async fn unreleased_surface_answers_not_released() {
    let mut fixture = Fixture::new().await;
    let token = sign_in(&mut fixture).await;
    for name in [
        "mcp",
        "audit_log",
        "mutes",
        "sign_in_security",
        "social_sign_in",
        "trim",
    ] {
        fixture.config.release.insert(name.into(), false);
    }

    let router = Server::builder(fixture.config.clone())
        .routes(vec![unreleased_host_route()])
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
        (
            "DELETE",
            "/api/v1/namespaces/team/spaces/team/files/versions?superseded=true",
            "trim",
        ),
        (
            "GET",
            "/api/v1/namespaces/team/spaces/team/files/versions/trim",
            "trim",
        ),
        ("GET", "/api/v1/namespaces/team/audit-events", "audit_log"),
        ("GET", "/api/v1/namespaces/team/feed/mutes", "mutes"),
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

fn unreleased_host_route() -> HostRoute {
    HostRoute::builder()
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
        .build()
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
            .detail(verbatim("The callback signature is missing or invalid."))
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
