use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use crate::agent_shell::{find_agent_id, run_shell};
use crate::helpers::{
    FakeServer, Server, WAIT, api, assert_json_error, assert_success, at_terminal, create,
    list_items,
};

const RUN_AGENT: &str = "Claude Code";
const RUN_CODE_GRANT: &str = "urn:lorebay:params:oauth:grant-type:run-code";
const ENDED: &str = "The run's sign-in in LOREBAY_RUN_CREDENTIAL has ended. A person adds a new one with lorebay agent add-run.";

fn settings() -> Value {
    json!({"sign_in": {"fresh_for": "15m", "advanced": {"device": {"poll": "1s"}}}})
}

async fn exchange(server: &Server, client: &str, code: &str) -> String {
    let form = [
        ("grant_type", RUN_CODE_GRANT),
        ("client_id", client),
        ("code", code),
    ];
    let tokens = server.token(&form).await;
    format!("{client}.{}", tokens["refresh_token"].as_str().unwrap())
}

struct Run {
    env: Vec<(String, String)>,
    secret: String,
}

async fn run_of(server: &Server, url: &str, spaces: &[&str], space: Value) -> Run {
    for name in spaces {
        create(server, name).await;
    }
    server.agent(RUN_AGENT).await;
    let agent = find_agent_id(server, RUN_AGENT).await;
    let browser = server.web_session(&server.username).await;
    let path = format!("/v1/namespaces/team/agents/{agent}/runs");
    let added = server
        .internal_json(Method::POST, &path, space, Some(&browser))
        .await;
    let client = added["sign_in"]["client_id"].as_str().unwrap();
    let credential = exchange(server, client, added["code"].as_str().unwrap()).await;
    let env = [
        ("LOREBAY_RUN_CREDENTIAL", credential.as_str()),
        ("LOREBAY_SERVER", url),
        ("LOREBAY_AGENT_SHELL", "broken"),
    ];
    Run {
        env: env
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into(),
        secret: credential.rsplit_once('.').unwrap().1.to_owned(),
    }
}

fn assert_no_secret(output: &Output, secret: &str) {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(
            !text.to_lowercase().contains(&secret.to_lowercase()),
            "{text}"
        );
        assert!(!text.contains("eyJ"), "{text}");
    }
}

fn assert_not_saved(folder: &Path, secret: &str) {
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_not_saved(&path, secret);
        } else {
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            assert!(!text.contains(secret), "{}", path.display());
            assert!(!text.contains("eyJ") || path.ends_with("cli/credentials.json"));
        }
    }
}

#[tokio::test]
async fn run_writes_as_its_agent_and_saves_no_secret() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(&server, &server.url, &["Dev"], json!({})).await;

    let args = [
        "request",
        "create",
        "p.md",
        "--space",
        "dev",
        "--summary",
        "S",
        "--content",
        "C",
        "--rationale",
        "R",
    ];
    let proposed = run_shell(&server.cli_home, &run.env, &args).await;

    assert_success(&proposed);
    assert_no_secret(&proposed, &run.secret);
    assert_not_saved(&server.home(), &run.secret);
    assert_not_saved(&server.cli_home.directory.path().join("home"), &run.secret);
    let listed = server
        .run(&["request", "list", "--space", "dev", "--json"])
        .await;
    assert_eq!(list_items(&listed)[0]["asker"]["name"], RUN_AGENT);
}

#[tokio::test]
async fn person_only_commands_are_refused_for_run() {
    let fake = FakeServer::start().await;
    let payload = serde_json::to_string(&json!({"tenant_id": fake.namespace_id})).unwrap();
    let claims = base64_url_nopad(payload.as_bytes());
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        200,
        json!({
            "access_token": format!("h.{claims}.s"),
            "refresh_token": "run-ref",
            "expires_in": 900,
            "token_type": "Bearer",
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/session-start", fake.namespace_id))
        ),
        200,
        json!({
            "agent": {"id": Uuid::now_v7(), "name": RUN_AGENT},
            "sponsor": {"id": fake.person_id, "name": fake.username},
            "namespace": {"id": fake.namespace_id, "slug": "team"},
            "space": null,
        }),
    )
    .await;
    let secret = format!("{}Ab1", "Ab_-".repeat(11));
    let credential = format!("{}.{secret}", "Cl1d".repeat(5));
    let env = vec![
        ("LOREBAY_RUN_CREDENTIAL".to_owned(), credential),
        ("LOREBAY_SERVER".to_owned(), fake.url.clone()),
    ];

    for command in [
        &["login", "--server", &fake.url, "--json"][..],
        &["logout", "--json"],
        &["logout", "--device", "Laptop", "--json"],
        &["agent", "add-run", RUN_AGENT, "--json"],
    ] {
        let refused = run_shell(&fake.home, &env, command).await;
        assert_json_error(&refused, 1, "caller.person_only");
        assert_no_secret(&refused, &secret);
    }
}

fn base64_url_nopad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

#[tokio::test]
async fn ended_run_exits_three_without_another_sign_in() {
    let fake = FakeServer::start().await;
    let secret = format!("{}Ab1", "Ab_-".repeat(11));
    let credential = format!("{}.{secret}", "Cl1d".repeat(5));
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        400,
        json!({"error": "invalid_grant", "error_description": "Sign-in ended."}),
    )
    .await;
    let env = vec![
        ("LOREBAY_RUN_CREDENTIAL".to_owned(), credential),
        ("LOREBAY_SERVER".to_owned(), fake.url.clone()),
    ];

    let refused = run_shell(&fake.home, &env, &["status", "--json"]).await;

    let error = assert_json_error(&refused, 3, "cli.login_required");
    assert_eq!(error["detail"], ENDED);
    assert_no_secret(&refused, &secret);
}

async fn status_without_client(fake: &FakeServer, credential: &str, address: &str) -> Output {
    let mut command = fake.cli(&["status", "--json"]);
    command.env("LOREBAY_RUN_CREDENTIAL", credential);
    command.env("LOREBAY_SERVER", address);
    command.env("SSL_CERT_FILE", "missing.pem");
    timeout(WAIT, command.output()).await.unwrap().unwrap()
}

#[tokio::test]
async fn run_refuses_secret_as_server_address_before_any_client() {
    let fake = FakeServer::start().await;
    let secret = format!("{}Ab1", "Ab_-".repeat(10));
    let credential = format!("{}.{secret}", "Cl1d".repeat(5));
    let token = format!("eyJhbGci.eyJzdWIi.{secret}{secret}");
    let mut addresses = vec![
        format!("https://vendor.example/client.json.{secret}"),
        "lorebay..example.com".to_owned(),
    ];
    for value in [&credential, &secret, &token] {
        let fronts = [
            "",
            "https://",
            "/",
            "//",
            "https:/",
            "lorebay.example.com/",
            "https://lorebay.example.com/api/",
        ];
        addresses.extend(fronts.map(|front| format!("{front}{value}")));
        addresses.push(format!("{value}/api"));
    }

    for address in addresses {
        let refused = status_without_client(&fake, &credential, &address).await;

        let error = assert_json_error(&refused, 2, "cli.usage");
        let detail = error["detail"].as_str().unwrap();
        assert!(detail.starts_with("LOREBAY_SERVER "), "{address}: {error}");
        assert_no_secret(&refused, &secret);
    }
}

#[tokio::test]
async fn add_run_asks_for_space_and_prints_code_once() {
    let fake = FakeServer::start().await;
    mount_add_run(&fake).await;

    let (child, mut term) = at_terminal(fake.cli(&["agent", "add-run", RUN_AGENT]));
    term.write_all(b"Dev\n").unwrap();
    let added = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();

    assert_success(&added);
    assert!(String::from_utf8_lossy(&added.stderr).contains("For which space?"));
    let text = String::from_utf8(added.stdout).unwrap();
    assert_eq!(text.matches("Code: ").count(), 1, "{text}");
    assert!(text.contains("Use this code once, with the plugin's unattended-run command in Claude Code on your computer."));
    assert!(text.contains("claude plugin install lorebay --marketplace "));
    let listed = fake.run(&["agent", "sign-ins", RUN_AGENT, "--json"]).await;
    let run = list_items(&listed)
        .into_iter()
        .find(|item| item["kind"] == "unattended_run")
        .unwrap();
    assert_eq!(run["space"]["name"], "Dev");
    assert!(
        String::from_utf8_lossy(&fake.run(&["agent", "sign-ins", RUN_AGENT]).await.stdout)
            .contains("\tunattended run\tDev\t")
    );
    let shown =
        String::from_utf8_lossy(&fake.run(&["agent", "show", RUN_AGENT]).await.stdout).into_owned();
    assert!(
        shown.contains("Tool: unattended run")
            && shown.contains("\nSpace: Dev\n")
            && shown.contains("\nPosting: false\n"),
        "{shown}"
    );
}

async fn mount_add_run(fake: &FakeServer) {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, ResponseTemplate};
    let agent_id = Uuid::now_v7().to_string();
    let dev_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let encoded = "Claude%20Code";
    for agent_ref in [agent_id.as_str(), encoded] {
        fake.mount_json("GET", &format!("{ns_path}/agents/{agent_ref}"), 200, json!({
            "id": agent_id, "name": RUN_AGENT, "state": "connected",
            "spaces": [{"id": Uuid::now_v7(), "slug": "ops", "name": "Ops"}, {"id": dev_id, "slug": "dev", "name": "Dev"}],
            "sign_ins": [{"kind": "unattended_run", "tool": "unattended run", "space": {"name": "Dev"}, "posts": false}],
        })).await;
        fake.mount_json("GET", &format!("{ns_path}/agents/{agent_ref}/sign-ins"), 200, json!({"items": [{"id": Uuid::now_v7(), "kind": "unattended_run", "tool": "unattended run", "space": {"name": "Dev"}}], "next_cursor": null})).await;
    }
    let runs_path = format!("{ns_path}/agents/{encoded}/runs");
    Mock::given(method("POST")).and(path(&runs_path)).and(body_json(json!({})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({"code": "validation.failed", "status": 422, "exit_code": 2, "detail": "Choose a space.", "errors": [{"field": "space", "detail": "For which space?"}]})))
        .mount(&fake.server).await;
    Mock::given(method("POST")).and(path(&runs_path)).and(body_json(json!({"space": dev_id})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"outcome": "done", "code": "run-code-123", "marketplace": "https://example.test/marketplace", "expires_at": "2027-01-01T00:00:00Z", "sign_in": {"id": Uuid::now_v7(), "client_id": "run-client"}})))
        .mount(&fake.server).await;
}
