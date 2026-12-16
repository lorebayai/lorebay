use super::{
    Server, assert_success, assert_usage, create_entry, knowledge_json, knowledge_key,
    person_request_json, request_key, request_proposal_id, show_entry,
};
use crate::helpers::output_args;
use serde_json::{Value, from_slice};

pub async fn assert_outdated_approval(
    server: &Server,
    space: &str,
    approver: Option<&str>,
    guidance: &str,
) {
    let current = show_entry(server, space, &knowledge_key(1)).await;
    let key = request_proposal_id(server, space, &request_key(1)).await;
    let shown = super::show_person_request(server, space, &request_key(1)).await;
    for mode in ["human", "json"] {
        let arguments = output_args(
            mode,
            &[
                "knowledge",
                "approve",
                &key,
                "--space",
                space,
                "--hash",
                shown["proposals"][0]["hash"].as_str().unwrap(),
            ],
        );
        let output = match approver {
            Some(username) => server.run_as(username, &arguments).await,
            None => server.run(&arguments).await,
        };
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let text = String::from_utf8(output.stderr).unwrap();
        let message = if mode == "json" {
            let problem = from_slice::<Value>(text.as_bytes()).unwrap();
            assert_eq!(problem["code"], "knowledge.proposal_out_of_date");
            assert_eq!(problem["status"], 409);
            problem["detail"].as_str().unwrap().to_owned()
        } else {
            text.trim_end().to_owned()
        };
        assert!(message.ends_with(guidance), "{message}");
        assert_eq!(show_entry(server, space, &knowledge_key(1)).await, current);
    }
}

pub async fn require_seen_versions(server: &Server, space: &str) {
    for args in [
        vec!["knowledge", "approve", &request_key(1), "--space", space],
        vec![
            "knowledge",
            "decline",
            &request_key(1),
            "--space",
            space,
            "--text",
            "Read first",
        ],
        vec![
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            space,
            "--content",
            "Changed",
        ],
        vec![
            "knowledge",
            "remove",
            &knowledge_key(1),
            "--space",
            space,
            "--yes",
        ],
        vec!["knowledge", "restore", &knowledge_key(1), "--space", space],
        vec![
            "request",
            "change",
            &knowledge_key(1),
            "--space",
            space,
            "--content",
            "Changed",
        ],
        vec!["request", "delete", &knowledge_key(1), "--space", space],
    ] {
        let mut args = args;
        args.extend(["--json"]);
        let output = server.run(&args).await;
        assert_usage(&output);
        let flag = if args[0] == "knowledge" && matches!(args[1], "approve" | "decline") {
            "--hash"
        } else {
            "--version"
        };
        assert!(String::from_utf8(output.stderr).unwrap().contains(flag));
    }
}

pub async fn refuse_stale_knowledge(server: &Server, space: &str) {
    let changed = knowledge_json(
        server,
        &[
            "edit",
            &knowledge_key(1),
            "--space",
            space,
            "--version",
            "1",
            "--content",
            "Current",
        ],
    )
    .await;
    assert_eq!(changed["version"], 2);
    for args in [
        vec![
            "knowledge",
            "edit",
            &knowledge_key(1),
            "--space",
            space,
            "--version",
            "1",
            "--content",
            "Lost",
        ],
        vec![
            "knowledge",
            "remove",
            &knowledge_key(1),
            "--space",
            space,
            "--version",
            "1",
            "--yes",
        ],
    ] {
        let mut args = args;
        args.extend(["--json"]);
        let output = server.run(&args).await;
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            from_slice::<Value>(&output.stderr).unwrap()["code"],
            "knowledge.version_changed"
        );
    }
}

pub async fn assert_revised_approval(server: &Server, space: &str, key: &str) {
    let proposal = request_proposal_id(server, space, key).await;
    let approved = server
        .run(&[
            "knowledge",
            "approve",
            &proposal,
            "--space",
            space,
            "--hash",
            super::show_person_request(server, space, key).await["proposals"][0]["hash"]
                .as_str()
                .unwrap(),
        ])
        .await;
    assert_success(&approved);
    let shown = server
        .run(&["knowledge", "show", &knowledge_key(1), "--space", space])
        .await;
    assert_success(&shown);
    assert!(
        String::from_utf8(shown.stdout)
            .unwrap()
            .contains("Version: 1\n")
    );
    refuse_stale_knowledge(server, space).await;
}

pub async fn prepare_outdated_proposal(server: &Server, space: &str) {
    create_entry(server, space, "Guide", "Original", "Old").await;
    person_request_json(
        server,
        &[
            "change",
            &knowledge_key(1),
            "--version",
            "1",
            "--space",
            space,
            "--content",
            "Proposal",
        ],
    )
    .await;
    knowledge_json(
        server,
        &[
            "edit",
            &knowledge_key(1),
            "--space",
            space,
            "--content",
            "Person's edit",
        ],
    )
    .await;
}
