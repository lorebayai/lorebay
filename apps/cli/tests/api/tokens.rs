use std::fs;
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::agent_shell::{pointer_for_token, run_shell};
use crate::helpers::{
    CREDENTIALS_FILE, FakeServer, Server, api, assert_json_error, assert_success, body, list_items,
};

async fn fresh() -> Server {
    Server::signed_in_with(
        json!({"sign_in":{"fresh_for":"15m","advanced":{"device":{"poll":"1s"}}}}),
    )
    .await
}

async fn personal_token(server: &Server) -> Value {
    let browser = server.web_session(&server.username).await;
    server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/tokens",
            json!({"name":"weekly-report","can":"read-write"}),
            Some(&browser),
        )
        .await
}

async fn with_token(server: &Server, token: &Value, arguments: &[&str]) -> Output {
    server
        .cli(arguments)
        .env("LOREBAY_TOKEN", token["secret"].as_str().unwrap())
        .env("LOREBAY_SERVER", &server.url)
        .output()
        .await
        .unwrap()
}

#[tokio::test]
async fn token_commands_and_status_name_the_namespace_without_saving_the_secret() {
    let server = fresh().await;
    let saved = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    let token = personal_token(&server).await;
    let status = with_token(&server, &token, &["status", "--json"]).await;
    assert_success(&status);
    let status = body(&status);
    assert_eq!(status["sign_in"]["kind"], "token");
    assert_eq!(
        status["sign_in"]["token"]["name"], "weekly-report",
        "{status}"
    );
    assert_eq!(status["sign_in"]["namespace"]["slug"], "team", "{status}");
    let text = with_token(&server, &token, &["status"]).await;
    assert_success(&text);
    assert!(String::from_utf8_lossy(&text.stdout).contains("token weekly-report · used now"));
    let listed = server.run(&["token", "list", "--json"]).await;
    assert_success(&listed);
    assert!(
        list_items(&listed)
            .iter()
            .any(|item| item["name"] == "weekly-report")
    );
    assert_eq!(
        fs::read(server.home().join(CREDENTIALS_FILE)).unwrap(),
        saved
    );
    let shown = with_token(&server, &token, &["profile", "show"]).await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains(&server.username));
    let before = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_success(&before);
    let refused = with_token(
        &server,
        &token,
        &["profile", "change", "--name", "Changed", "--json"],
    )
    .await;
    assert_json_error(&refused, 1, "token.control");
    let after = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_success(&after);
    assert_eq!(body(&after), body(&before));
    let ended = server
        .run(&["token", "revoke", "weekly-report", "--json"])
        .await;
    assert_success(&ended);
    let refused = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_json_error(&refused, 3, "token.revoked");
}

#[tokio::test]
async fn token_environment_is_validated_without_showing_its_value() {
    let fake = FakeServer::unauthenticated().await;
    for (secret, code, words) in [
        (
            "lbt_not-a-uuid.secret",
            "cli.usage",
            "LOREBAY_TOKEN must hold",
        ),
        (
            "lbt_11111111-1111-4111-8111-111111111111.secret",
            "cli.usage",
            "Set LOREBAY_SERVER",
        ),
    ] {
        let output = fake
            .cli(&["status", "--json"])
            .env("LOREBAY_TOKEN", secret)
            .output()
            .await
            .unwrap();
        assert_json_error(&output, 2, code);
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(words), "{text}");
        assert!(!text.contains(secret));
    }
}

#[tokio::test]
async fn token_create_prints_the_secret_and_both_environment_variables_once() {
    let fake = FakeServer::start().await;
    let secret = format!("lbt_{}.secret-part", Uuid::now_v7());
    fake.mount_json(
        "POST",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/tokens", fake.namespace_id))
        ),
        201,
        json!({"outcome": "done", "name": "printed-bot", "secret": secret}),
    )
    .await;
    let created = fake.run(&["token", "create", "printed-bot"]).await;
    assert_success(&created);
    let text = String::from_utf8(created.stdout).unwrap();
    assert!(text.contains(&format!("LOREBAY_TOKEN={secret}")));
    assert!(text.contains("LOREBAY_SERVER="));
    assert_eq!(text.matches("LOREBAY_TOKEN=").count(), 1);
    assert!(
        !fs::read_to_string(fake.home.home().join(CREDENTIALS_FILE))
            .unwrap()
            .contains(&secret)
    );
}

#[tokio::test]
async fn an_agent_shell_refuses_a_personal_token() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let mcp_url = format!("{}/mcp/team/{}", fake.url, fake.namespace_id);
    let mut env = pointer_for_token(&fake.home, &mcp_url, "tok-refusal", &agent_id, "agent-tok");
    env.push(("LOREBAY_TOKEN".to_owned(), "secret-never-used".to_owned()));
    let output = run_shell(&fake.home, &env, &["status", "--json"]).await;
    assert_json_error(&output, 1, "caller.person_only");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Agents don't use personal tokens"));
}

#[tokio::test]
async fn token_refuses_device_local_commands_without_touching_saved_sign_ins() {
    let fake = FakeServer::start().await;
    let saved = fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap();
    let secret = format!("lbt_{}.secret-part", fake.namespace_id);
    for env_pair in [None, Some((secret.as_str(), fake.url.as_str()))] {
        for cmd in [
            &["login", "--json"][..],
            &["logout", "--json"],
            &["space", "use", "team", "--json"],
        ] {
            let mut cli = fake.cli(cmd);
            if let Some((token_value, url)) = env_pair {
                cli.env("LOREBAY_TOKEN", token_value)
                    .env("LOREBAY_SERVER", url);
            } else {
                cli.env("LOREBAY_TOKEN", "");
            }
            let err = assert_json_error(&cli.output().await.unwrap(), 2, "cli.usage");
            assert!(
                err["detail"]
                    .as_str()
                    .unwrap()
                    .contains("Unset LOREBAY_TOKEN"),
                "{err}"
            );
        }
    }
    fake.mount_json(
        "GET",
        &format!("/api{}", api(&format!("/namespaces/{}/tokens", fake.namespace_id))),
        403,
        json!({"code": "token.control", "status": 403, "exit_code": 1, "detail": "Personal tokens cannot manage CLI sign-ins."}),
    )
    .await;
    let other_device = fake
        .cli(&[
            "logout",
            "--device",
            "Command line on an unnamed computer",
            "--json",
        ])
        .env("LOREBAY_TOKEN", &secret)
        .env("LOREBAY_SERVER", &fake.url)
        .output()
        .await
        .unwrap();
    assert_json_error(&other_device, 1, "token.control");
    assert_eq!(
        fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap(),
        saved
    );
}

#[tokio::test]
async fn token_opens_links_and_suggests_space_flag_without_saved_sign_ins() {
    let fake = FakeServer::start().await;
    fs::remove_file(fake.home.home().join(CREDENTIALS_FILE)).unwrap();
    let secret = format!("lbt_{}.secret-part", fake.namespace_id);
    let (short, full) = mount_token_task_links(&fake).await;
    for link in [short.as_str(), full.as_str()] {
        let opened = fake
            .cli(&["open", link, "--json"])
            .env("LOREBAY_TOKEN", &secret)
            .env("LOREBAY_SERVER", &fake.url)
            .output()
            .await
            .unwrap();
        assert_success(&opened);
        assert_eq!(body(&opened)["title"], "Token link task");
    }
    let mismatch = fake
        .cli(&["open", "https://other.example.com/team/ops", "--json"])
        .env("LOREBAY_TOKEN", &secret)
        .env("LOREBAY_SERVER", &fake.url)
        .output()
        .await
        .unwrap();
    let detail = assert_json_error(&mismatch, 3, "cli.login_required")["detail"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        detail.contains("This link is for other.example.com") && !detail.contains("lorebay login"),
        "{detail}"
    );

    let missing = fake
        .cli(&["task", "list", "--json"])
        .env("LOREBAY_TOKEN", &secret)
        .env("LOREBAY_SERVER", &fake.url)
        .output()
        .await
        .unwrap();
    let detail = assert_json_error(&missing, 2, "cli.usage")["detail"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        detail.contains("Add --space <slug>.") && !detail.contains("lorebay space use"),
        "{detail}"
    );
}

async fn mount_token_task_links(fake: &FakeServer) -> (String, String) {
    let task_id = Uuid::now_v7().to_string();
    let short = format!("{}/t/abcd1234", fake.url);
    let full = format!("{}/team/annual-plans/tasks/T-1", fake.url);
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/links/abcd1234", fake.namespace_id))
        ),
        200,
        json!({
            "kind": "task", "id": task_id, "key": "T-1", "address": full,
            "space": {"id": Uuid::now_v7(), "slug": "annual-plans", "name": "Annual plans"},
            "namespace": {"id": fake.namespace_id, "slug": "team"},
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("/api{}", api("/namespaces/team")),
        200,
        json!({"id": fake.namespace_id, "slug": "team", "name": "Team", "kind": "org", "person_id": fake.person_id}),
    )
    .await;
    for ns_ref in ["team", fake.namespace_id.as_str()] {
        for task_ref in ["T-1", task_id.as_str()] {
            fake.mount_json(
                "GET",
                &format!(
                    "/api{}",
                    api(&format!(
                        "/namespaces/{ns_ref}/spaces/annual-plans/tasks/{task_ref}"
                    ))
                ),
                200,
                json!({"key": "T-1", "task_id": task_id, "title": "Token link task"}),
            )
            .await;
        }
    }
    (short, full)
}

#[tokio::test]
async fn agent_shell_token_create_waits_and_request_approve_prints_step_up_line() {
    let fake = FakeServer::start().await;
    let (agent_id, req_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let mcp_url = format!("{}/mcp/team/{}", fake.url, fake.namespace_id);
    let env = pointer_for_token(&fake.home, &mcp_url, "token-ask", &agent_id, "agent-tok");
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let short_link = format!("{}/r/tok1234", fake.url);
    let step_up_detail = format!(
        "This request creates the token release-script, so only the step-up page takes it. Approve it there: {short_link}"
    );
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/tokens")))
        .and(header("authorization", "Bearer agent-tok"))
        .and(body_partial_json(json!({"name": "release-script"})))
        .respond_with(
            ResponseTemplate::new(202)
                .set_body_json(json!({"outcome": "waiting", "request_id": req_id})),
        )
        .expect(1)
        .mount(&fake.server)
        .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/requests/{req_id}"),
        200,
        json!({
            "id": req_id, "key": "R-1", "kind": "approval", "status": "pending",
            "short_link": short_link,
            "decisions": [{"operation": "approve_request", "channel_limit": "step_up_page"}],
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/requests/{req_id}/approve")))
        .and(header("authorization", "Bearer fake-access-token"))
        .respond_with(ResponseTemplate::new(202).set_body_json(json!({
            "outcome": "waiting", "request_id": req_id,
            "destination": short_link, "detail": step_up_detail,
        })))
        .expect(1)
        .mount(&fake.server)
        .await;

    let asked = run_shell(
        &fake.home,
        &env,
        &["token", "create", "release-script", "--json"],
    )
    .await;
    assert_eq!(asked.status.code(), Some(5), "{asked:?}");
    assert_eq!(body(&asked)["outcome"], "waiting");
    assert_eq!(body(&asked)["request_id"], req_id);

    let approve = fake
        .run(&["request", "approve", &req_id, "--no-wait"])
        .await;
    assert_eq!(approve.status.code(), Some(5), "{approve:?}");
    let stderr = String::from_utf8_lossy(&approve.stderr);
    assert!(stderr.contains(&step_up_detail), "{stderr}");
}
