use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Output;
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::agent_shell::{find_agent_id, run_shell};
use crate::helpers::{
    Server, WAIT, assert_json_error, assert_success, at_terminal, body, create, create_entry,
    create_task, list_items, show_entry,
};
use crate::network::{Proxy, REFUSE_NAMESPACE_READ};

const RUN_AGENT: &str = "Claude Code";
const RUN_CODE_GRANT: &str = "urn:lorebay:params:oauth:grant-type:run-code";
const ENDED: &str = "The run's sign-in in LOREBAY_RUN_CREDENTIAL has ended. A person adds a new one with lorebay agent add-run.";

/// A browser session is fresh for a while, so it adds a run without a second step.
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
    sign_in: String,
}

/// A run of an agent that works in `spaces`, set up as the plugin and its CI would.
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
    // A shell variable that names no connection fails every command that reads it.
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
        sign_in: added["sign_in"]["id"].as_str().unwrap().to_owned(),
    }
}

fn assert_no_secret(output: &Output, secret: &str) {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(
            !text.to_lowercase().contains(&secret.to_lowercase()),
            "{text}"
        );
        // Every access token is a JWT.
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
async fn status_names_run_agent_ahead_of_agent_shell_and_saved_sign_in() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(&server, &server.url, &["Ops"], json!({})).await;

    let status = run_shell(&server, &run.env, &["status"]).await;
    assert_success(&status);
    assert_no_secret(&status, &run.secret);
    let expected = format!(
        "{} · self-hosted · extensions: none\nSigned in as {RUN_AGENT} for {} in Team · unattended run\n",
        server.url.trim_start_matches("http://"),
        server.username
    );
    assert_eq!(String::from_utf8_lossy(&status.stdout), expected);
    let status = run_shell(&server, &run.env, &["status", "--json"]).await;
    assert_eq!(body(&status)["sign_in"]["kind"], "unattended_run");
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
    let proposed = run_shell(&server, &run.env, &args).await;

    assert_success(&proposed);
    assert_no_secret(&proposed, &run.secret);
    assert_not_saved(&server.home(), &run.secret);
    assert_not_saved(&server.directory.path().join("home"), &run.secret);
    let listed = server
        .run(&["request", "list", "--space", "dev", "--json"])
        .await;
    assert_eq!(list_items(&listed)[0]["asker"]["name"], RUN_AGENT);
}

#[tokio::test]
async fn run_takes_its_own_space_for_record_named_by_key() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(
        &server,
        &server.url,
        &["Ops", "Dev"],
        json!({"space":"dev"}),
    )
    .await;
    let scout = server.agent("Scout").await;
    for space in ["ops", "dev"] {
        create_task(&server, space, &scout, space).await;
    }

    let shown = run_shell(&server, &run.env, &["task", "show", "T-1", "--json"]).await;

    assert_success(&shown);
    assert_eq!(body(&shown)["title"], "dev");
}

#[tokio::test]
async fn person_only_commands_are_refused_for_run() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(&server, &server.url, &["Ops"], json!({})).await;

    for command in [
        &["login", "--server", &server.url, "--json"][..],
        &["logout", "--json"],
        &["logout", "--device", "Laptop", "--json"],
        &["agent", "add-run", RUN_AGENT, "--json"],
    ] {
        let refused = run_shell(&server, &run.env, command).await;
        assert_json_error(&refused, 1, "caller.person_only");
        assert_no_secret(&refused, &run.secret);
    }
}

#[tokio::test]
async fn ended_run_exits_three_without_another_sign_in() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(&server, &server.url, &["Ops"], json!({})).await;
    let disconnected = server
        .run(&["agent", "disconnect-sign-in", &run.sign_in, "--yes"])
        .await;
    assert_success(&disconnected);

    let refused = run_shell(&server, &run.env, &["status", "--json"]).await;

    let error = assert_json_error(&refused, 3, "cli.login_required");
    assert_eq!(error["detail"], ENDED);
    assert_no_secret(&refused, &run.secret);
}

#[tokio::test]
async fn second_refusal_ends_run_after_one_new_access_token() {
    let proxy = Proxy::configured(settings()).await;
    proxy.login().await;
    let run = run_of(&proxy.server, &proxy.url, &["Ops"], json!({})).await;
    proxy.refreshes.store(0, Ordering::SeqCst);
    proxy.fault.store(REFUSE_NAMESPACE_READ, Ordering::SeqCst);

    let refused = run_shell(&proxy.server, &run.env, &["status", "--json"]).await;

    let error = assert_json_error(&refused, 3, "cli.login_required");
    assert_eq!(error["detail"], ENDED);
    // The sign-in at the start, then one more.
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 2);
    assert_no_secret(&refused, &run.secret);
}

#[tokio::test]
async fn broken_run_variables_stop_command_naming_variable() {
    let server = Server::signed_in().await;
    let url = server.url.as_str();
    let secret = "s3cretRunValue";
    let good = format!("client.{secret}");
    let dot_first = format!(".{secret}");
    let trailing_line = format!("{good}\n");
    let cases = [
        ("", Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        (secret, Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        (&dot_first, Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        ("client.", Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        (&trailing_line, Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        (" . ", Some(url), 2, "LOREBAY_RUN_CREDENTIAL"),
        (&good, None, 2, "LOREBAY_SERVER"),
        (&good, Some(""), 2, "LOREBAY_SERVER"),
        (
            &good,
            Some("ftp://lorebay.example.com"),
            2,
            "LOREBAY_SERVER",
        ),
        (&good, Some("http://127.0.0.1:1"), 8, "LOREBAY_SERVER"),
    ];
    for (credential, address, exit, variable) in cases {
        let mut command = server.cli(&["status", "--json"]);
        command.env("LOREBAY_RUN_CREDENTIAL", credential);
        command.envs(address.map(|address| ("LOREBAY_SERVER", address)));
        let refused = timeout(WAIT, command.output()).await.unwrap().unwrap();

        let code = if exit == 2 {
            "cli.usage"
        } else {
            "cli.connection"
        };
        let error = assert_json_error(&refused, exit, code);
        assert!(
            error["detail"].as_str().unwrap().contains(variable),
            "{error}"
        );
        assert_no_secret(&refused, secret);
    }
}

/// Every HTTP client reads `SSL_CERT_FILE` first, so a command that builds one exits 8, not 2.
async fn status_without_client(server: &Server, credential: &str, address: &str) -> Output {
    let mut command = server.cli(&["status", "--json"]);
    command.env("LOREBAY_RUN_CREDENTIAL", credential);
    command.env("LOREBAY_SERVER", address);
    command.env("SSL_CERT_FILE", "missing.pem");
    timeout(WAIT, command.output()).await.unwrap().unwrap()
}

#[tokio::test]
async fn run_refuses_secret_as_server_address_before_any_client() {
    let server = Server::signed_in().await;
    // The shortest length refused, in the characters of a code or a credential's secret.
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
        let refused = status_without_client(&server, &credential, &address).await;

        let error = assert_json_error(&refused, 2, "cli.usage");
        let detail = error["detail"].as_str().unwrap();
        assert!(detail.starts_with("LOREBAY_SERVER "), "{address}: {error}");
        assert_no_secret(&refused, &secret);
    }
}

#[tokio::test]
async fn run_takes_server_address_as_person_writes_it() {
    let server = Server::signed_in().await;
    let label = "a".repeat(42);
    let long_name = format!("{label}:8443");
    let long_path = format!("https://lorebay.example.com/{label}/");

    for address in [
        "lorebay.example.com",
        "https://lorebay.example.com/api/",
        "lorebay:8443",
        "lorebay.example.com.",
        "lorebay_server:8443",
        "lorebay.k8s",
        "lorebay.prod-1",
        &long_name,
        "https://lorebay.example.com/acme/team/tasks/01944200-1234-7abc-8def-0123456789ab",
        "https://lorebay.example.com/acme/%E5%9B%A2%E9%98%9F%E5%8D%8F%E4%BD%9C%E7%A9%BA%E9%97%B4",
        &long_path,
        "http://localhost:1",
        "http://[::1]:1",
        "https://10.0.0.7",
        "127.1",
        "lorebay.xn--p1ai",
    ] {
        let passed = status_without_client(&server, "client.secret", address).await;

        let error = assert_json_error(&passed, 8, "cli.connection");
        assert_eq!(
            error["detail"], "Could not read SSL_CERT_FILE.",
            "{address}"
        );
    }
}

#[tokio::test]
async fn add_run_asks_for_space_and_prints_code_once() {
    let server = Server::signed_in_with(settings()).await;
    for name in ["Ops", "Dev"] {
        create(&server, name).await;
    }
    server.agent(RUN_AGENT).await;
    let (opener, _) = server.browser_opener();
    let mut command = server.cli(&["agent", "add-run", RUN_AGENT]);
    command.env("BROWSER", opener);
    let (child, mut terminal) = at_terminal(command);
    terminal.write_all(b"Dev\n").unwrap();

    let action = format!("adding an unattended run to {RUN_AGENT}");
    let added = timeout(WAIT, server.finish_confirming(child, &[&action]))
        .await
        .unwrap();

    assert_success(&added);
    assert!(String::from_utf8_lossy(&added.stderr).contains("For which space?"));
    let text = String::from_utf8(added.stdout).unwrap();
    assert_eq!(text.matches("Code: ").count(), 1, "{text}");
    assert!(text.contains(
        "Use this code once, with the plugin's unattended-run command in Claude Code on your computer."
    ));
    assert!(text.contains("claude plugin install lorebay --marketplace "));
    let listed = server
        .run(&["agent", "sign-ins", RUN_AGENT, "--json"])
        .await;
    let run = list_items(&listed)
        .into_iter()
        .find(|item| item["kind"] == "unattended_run")
        .unwrap();
    assert_eq!(run["space"]["name"], "Dev");
    let listed = server.run(&["agent", "sign-ins", RUN_AGENT]).await;
    assert!(String::from_utf8_lossy(&listed.stdout).contains("\tunattended run\tDev\t"));
    let shown = server.run(&["agent", "show", RUN_AGENT]).await;
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(shown.contains("Tool: unattended run"), "{shown}");
    assert!(shown.contains("\nSpace: Dev\n"), "{shown}");
    assert!(shown.contains("\nPosting: false\n"), "{shown}");
}

#[tokio::test]
async fn knowledge_erase_agent_exits_waiting_without_erasing_entry() {
    let server = Server::signed_in_with(settings()).await;
    let run = run_of(&server, &server.url, &["Ops"], json!({})).await;
    let entry = create_entry(&server, "ops", "Discounts", "Summary", "Pricing").await;
    let result = run_shell(
        &server,
        &run.env,
        &[
            "knowledge",
            "erase",
            entry["key"].as_str().unwrap(),
            "--space",
            "ops",
            "--name",
            "Discounts",
            "--yes",
            "--json",
        ],
    )
    .await;
    assert_eq!(
        result.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(body(&result)["outcome"], "waiting");
    assert_eq!(
        show_entry(&server, "ops", entry["key"].as_str().unwrap()).await["content"],
        "Pricing"
    );
}
