use lorebay_messages::Message;
use lorebay_problem::{ErrorCode, ExitCodes, InvalidField, PreviewItem, Problem, ProblemMembers};
use serde_json::{Map, Result, json, to_value};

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
        .detail(Message::verbatim(
            "Task T-9 doesn't exist or you don't have access.",
        ))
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
        .detail(Message::verbatim("x"))
        .errors(vec![
            InvalidField::builder()
                .field("profile.name")
                .code("required")
                .detail(Message::verbatim("Name a profile."))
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
        .detail(Message::verbatim(
            "team is taken in this namespace. Try team-2.",
        ))
        .suggestion(Some(Message::verbatim("team-2")))
        .build();
    assert_eq!(
        to_value(taken.document(ExitCodes::Include)).unwrap()["suggestion"],
        "team-2"
    );
    assert_preview_wire_shape(problem).unwrap();
}

#[test]
fn problem_document_writes_host_members_beside_its_own() {
    let problem = Problem::builder()
        .code(MISSING)
        .detail(Message::verbatim("Related records are unavailable."))
        .members(
            ProblemMembers::try_from(Map::from_iter([
                ("affected".into(), json!([{"key": "T-1", "reason": null}])),
                ("count".into(), json!(1)),
            ]))
            .unwrap(),
        )
        .build();
    assert_eq!(
        to_value(problem.document(ExitCodes::Include)).unwrap(),
        json!({
            "type": "about:blank", "title": "Not found", "status": 404,
            "code": "not_found.generic", "exit_code": 4,
            "detail": "Related records are unavailable.",
            "affected": [{"key": "T-1", "reason": null}], "count": 1
        })
    );
}

#[test]
fn problem_refuses_host_member_named_as_its_own() {
    let names = "type title code status detail exit_code errors suggestion challenge reason \
                 retry_at proposal removed preview retiring message_code";
    for name in names.split_ascii_whitespace() {
        let error =
            ProblemMembers::try_from(Map::from_iter([(name.to_owned(), json!("host value"))]))
                .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Reserved problem member '{name}'")
        );
    }
}

fn assert_preview_wire_shape(mut problem: Problem) -> Result<()> {
    let items = vec![
        PreviewItem::Line(Message::verbatim("Access ends now.")),
        PreviewItem::Record([("target".into(), json!("T-1"))].into()),
    ];
    for (preview, expected) in [
        (Vec::new(), json!([])),
        (items, json!(["Access ends now.", {"target": "T-1"}])),
    ] {
        problem.preview = Some(preview);
        assert_eq!(
            to_value(problem.document(ExitCodes::Include))?["preview"],
            expected,
            "clients distinguish an empty preview and retain line/record order"
        );
    }
    Ok(())
}
