use std::fs;
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::agent_shell::{fake_agent_shell, run_shell};
use crate::helpers::{
    FakeServer, PersonAttachKind, Server, WAIT, api, assert_json_error,
    assert_person_upload_resumes, assert_secret_refused, assert_success, body, create_goal_check,
    goal_check_args, knowledge_context, large_bytes, list_items, space_path, write_secret_file,
    write_test_file,
};

#[tokio::test]
async fn goal_set_list_and_show_answer_as_the_web_api() {
    let (server, space) = knowledge_context().await;
    let empty = server.run(&["goal", "list", "--space", &space]).await;
    assert_success(&empty);
    assert!(String::from_utf8_lossy(&empty.stdout).contains("Set one with lorebay goal set."));
    let set = set(
        &server,
        &space,
        &[
            "--check",
            "10 partners live",
            "--check",
            "Support ready",
            "--budget",
            "$400",
        ],
    )
    .await;
    assert_success(&set);
    let text = String::from_utf8_lossy(&set.stdout);
    assert!(text.contains("G-1 · Launch the partner program · Active · "));
    assert!(text.contains(&format!("Work on G-1 in {space}: ")));
    let path = format!("{}/goals/G-1", space_path(&space));
    let goal = get(&server, &path).await;
    assert_eq!(goal["terms"]["budget"]["unit"], "usd");
    assert_eq!(goal["checks"][0]["kind"], "pass_fail");
    assert!(goal["checks"][0]["decider"].is_null());
    let list = server
        .run(&["goal", "list", "--space", &space, "--json"])
        .await;
    assert_success(&list);
    assert_eq!(
        json!(list_items(&list)),
        get(&server, &format!("{}/goals", space_path(&space))).await["items"]
    );
    let human = server.run(&["goal", "list", "--space", &space]).await;
    assert!(String::from_utf8_lossy(&human.stdout).contains("New · no agent yet"));
    let namespace = server.run(&["goal", "list", "--json"]).await;
    assert_success(&namespace);
    assert_eq!(
        json!(list_items(&namespace)),
        get(&server, "/v1/namespaces/team/goals").await["items"]
    );
    assert_goal_names(&server, &space, &goal).await;
    assert_standing_goal_and_outline_parity(&server, &space).await;
    assert_json_error(
        &server.run(&["goal", "show", "G-1", "--json"]).await,
        2,
        "cli.usage",
    );
}

async fn assert_standing_goal_and_outline_parity(server: &Server, space: &str) {
    let finite_outline = server
        .run(&["goal", "outline", "G-1", "--space", space, "--json"])
        .await;
    assert_success(&finite_outline);
    let finite_web = get(
        server,
        &format!("{}/goals/G-1/outline?text=true", space_path(space)),
    )
    .await;
    assert_eq!(body(&finite_outline), finite_web);
    assert!(finite_web["chapters"][0].get("spend_amounts").is_none());
    assert!(finite_web["chapters"][0].get("over_budget").is_none());
    assert!(finite_web["chapters"][0].get("period_result").is_none());

    let set_standing = server
        .run(&[
            "goal",
            "set",
            "--space",
            space,
            "--title",
            "Keep builds green",
            "--outcome",
            "Main stays deployable",
            "--check",
            "CI passes",
            "--period",
            "week",
        ])
        .await;
    assert_success(&set_standing);
    let cli_goal = server
        .run(&["goal", "show", "G-2", "--space", space, "--json"])
        .await;
    assert_success(&cli_goal);
    let web_goal = get(server, &format!("{}/goals/G-2", space_path(space))).await;
    assert_eq!(body(&cli_goal), web_goal);
    assert_eq!(web_goal["standing"]["held_count"], 0);
    assert_eq!(web_goal["standing"]["settled_count"], 0);
    assert!(web_goal["standing"]["burn_rate_percent"].is_null());

    let cli_outline = server
        .run(&["goal", "outline", "G-2", "--space", space, "--json"])
        .await;
    assert_success(&cli_outline);
    let web_outline = get(
        server,
        &format!("{}/goals/G-2/outline?text=true", space_path(space)),
    )
    .await;
    assert_eq!(body(&cli_outline), web_outline);
    assert_eq!(web_outline["chapters"][0]["spend_amounts"], json!([]));
    assert!(web_outline["chapters"][0].get("over_budget").is_none());
    assert!(web_outline["chapters"][0].get("period_result").is_none());
}

async fn assert_goal_names(server: &Server, space: &str, goal: &Value) {
    let space_id = goal["space"]["id"].as_str().unwrap_or_default();
    let human = server
        .run(&["goal", "show", "G-1", "--space", space_id])
        .await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("No agent is working on this yet."));
    assert!(text.contains(&format!(
        "Run lorebay space join-prompt team/{space} to connect an agent."
    )));
    let opened = server.run(&["open", &format!("team/{space}#G-1")]).await;
    assert_success(&opened);
    assert!(
        String::from_utf8_lossy(&opened.stdout)
            .contains("G-1 · Launch the partner program · Active · ")
    );
    let address = format!("{}/team/{space}/goals/G-1", server.url);
    for args in [
        vec!["goal", "show", "G-1", "--space", space, "--json"],
        vec![
            "goal",
            "show",
            goal["id"].as_str().unwrap_or_default(),
            "--space",
            space,
            "--json",
        ],
        vec!["goal", "show", &address, "--json"],
    ] {
        let output = server.run(&args).await;
        assert_success(&output);
        assert_eq!(body(&output), *goal);
    }
    let version = format!("{address}?v=1");
    let reference = format!("team/{space}#G-1");
    for named in [&version, &reference] {
        let shown = server.run(&["goal", "show", named, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown), *goal);
    }
    for named in [&address, &reference, &version] {
        let opened = server.run(&["open", named, "--json"]).await;
        assert_success(&opened);
        assert_eq!(body(&opened), *goal);
    }
}

async fn get(server: &Server, path: &str) -> Value {
    let credentials = server.credentials();
    server
        .json(
            Method::GET,
            path,
            json!(null),
            credentials["access_token"].as_str(),
        )
        .await
}

async fn set(server: &Server, space: &str, flags: &[&str]) -> Output {
    let mut args = vec![
        "goal",
        "set",
        "--space",
        space,
        "--outcome",
        "Launch the partner program",
        "--due",
        "2099-12-05",
    ];
    args.extend_from_slice(flags);
    server.run(&args).await
}

#[tokio::test]
async fn goal_confirm_no_wait_exits_five() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let goal_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    let short_link = format!("{}/r/goalconf", fake.url);
    let goal = json!({
        "id": goal_id,
        "key": "G-1",
        "space": {"id": space_id, "slug": "team"},
        "terms": {"version": 1},
        "waiting": [{"request": {"id": req_id, "key": "R-1"}}],
    });
    for suffix in ["G-1", &goal_id] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/team/goals/{suffix}"),
            200,
            goal.clone(),
        )
        .await;
    }
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "achievement",
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
            "short_link": short_link,
        }),
    )
    .await;
    let waiting = json!({"outcome": "waiting", "request_id": req_id, "destination": short_link, "detail": format!("Confirm on {short_link}")});
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{space_id}/goals/{goal_id}/confirm"),
        202,
        waiting,
    )
    .await;

    let (opener, marker) = fake.home.browser_opener();
    for (command, key) in [("goal", "G-1"), ("request", "R-1")] {
        let output = fake
            .cli(&[command, "confirm", key, "--space", "team", "--no-wait"])
            .env("BROWSER", &opener)
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(5));
        assert!(String::from_utf8_lossy(&output.stderr).contains(&short_link));
        assert!(!marker.exists());
    }
}

#[tokio::test]
async fn file_remove_refuses_versioned_short_link() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_path}/links/abcd1234"),
        200,
        json!({
            "kind": "file",
            "id": Uuid::now_v7(),
            "key": "F-1",
            "address": format!("{}/team/team/files/F-1", fake.url),
            "space": {"id": Uuid::now_v7(), "slug": "team"},
            "namespace": {"id": fake.namespace_id, "slug": "team"},
        }),
    )
    .await;
    let versioned = format!("{}/f/abcd1234?v=1", fake.url);
    let refused = fake.run(&["file", "remove", &versioned, "--yes"]).await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("version 1"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
}

#[tokio::test]
async fn goal_change_relay_infers_version_without_decision_controls() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let goal_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/goals/G-1"),
        200,
        json!({
            "id": goal_id,
            "key": "G-1",
            "terms": {"version": 1},
            "proposed": {"request": {"id": req_id, "key": "R-1"}},
            "waiting": [{"kind": "proposal", "request": {"id": req_id, "key": "R-1"}}],
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/{req_id}"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "proposal",
            "status": "pending",
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/team/goals/{goal_id}/approve"
        )))
        .and(body_partial_json(json!({"version": 1, "request": req_id})))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"outcome": "done", "terms": {"version": 2}, "title": "Small launch"}),
        ))
        .expect(1)
        .mount(&fake.server)
        .await;

    assert_success(
        &fake
            .run(&["request", "show", &req_id, "--space", "team"])
            .await,
    );
    let approved = fake
        .run(&["goal", "approve", "G-1", "--space", "team", "--json"])
        .await;
    assert_success(&approved);
    assert_eq!(body(&approved)["terms"]["version"], 2);
    assert_eq!(body(&approved)["title"], "Small launch");
}

async fn mount_goal_decline_offer(fake: &FakeServer) -> String {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (goal_id, req_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/goals/G-1"),
        200,
        json!({
            "id": goal_id, "key": "G-1", "terms": {"version": 1},
            "waiting": [
                {"kind": "ownership", "request": {"id": Uuid::now_v7(), "key": "R-1"}},
                {"kind": "proposal", "request": {"id": req_id, "key": "R-2"}},
            ],
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/{req_id}"),
        200,
        json!({
            "id": req_id, "key": "R-2", "kind": "proposal", "status": "pending",
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/team/goals/{goal_id}/decline"
        )))
        .and(body_partial_json(
            json!({"version": 1, "request": req_id, "reason": "Keep the current scope"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"outcome": "done", "changes_waiting": null, "waiting": [{"kind": "ownership"}]}),
        ))
        .expect(1)
        .mount(&fake.server)
        .await;
    req_id
}

#[tokio::test]
async fn goal_decline_infers_change_version_while_offer_waits_on_another_member() {
    let fake = FakeServer::start().await;
    let req_id = mount_goal_decline_offer(&fake).await;

    assert_success(
        &fake
            .run(&["request", "show", &req_id, "--space", "team"])
            .await,
    );
    let declined = fake
        .run(&[
            "goal",
            "decline",
            "G-1",
            "--space",
            "team",
            "--reason",
            "Keep the current scope",
            "--json",
        ])
        .await;
    assert_success(&declined);
    assert!(body(&declined)["changes_waiting"].is_null());
    assert_eq!(body(&declined)["waiting"][0]["kind"], "ownership");
}

async fn mount_goal_proposal(fake: &FakeServer) -> (String, String, String) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let goal_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/goals/G-1"),
        200,
        json!({
            "id": goal_id,
            "key": "G-1",
            "terms": {"version": 1},
            "waiting": [{"kind": "proposal", "request": {"id": req_id, "key": "R-1"}}],
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/{req_id}"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "proposal",
            "status": "pending",
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
        }),
    )
    .await;
    (ns_path, goal_id, req_id)
}

#[tokio::test]
async fn goal_decide_after_not_me_exits_without_opening_browser() {
    let fake = FakeServer::start().await;
    let (ns_path, goal_id, req_id) = mount_goal_proposal(&fake).await;
    let needs_click = json!({"outcome": "waiting", "needs_click": true, "detail": "Sam took this answer back. Open in browser."});
    for verb in ["approve", "decline"] {
        fake.mount_json(
            "POST",
            &format!("{ns_path}/spaces/team/goals/{goal_id}/{verb}"),
            202,
            needs_click.clone(),
        )
        .await;
    }
    assert_success(
        &fake
            .run(&["request", "show", &req_id, "--space", "team"])
            .await,
    );

    let (opener, marker) = fake.home.browser_opener();
    for args in [
        &["goal", "approve", "G-1", "--space", "team", "--json"][..],
        &[
            "goal", "decline", "G-1", "--space", "team", "--reason", "Not now", "--json",
        ],
    ] {
        let out = fake
            .cli(args)
            .env("BROWSER", &opener)
            .output()
            .await
            .unwrap();
        assert_eq!(out.status.code(), Some(5));
        assert_eq!(body(&out)["needs_click"], true);
        assert!(
            body(&out)["detail"]
                .as_str()
                .unwrap()
                .contains("took this answer back")
        );
        assert!(!marker.exists());
    }
}

#[tokio::test]
async fn goal_set_derives_title_up_to_server_texts_title_limit() {
    let fake = FakeServer::unauthenticated().await;
    let mut discovery = fake.default_discovery();
    discovery["limits"]["texts"]["title"] = json!(400);
    fake.mount_discovery(discovery).await;
    fake.seed_credentials(&fake.home.home());
    let mut saved = fake.credentials();
    saved["limits"]["texts"]["title"] = json!(400);
    fake.save_credentials(&saved);

    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/spaces/long-titles/goals")))
        .respond_with(|req: &wiremock::Request| {
            let input: Value = serde_json::from_slice(&req.body).unwrap();
            ResponseTemplate::new(201)
                .set_body_json(json!({"outcome": "done", "key": "G-1", "title": input["title"]}))
        })
        .mount(&fake.server)
        .await;

    let outcome = format!("{}end", "word ".repeat(59));
    assert_eq!(outcome.chars().count(), 298);
    let output = fake
        .run(&[
            "goal",
            "set",
            "--space",
            "long-titles",
            "--outcome",
            &outcome,
            "--check",
            "Ready",
            "--due",
            "2027-01-15",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["title"], outcome);
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn goal_approve_hands_off_to_step_up_and_prints_receipt() {
    let fake = FakeServer::start().await;
    let (ns_path, goal_id, req_id) = mount_goal_proposal(&fake).await;
    let short_link = format!("{}/r/goalstep", fake.url);
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/team/goals/{goal_id}/approve"),
        202,
        json!({"outcome": "waiting", "request_id": req_id, "destination": short_link, "detail": format!("Approve on {short_link}")}),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/requests/{req_id}"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "status": "resolved",
            "target": {"kind": "goal", "key": "G-1"},
            "resolution": {"decision": "approve_goal", "by": {"name": fake.username}, "channel": "on the step-up page", "resolved_at": "2026-12-01T12:00:00Z"},
        }),
    )
    .await;

    assert_success(
        &fake
            .run(&["request", "show", &req_id, "--space", "team"])
            .await,
    );
    let (opener, marker) = fake.home.browser_opener();
    let no_wait = fake
        .cli(&["goal", "approve", "G-1", "--space", "team", "--no-wait"])
        .env("BROWSER", &opener)
        .output()
        .await
        .unwrap();
    assert_eq!(no_wait.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&no_wait.stderr).contains(&short_link));
    assert!(!marker.exists());

    let child = fake
        .cli(&["goal", "approve", "G-1", "--space", "team"])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(fake.home.wait_for_browser_url(&marker).await, short_link);
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("approved") && stdout.contains("on the step-up page"),
        "{stdout}"
    );
}

async fn mount_replaced_goal_proposal(fake: &FakeServer) -> (String, String, String, String) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (goal_id, req1, req2) = (
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
    );
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/R-1"),
        200,
        json!({
            "id": req1, "key": "R-1", "kind": "proposal", "status": "pending",
            "approval_version": "av-1",
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/goals/G-1"),
        200,
        json!({
            "id": goal_id, "key": "G-1", "terms": {"version": 1},
            "waiting": [{"kind": "proposal", "request": {"id": req2, "key": "R-2"}}],
        }),
    )
    .await;
    for suffix in ["R-2", &req2] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/team/requests/{suffix}"),
            200,
            json!({
                "id": req2, "key": "R-2", "kind": "proposal", "status": "pending",
                "decisions": [{"operation": "approve_goal"}],
                "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1},
            }),
        )
        .await;
    }
    (ns_path, goal_id, req1, req2)
}

#[tokio::test]
async fn goal_approval_refuses_a_replacement_with_the_same_version() {
    let fake = FakeServer::start().await;
    let (ns_path, goal_id, _req1, req2) = mount_replaced_goal_proposal(&fake).await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/team/goals/{goal_id}/approve"
        )))
        .and(body_partial_json(json!({"version": 1, "request": req2})))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"outcome": "done", "terms": {"version": 2}})),
        )
        .expect(1)
        .mount(&fake.server)
        .await;

    assert_success(
        &fake
            .run(&["request", "show", "R-1", "--space", "team"])
            .await,
    );
    let refused = fake
        .run(&[
            "goal",
            "approve",
            "G-1",
            "--space",
            "team",
            "--version",
            "1",
            "--json",
        ])
        .await;
    assert_eq!(refused.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    let mark = problem["preview"]["approval_version"].as_str().unwrap();
    assert_success(
        &fake
            .run(&[
                "request",
                "approve",
                &req2,
                "--space",
                "team",
                "--version",
                mark,
            ])
            .await,
    );
}

#[tokio::test]
async fn goal_and_request_not_yet_send_check_flag() {
    let fake = FakeServer::start().await;
    mount_not_yet_check_fixtures(&fake).await;
    assert_success(
        &fake
            .run(&[
                "goal", "not-yet", "G-1", "--space", "team", "--reason", "Fix C-1", "--check",
                "C-1", "--json",
            ])
            .await,
    );
    assert_success(
        &fake
            .run(&[
                "request", "not-yet", "R-1", "--space", "team", "--reason", "Fix C-1", "--check",
                "C-1", "--json",
            ])
            .await,
    );
}

async fn mount_not_yet_reads(fake: &FakeServer) -> (String, String, String) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let goal_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    let goal = json!({
        "id": goal_id,
        "key": "G-1",
        "space": {"id": space_id, "slug": "team"},
        "revision": 2,
        "terms": {"version": 2}
    });
    for suffix in ["G-1", &goal_id] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/team/goals/{suffix}"),
            200,
            goal.clone(),
        )
        .await;
    }
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/requests/R-1"),
        200,
        json!({
            "id": req_id,
            "key": "R-1",
            "kind": "achievement",
            "status": "pending",
            "space": {"id": space_id, "slug": "team"},
            "decisions": [{"operation": "confirm"}],
            "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 2}
        }),
    )
    .await;
    (ns_path, space_id, goal_id)
}

async fn mount_not_yet_check_fixtures(fake: &FakeServer) {
    let (ns_path, space_id, goal_id) = mount_not_yet_reads(fake).await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/{space_id}/goals/{goal_id}/not-yet"
        )))
        .and(body_partial_json(json!({
            "reason": "Fix C-1",
            "check": "C-1",
            "revision": 2
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "outcome": "done",
            "id": goal_id,
            "key": "G-1"
        })))
        .expect(2)
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn request_not_yet_retry_preserves_check_flag() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let env = fake_agent_shell(
        &fake,
        Some("tok"),
        (Some(&agent_id), Some("team")),
        "not-yet-retry",
    )
    .await;
    let (ns_path, space_id, goal_id) = mount_not_yet_reads(&fake).await;
    let not_yet_path = format!("{ns_path}/spaces/{space_id}/goals/{goal_id}/not-yet");
    Mock::given(method("POST"))
        .and(path(&not_yet_path))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({
            "code": "server.timeout",
            "status": 503,
            "exit_code": 8,
            "detail": "Timed out."
        })))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(&not_yet_path))
        .and(body_partial_json(json!({
            "reason": "Fix C-1",
            "check": "C-1",
            "quote": "Check C-1 first",
            "revision": 2
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "outcome": "done",
            "id": goal_id,
            "key": "G-1"
        })))
        .expect(1)
        .mount(&fake.server)
        .await;

    let args = [
        "request",
        "not-yet",
        "R-1",
        "--space",
        "team",
        "--reason",
        "Fix C-1",
        "--check",
        "C-1",
        "--quote",
        "Check C-1 first",
        "--json",
    ];
    let first = run_shell(&fake.home, &env, &args).await;
    assert_eq!(first.status.code(), Some(8), "{first:?}");
    let second = run_shell(&fake.home, &env, &args).await;
    assert_success(&second);
}

#[tokio::test]
async fn goal_check_attaches_large_file_as_person() {
    let (server, space) = knowledge_context().await;
    create_goal_check(&server, &space).await;
    let payload = large_bytes(9 * 1024 * 1024);
    let file = write_test_file(server.cli_home.directory.path(), "evidence.bin", &payload);

    let checked = server.run(&goal_check_args(&file, &space, false)).await;
    assert_success(&checked);
    assert!(String::from_utf8_lossy(&checked.stdout).contains("C-1 · "));

    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    let file_info = &goal["terms"]["checks"][0]["findings"][0]["evidence"]["file"];
    assert_eq!(file_info["name"], "evidence.bin");
    let key = file_info["key"].as_str().unwrap();

    let downloads = server.cli_home.directory.path().join("downloads");
    fs::create_dir(&downloads).unwrap();
    let args = [
        "file",
        "download",
        key,
        "--space",
        &space,
        "--to",
        downloads.to_str().unwrap(),
    ];
    assert_success(&server.run(&args).await);
    assert_eq!(fs::read(downloads.join("evidence.bin")).unwrap(), payload);
}

#[tokio::test]
async fn goal_check_with_file_resumes_with_same_key_and_target() {
    assert_person_upload_resumes(PersonAttachKind::GoalCheck).await;
}

#[tokio::test]
async fn goal_check_with_secret_file_leaves_no_finding() {
    let (server, space) = knowledge_context().await;
    create_goal_check(&server, &space).await;
    let secret = write_secret_file(server.cli_home.directory.path());
    assert_secret_refused(&server, &space, &goal_check_args(&secret, &space, true)).await;
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(goal["terms"]["checks"][0]["findings"], json!([]));
}
