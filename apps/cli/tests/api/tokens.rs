use crate::agent_shell;
use crate::helpers::create;
use std::fs;
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{CREDENTIALS_FILE, Server, assert_json_error, assert_success, body};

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
    assert!(body(&listed).to_string().contains("weekly-report"));
    assert_eq!(
        fs::read(server.home().join(CREDENTIALS_FILE)).unwrap(),
        saved
    );
    let ended = server
        .run(&["token", "revoke", "weekly-report", "--json"])
        .await;
    assert_success(&ended);
    let refused = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_json_error(&refused, 3, "token.revoked");
}

#[tokio::test]
async fn token_profile_reads_but_cannot_change_the_person() {
    let server = fresh().await;
    let token = personal_token(&server).await;
    let profile = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_success(&profile);
    let refused = with_token(
        &server,
        &token,
        &["profile", "change", "--name", "Changed", "--json"],
    )
    .await;
    assert_json_error(&refused, 1, "token.control");
    let profile_after = with_token(&server, &token, &["profile", "show", "--json"]).await;
    assert_success(&profile_after);
    assert_eq!(body(&profile)["name"], body(&profile_after)["name"]);
}

#[tokio::test]
async fn token_environment_is_validated_without_showing_its_value() {
    let server = Server::start().await;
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
        let output = server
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
    let server = fresh().await;
    let (opener, _) = server.browser_opener();
    let child = server
        .cli(&["token", "create", "printed-bot"])
        .env("BROWSER", opener)
        .spawn()
        .unwrap();
    let created = server
        .finish_confirming(child, &["creating token printed-bot"])
        .await;
    assert_success(&created);
    let text = String::from_utf8(created.stdout).unwrap();
    let secret = text.lines().find(|line| line.starts_with("lbt_")).unwrap();
    assert!(text.contains(&format!("LOREBAY_TOKEN={secret}")));
    assert!(text.contains("LOREBAY_SERVER="));
    assert_eq!(text.matches("LOREBAY_TOKEN=").count(), 1);
    assert!(
        !fs::read_to_string(server.home().join(CREDENTIALS_FILE))
            .unwrap()
            .contains(secret)
    );
}

#[tokio::test]
async fn an_agent_shell_refuses_a_personal_token() {
    let server = fresh().await;
    create(&server, "Team").await;
    let agent = server.agent("Claude Code").await;
    let mut env =
        agent_shell::agent_shell(&server, Some(&agent), (None, None), "token-shell").await;
    env.push(("LOREBAY_TOKEN".into(), "secret-never-used".into()));
    let output = agent_shell::run_shell(&server, &env, &["status", "--json"]).await;
    assert_json_error(&output, 1, "caller.person_only");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Agents don't use personal tokens"));
}
