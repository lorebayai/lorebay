use axum::Router;
use axum::routing::get;
use http::StatusCode;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use lorebay_http::{ProblemResponse, ProblemSettings, apply_problems, malformed};
use lorebay_problem::ExitCodes;
use serde_json::json;

use crate::helpers::{HOST, call, example_router, request};

#[tokio::test]
async fn problem_answers_contract_members_under_v1() {
    let router = example_router().merge(render(Router::new().route(
        "/v1/malformed",
        get(|| async { ProblemResponse::from(malformed()) }),
    )));
    let missing = json!({
        "type": "about:blank",
        "title": "Missing",
        "status": 404,
        "code": "example.missing",
        "detail": "Example E-1 doesn't exist or you don't have access.",
        "exit_code": 4
    });
    let unreadable = json!({
        "type": "about:blank",
        "title": "Malformed call",
        "status": 400,
        "code": "validation.malformed",
        "detail": "Lorebay couldn't read this call.",
        "exit_code": 2
    });
    for (path, status, expected) in [
        ("/v1/missing", StatusCode::NOT_FOUND, missing),
        ("/v1/malformed", StatusCode::BAD_REQUEST, unreadable),
    ] {
        let (actual_status, headers, body) = call(router.clone(), request(path)).await;

        assert_eq!(actual_status, status);
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        assert!(
            !headers.contains_key(RETRY_AFTER),
            "a refusal the caller must correct has no retry delay"
        );
        assert_eq!(body, expected);
    }
}

fn render(router: Router) -> Router {
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    apply_problems(router, settings)
}
