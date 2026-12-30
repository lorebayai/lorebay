use std::convert::Infallible;
use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use futures_util::{StreamExt, stream};
use http::{HeaderMap, StatusCode};
use lorebay_http::{
    BodyRoom, HttpLimits, LargeBodies, ProblemSettings, apply_body_limit, apply_deadlines,
    apply_problems,
};
use lorebay_problem::ExitCodes;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tower::ServiceExt;

use crate::helpers::{HOST, call};

const FREE: usize = 100;
const SHARE: usize = 400;
const WAIT: Duration = Duration::from_secs(60);

#[tokio::test]
async fn account_share_preserves_small_calls_and_other_accounts() {
    let router = router();
    let (held, done) = hold(&router, "Ada", SHARE).await;
    let (status, headers, body) = send(&router, "Ada", FREE + 101).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers["retry-after"], "1");
    assert_eq!(body["code"], "server.timeout");
    assert_eq!(send(&router, "Ada", FREE).await.0, StatusCode::OK);
    assert_eq!(send(&router, "Grace", SHARE).await.0, StatusCode::OK);
    done.notify_one();
    assert_eq!(held.await.unwrap().status(), StatusCode::OK);
    assert_eq!(send(&router, "Ada", SHARE).await.0, StatusCode::OK);
}

#[tokio::test]
async fn total_room_is_four_shares_and_small_calls_still_pass() {
    let router = router();
    let mut held = Vec::new();
    for account in ["Ada", "Grace", "Lin", "Margaret"] {
        held.push(hold(&router, account, SHARE).await);
    }
    // Each route holds 300 above the free part. Four more requests fill the remaining room.
    let mut extra = Vec::new();
    for account in ["Ada", "Grace", "Lin", "Margaret"] {
        extra.push(hold(&router, account, FREE + 100).await);
    }
    assert_eq!(
        send(&router, "Dorothy", FREE + 1).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(send(&router, "Dorothy", FREE).await.0, StatusCode::OK);
    for (task, done) in held.into_iter().chain(extra) {
        done.notify_one();
        assert_eq!(task.await.unwrap().status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn route_size_precedes_room_and_refusal_stops_reading() {
    let router = router();
    let (held, done) = hold(&router, "Ada", SHARE).await;
    let req = request("Ada", Body::from(vec![b'x'; SHARE + 1]));
    let (mut parts, body) = req.into_parts();
    parts
        .headers
        .insert("content-length", (SHARE + 1).to_string().parse().unwrap());
    assert_eq!(
        call(router.clone(), Request::from_parts(parts, body))
            .await
            .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let never_ends =
        stream::once(async { Ok::<_, Infallible>(Bytes::from(vec![b'x'; FREE + 101])) })
            .chain(stream::pending());
    let response = timeout(
        WAIT,
        call(
            router.clone(),
            request("Ada", Body::from_stream(never_ends)),
        ),
    )
    .await
    .unwrap();
    assert_eq!(response.0, StatusCode::SERVICE_UNAVAILABLE);
    done.notify_one();
    held.await.unwrap();
    assert_eq!(
        send(&router, "Ada", SHARE + 1).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(send(&router, "Ada", SHARE).await.0, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn cancelled_and_timed_out_requests_release_room() {
    let router = router();
    let (held, _) = hold(&router, "Ada", SHARE).await;
    held.abort();
    assert!(held.await.unwrap_err().is_cancelled());
    assert_eq!(send(&router, "Ada", SHARE).await.0, StatusCode::OK);
    let limits = HttpLimits::builder()
        .body_idle(Duration::from_millis(20))
        .build();
    let timed = with_limits(limits);
    let (held, _) = hold(&timed, "Ada", SHARE).await;
    assert_eq!(held.await.unwrap().status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(send(&timed, "Ada", SHARE).await.0, StatusCode::OK);
}

#[tokio::test]
async fn detached_work_holds_room_until_last_request_extension_drops() {
    let large = LargeBodies::new(SHARE);
    let mut limits = HttpLimits::default();
    limits.body_limit = FREE;
    let router = router_with(limits, large.clone());
    let retained = Arc::new(Notify::new());
    let ended = Arc::new(Notify::new());
    let (done, finished) = (retained.clone(), ended.clone());
    let handler = move |request: Request| {
        let (done, finished) = (done.clone(), finished.clone());
        async move {
            let (parts, body) = request.into_parts();
            parts
                .extensions
                .get::<BodyRoom>()
                .unwrap()
                .for_account(Some("Ada"));
            to_bytes(body, usize::MAX).await.unwrap();
            tokio::spawn(async move {
                done.notified().await;
                drop(parts);
                finished.notify_one();
            });
            Json(json!({"stored": true}))
        }
    };
    let detached = apply_body_limit(Router::new().route("/detached", post(handler)), SHARE);
    let detached = apply_problems(detached, settings(limits, Some(large)));
    let mut req = request("Ada", Body::from(vec![b'x'; SHARE]));
    *req.uri_mut() = "/detached".parse().unwrap();
    assert_eq!(
        detached.oneshot(req).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        send(&router, "Ada", FREE + 101).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    retained.notify_one();
    timeout(WAIT, ended.notified()).await.unwrap();
    assert_eq!(send(&router, "Ada", SHARE).await.0, StatusCode::OK);
}

fn router() -> Router {
    with_limits(HttpLimits::default())
}

fn with_limits(mut limits: HttpLimits) -> Router {
    limits.body_limit = FREE;
    router_with(limits, LargeBodies::new(SHARE))
}

fn router_with(limits: HttpLimits, large: LargeBodies) -> Router {
    let settings = settings(limits, Some(large));
    apply_problems(
        apply_deadlines(apply_body_limit(
            Router::new().route("/body", post(read)),
            SHARE,
        )),
        settings,
    )
}

fn settings(limits: HttpLimits, large: Option<LargeBodies>) -> ProblemSettings {
    ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .limits(limits)
        .large_bodies(large)
        .build()
}

#[expect(
    clippy::unwrap_used,
    reason = "the fixture must fail when its request cannot be exercised"
)]
async fn read(request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if let Some(account) = parts
        .headers
        .get("account")
        .and_then(|value| value.to_str().ok())
    {
        parts
            .extensions
            .get::<BodyRoom>()
            .unwrap()
            .for_account(Some(account));
    }
    match to_bytes(body, usize::MAX).await {
        Ok(bytes) => Json(json!({"bytes":bytes.len()})).into_response(),
        Err(_) => StatusCode::BAD_REQUEST.into_response(),
    }
}

#[expect(clippy::unwrap_used, reason = "the fixture uses valid request headers")]
fn request(account: &str, body: Body) -> Request {
    Request::post("/body")
        .header("account", account)
        .header("content-type", "application/json")
        .body(body)
        .unwrap()
}

async fn send(router: &Router, account: &str, bytes: usize) -> (StatusCode, HeaderMap, Value) {
    call(
        router.clone(),
        request(account, Body::from(vec![b'x'; bytes])),
    )
    .await
}

#[expect(
    clippy::unwrap_used,
    reason = "the fixture must fail when its request cannot be exercised"
)]
async fn hold(router: &Router, account: &str, bytes: usize) -> (JoinHandle<Response>, Arc<Notify>) {
    let entered = Arc::new(Notify::new());
    let done = Arc::new(Notify::new());
    let (seen, finish) = (entered.clone(), done.clone());
    let body = stream::once(async move { Ok::<_, Infallible>(Bytes::from(vec![b'x'; bytes])) })
        .chain(stream::once(async move {
            seen.notify_one();
            finish.notified().await;
            Ok(Bytes::new())
        }));
    let (router, request) = (router.clone(), request(account, Body::from_stream(body)));
    let task = tokio::spawn(async move { router.oneshot(request).await.unwrap() });
    timeout(WAIT, entered.notified()).await.unwrap();
    (task, done)
}

#[tokio::test(start_paused = true)]
async fn slow_handler_releases_room_when_response_deadline_ends() {
    let large = LargeBodies::new(SHARE);
    let limits = HttpLimits::builder()
        .body_limit(FREE)
        .request_timeout(Duration::from_millis(20))
        .build();
    let router = router_with(limits, large.clone());
    let slow = apply_problems(
        apply_deadlines(apply_body_limit(
            Router::new().route("/slow", post(stalled_handler)),
            SHARE,
        )),
        settings(limits, Some(large)),
    );
    let mut req = request("Ada", Body::from(vec![b'x'; SHARE]));
    *req.uri_mut() = "/slow".parse().unwrap();
    assert_eq!(
        slow.oneshot(req).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(send(&router, "Ada", SHARE).await.0, StatusCode::OK);
}

#[expect(
    clippy::unwrap_used,
    reason = "the fixture must consume the body before holding its handler"
)]
async fn stalled_handler(request: Request) -> Response {
    let (parts, body) = request.into_parts();
    parts
        .extensions
        .get::<BodyRoom>()
        .unwrap()
        .for_account(Some("Ada"));
    to_bytes(body, usize::MAX).await.unwrap();
    let response = pending().await;
    drop(parts);
    response
}
