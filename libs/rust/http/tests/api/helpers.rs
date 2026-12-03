use axum::Router;
use axum::body::{Body, to_bytes};
use axum::routing::get;
use http::{HeaderMap, Request, StatusCode};
use lorebay_http::{ProblemResponse, ProblemSettings, apply_problems};
use lorebay_problem::{ErrorCode, ExitCodes, Problem};
use serde_json::Value;
use tower::ServiceExt;

pub const HOST: &str = "lorebay.example.com";

pub fn example_router() -> Router {
    let api = Router::new()
        .route("/v1/missing", get(missing))
        .route("/v1/broken", get(broken));
    let session = Router::new().route("/v1/session/missing", get(missing));
    let api_settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    let session_settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Omit)
        .host(HOST)
        .build();

    apply_problems(api, api_settings).merge(apply_problems(session, session_settings))
}

#[expect(
    clippy::expect_used,
    reason = "a router response that cannot be read as JSON fails the scenario"
)]
pub async fn call(router: Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = router
        .oneshot(request)
        .await
        .expect("an in-process router has no transport errors");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, RESPONSE_LIMIT)
        .await
        .expect("a problem document fits inside the response budget");
    let document = serde_json::from_slice(&bytes).expect("a problem body is valid JSON");
    (parts.status, parts.headers, document)
}

const RESPONSE_LIMIT: usize = 16_384;
const MISSING: ErrorCode = ErrorCode {
    code: "example.missing",
    status: 404,
    title: "Missing",
    exit_code: 4,
};
const BROKEN: ErrorCode = ErrorCode {
    code: "example.broken",
    status: 299,
    title: "Broken",
    exit_code: 2,
};

async fn missing() -> ProblemResponse {
    Problem::builder()
        .code(MISSING)
        .detail("Example E-1 doesn't exist or you don't have access.")
        .build()
        .into()
}

async fn broken() -> ProblemResponse {
    Problem::builder()
        .code(BROKEN)
        .detail("Private error context")
        .build()
        .into()
}
