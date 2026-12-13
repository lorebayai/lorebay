use lorebay_problem::{ErrorCode, ExitCodes, InvalidField, Problem};
use serde_json::{json, to_value};

const MISSING: ErrorCode = ErrorCode {
    code: "not_found.generic",
    status: 404,
    title: "Not found",
    exit_code: 4,
};

#[test]
fn problem_document_carries_contract_members() {
    let problem = Problem::builder()
        .code(MISSING)
        .detail("Task T-9 doesn't exist or you don't have access.")
        .build();
    assert_eq!(
        to_value(problem.document(ExitCodes::Include)).unwrap(),
        json!({
            "type": "about:blank",
            "title": "Not found",
            "status": 404,
            "code": "not_found.generic",
            "detail": "Task T-9 doesn't exist or you don't have access.",
            "exit_code": 4
        })
    );
    assert!(
        to_value(problem.document(ExitCodes::Omit))
            .unwrap()
            .get("exit_code")
            .is_none(),
        "web-only routes carry no exit code"
    );

    let invalid = Problem::builder()
        .code(MISSING)
        .detail("x")
        .errors(vec![
            InvalidField::builder()
                .field("profile.name")
                .code("required")
                .detail("Name a profile.")
                .build(),
        ])
        .build();
    assert_eq!(
        to_value(invalid.document(ExitCodes::Omit)).unwrap()["errors"],
        json!([{"field": "profile.name", "code": "required", "detail": "Name a profile."}])
    );
    let taken = Problem::builder()
        .code(ErrorCode {
            code: "space.slug_taken",
            status: 409,
            title: "Slug taken",
            exit_code: 1,
        })
        .detail("team is taken in this namespace. Try team-2.")
        .suggestion(Some("team-2".into()))
        .build();
    assert_eq!(
        to_value(taken.document(ExitCodes::Include)).unwrap()["suggestion"],
        "team-2"
    );
}
