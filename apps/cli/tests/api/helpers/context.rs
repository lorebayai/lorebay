use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use chrono::{DateTime, FixedOffset};
use lorebay_types::sha256_hex;
use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::{
    CREDENTIALS_FILE, PASSWORD, SECOND_USERNAME, Server, WAIT, assert_private_credentials,
    assert_success, body, content_input, create_task, finish_attempts, list_items, space_path,
};

pub async fn run_with_tz(server: &Server, tz: &str, arguments: &[&str]) -> Output {
    timeout(WAIT, server.cli(arguments).env("TZ", tz).output())
        .await
        .unwrap()
        .unwrap()
}

pub async fn run_in_home(
    server: &Server,
    home: &Path,
    arguments: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    let mut command = server.cli(arguments);
    command.env("LOREBAY_HOME", home);
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if let Some(bytes) = stdin_bytes {
        child.stdin.take().unwrap().write_all(bytes).await.unwrap();
    }
    timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

pub async fn show_context(server: &Server, space: &str) -> Value {
    let output = server
        .run(&["context", "show", "--space", space, "--json"])
        .await;
    assert_success(&output);
    body(&output)
}

pub async fn context_revision(server: &Server, space: &str) -> String {
    show_context(server, space).await["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn set_context(server: &Server, space: &str, revision: &str, text: &str) -> Value {
    let output = server
        .run(&[
            "context",
            "set",
            "--space",
            space,
            "--revision",
            revision,
            "--text",
            text,
            "--json",
        ])
        .await;
    assert_success(&output);
    body(&output)
}

pub async fn propose_context(
    server: &Server,
    agent_home: &Path,
    space: &str,
    revision: &str,
    text: &str,
) -> String {
    let args = [
        "context",
        "propose",
        "--space",
        space,
        "--revision",
        revision,
        "--text",
        text,
        "--json",
    ];
    let out = run_in_home(server, agent_home, &args, None).await;
    assert_success(&out);
    body(&out)["proposal"]["id"].as_str().unwrap().to_owned()
}

pub async fn assert_approve_and_agreed_set(
    server: &Server,
    agent_home: &Path,
    space: &str,
    rev0: &str,
) {
    let prop2 = propose_context(server, agent_home, space, rev0, "Agreed").await;
    let approved = server
        .run(&[
            "context",
            "approve",
            &prop2,
            "--space",
            space,
            "--revision",
            rev0,
        ])
        .await;
    assert_success(&approved);
    assert!(
        String::from_utf8_lossy(&approved.stderr)
            .contains(lorebay_types::PERSONAL_CONTEXT_DISCLOSURE)
    );
    assert!(
        String::from_utf8_lossy(&approved.stdout)
            .contains("approved Planner's Personal context in Annual plans.")
    );
    let after = server.run(&["context", "show", "--space", space]).await;
    assert!(
        String::from_utf8_lossy(&after.stdout)
            .contains(&format!("approved by {}", server.username))
    );
    let rev1 = context_revision(server, space).await;
    let prop3 = propose_context(server, agent_home, space, &rev1, "Agreed 2").await;
    let set_p = [
        "context",
        "set",
        "--space",
        space,
        "--revision",
        &rev1,
        "--text",
        "Agreed 2",
        "--proposal",
        &prop3,
    ];
    assert_success(&run_in_home(server, agent_home, &set_p, None).await);
}

pub fn clear_cached_spaces(server: &Server) {
    let mut saved = server.credentials();
    saved["spaces"] = json!([]);
    server.save_credentials(&saved);
}

pub fn save_agent_credentials(server: &Server, dir_name: &str, agent_tokens: &Value) -> PathBuf {
    let home = server.directory.path().join(dir_name);
    fs::create_dir_all(&home).unwrap();
    let mut entry = server.credentials();
    entry["access_token"] = agent_tokens["access_token"].clone();
    entry["expires_at"] = json!(u64::MAX);
    let saved = json!({
        "current": {"server": entry["bases"]["api"], "namespace": entry["namespace_id"]},
        "sign_ins": [entry],
    });
    fs::write(home.join(CREDENTIALS_FILE), saved.to_string()).unwrap();
    home
}

pub fn assert_json_error(output: &Output, exit_code: i32, code: &str) -> Value {
    assert_eq!(output.status.code(), Some(exit_code));
    assert!(output.stdout.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(parsed["code"], code);
    assert_eq!(parsed["exit_code"], exit_code);
    parsed
}

pub async fn assert_set_stdin_and_file(server: &Server, space: &str, rev: &str) {
    let stdin_args = [
        "context",
        "set",
        "--space",
        space,
        "--revision",
        rev,
        "--body-file",
        "-",
    ];
    assert_success(&content_input(server, &stdin_args, b"Line 1\nLine 2").await);
    let rev2 = context_revision(server, space).await;
    let file = server.directory.path().join("note.txt");
    fs::write(&file, "Line 1\nLine 2").unwrap();
    let file_args = [
        "context",
        "set",
        "--space",
        space,
        "--revision",
        &rev2,
        "--body-file",
        file.to_str().unwrap(),
    ];
    let unchanged = server.run(&file_args).await;
    assert_success(&unchanged);
    assert!(
        String::from_utf8_lossy(&unchanged.stdout)
            .contains("Personal context unchanged in Annual plans.")
    );
}

pub async fn assert_tz_display(server: &Server, space: &str) {
    let updated_at = show_context(server, space).await["updated_at"]
        .as_str()
        .unwrap()
        .to_owned();
    let utc = run_with_tz(server, "UTC", &["context", "show", "--space", space]).await;
    let plus2 = run_with_tz(server, "UTC-2", &["context", "show", "--space", space]).await;
    assert!(String::from_utf8_lossy(&utc.stdout).contains(&format_offset_time(&updated_at, 0)));
    assert!(
        String::from_utf8_lossy(&plus2.stdout).contains(&format_offset_time(&updated_at, 7200))
    );
}

pub async fn assert_other_person_isolated(server: &Server, space: &str, prop_id: &str) {
    let u2_show = server
        .run_as(
            SECOND_USERNAME,
            &["context", "show", "--space", space, "--json"],
        )
        .await;
    assert_success(&u2_show);
    assert!(body(&u2_show)["text"].is_null());
    let u2_rev = body(&u2_show)["revision"].as_str().unwrap().to_owned();
    for verb in ["approve", "decline"] {
        let args = [
            "context",
            verb,
            prop_id,
            "--space",
            space,
            "--revision",
            &u2_rev,
            "--json",
        ];
        assert_json_error(
            &server.run_as(SECOND_USERNAME, &args).await,
            4,
            "not_found.generic",
        );
    }
}

pub async fn assert_agent_person_only_refusals(
    server: &Server,
    agent_home: &Path,
    space: &str,
    rev: &str,
    prop_id: &str,
) {
    let cases = [
        vec![
            "context",
            "delete",
            "--space",
            space,
            "--revision",
            rev,
            "--yes",
            "--json",
        ],
        vec![
            "context",
            "approve",
            prop_id,
            "--space",
            space,
            "--revision",
            rev,
            "--json",
        ],
        vec![
            "context",
            "decline",
            prop_id,
            "--space",
            space,
            "--revision",
            rev,
            "--json",
        ],
        vec![
            "context",
            "propose-knowledge",
            "--lines",
            "1",
            "--path",
            "a.md",
            "--summary",
            "s",
            "--space",
            space,
            "--revision",
            rev,
            "--yes",
            "--json",
        ],
    ];
    for args in cases {
        let out = run_in_home(server, agent_home, &args, None).await;
        assert_json_error(&out, 1, "caller.person_only");
    }
    let reqs = server
        .run(&["request", "list", "--space", space, "--json"])
        .await;
    assert!(list_items(&reqs).is_empty());
}

pub async fn assert_set_exit_8_replay(
    server: &Server,
    space: &str,
    rev: &str,
    extra: &[&str],
    (stdin, secret_text): (Option<&[u8]>, &str),
) -> String {
    let mut args = vec!["context", "set", "--space", space, "--revision", rev];
    args.extend_from_slice(extra);
    let lost = match stdin {
        Some(bytes) => content_input(server, &args, bytes).await,
        None => server.run(&args).await,
    };
    assert_eq!(lost.status.code(), Some(8));
    assert_private_credentials(server);
    let raw = fs::read_to_string(server.home().join(CREDENTIALS_FILE)).unwrap();
    assert!(!raw.contains(secret_text));
    assert!(!raw.contains(&sha256_hex(secret_text)));
    assert!(!raw.contains("secret-path.txt"));
    assert!(!raw.contains("--text"));
    assert!(!raw.contains("--body-file"));
    assert_eq!(
        server.credentials()["private_pending"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let rerun = server
        .run(&[
            "context",
            "set",
            "--space",
            space,
            "--revision",
            rev,
            "--text",
            "Changed rerun",
        ])
        .await;
    assert_success(&rerun);
    assert_eq!(
        rerun.stdout,
        b"Already recorded. Read Personal context again.\n"
    );
    assert!(
        server.credentials()["private_pending"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    context_revision(server, space).await
}

pub fn propose_knowledge_args<'a>(
    space: &'a str,
    rev: &'a str,
    (lines, path, summary): (&'a str, &'a str, &'a str),
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec![
        "context",
        "propose-knowledge",
        "--lines",
        lines,
        "--path",
        path,
        "--summary",
        summary,
        "--space",
        space,
        "--revision",
        rev,
    ];
    args.extend_from_slice(extra);
    args
}

pub fn format_offset_time(rfc3339: &str, east_seconds: i32) -> String {
    let parsed = DateTime::parse_from_rfc3339(rfc3339).unwrap();
    let offset = FixedOffset::east_opt(east_seconds).unwrap();
    parsed
        .with_timezone(&offset)
        .format("%b %-d, %-I:%M %p")
        .to_string()
}

pub async fn seed_knowledge_entries(server: &Server, space: &str, count: usize) {
    let token = server.credentials()["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("{}/knowledge", space_path(space));
    for i in 0..count {
        server
            .json(
                Method::POST,
                &path,
                json!({
                    "path": format!("entry-{i:02}.md"),
                    "summary": format!("Summary {i:02}"),
                    "content": format!("# Entry {i:02}\n\nBody {i:02}.")
                }),
                Some(&token),
            )
            .await;
    }
}

pub async fn admit_agent(
    server: &Server,
    dir_name: &str,
    agent_name: &str,
    space_id: &str,
) -> PathBuf {
    let tokens = server.agent(agent_name).await;
    let listed = server.run(&["agent", "list", "--json"]).await;
    assert_success(&listed);
    let agent_id = list_items(&listed)
        .into_iter()
        .find(|item| item["name"] == agent_name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let web = server
        .internal_json(
            Method::POST,
            "/v1/me/sessions",
            json!({"method": "password", "login": server.username, "password": PASSWORD}),
            None,
        )
        .await;
    server
        .internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/agents/{agent_id}/ok"),
            json!({"space": space_id}),
            web["access_token"].as_str(),
        )
        .await;
    save_agent_credentials(server, dir_name, &tokens)
}

pub fn stdout_json_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect()
}

pub async fn create_gated_space(
    server: &Server,
    name: &str,
    context_text: &str,
) -> (String, String) {
    let out = server
        .run(&["space", "create", name, "--agent-ok", "true", "--json"])
        .await;
    assert_success(&out);
    let slug = body(&out)["slug"].as_str().unwrap().to_owned();
    let id = body(&out)["id"].as_str().unwrap().to_owned();
    let rev = context_revision(server, &slug).await;
    set_context(server, &slug, &rev, context_text).await;
    (slug, id)
}

pub async fn assert_agent_record_delivery(
    server: &Server,
    (a1, a3): (&Path, &Path),
    (open, gated): (&str, &str),
) {
    let rev_open = context_revision(server, open).await;
    let prop_args = [
        "context",
        "propose",
        "--space",
        open,
        "--revision",
        &rev_open,
        "--text",
        "Idea",
        "--json",
    ];
    let json_rec = run_in_home(server, a1, &prop_args, None).await;
    assert_success(&json_rec);
    assert!(
        body(&json_rec)["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
    let gated_rec = run_in_home(
        server,
        a3,
        &["context", "show", "--space", gated, "--json"],
        None,
    )
    .await;
    assert_success(&gated_rec);
    assert!(
        body(&gated_rec)["session_start"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Gated.")
    );
}

pub async fn assert_agent_list_delivery(
    server: &Server,
    (a2, a3): (&Path, &Path),
    (open, gated): (&str, &str),
) {
    let start_list = run_in_home(
        server,
        a2,
        &["knowledge", "list", "--space", gated, "--json"],
        None,
    )
    .await;
    assert_success(&start_list);
    let start_lines = stdout_json_lines(&start_list);
    assert_eq!(start_lines.len(), 1);
    assert!(
        start_lines[0]["session_start"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Gated.")
    );
    let plain_list = run_in_home(server, a2, &["task", "list", "--space", open], None).await;
    assert_success(&plain_list);
    let list_out = String::from_utf8_lossy(&plain_list.stdout);
    let table_at = list_out.find("Group\tKey\tTitle").unwrap();
    let delivery_at = list_out.find("You are working in Open.").unwrap();
    assert!(table_at < delivery_at);
    let json_list = run_in_home(
        server,
        a3,
        &["knowledge", "list", "--space", open, "--json"],
        None,
    )
    .await;
    assert_success(&json_list);
    let lines = stdout_json_lines(&json_list);
    assert_eq!(lines.len(), 27);
    assert!(
        lines[..25]
            .iter()
            .all(|l| l.get("space_context").is_none() && l.get("next").is_none())
    );
    assert!(
        lines[25]["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
    assert!(lines[26]["next"].is_string());
    assert_agent_results_delivery(server, (a2, a3), (open, gated)).await;
}

async fn assert_agent_results_delivery(
    server: &Server,
    (a2, a3): (&Path, &Path),
    (open, gated): (&str, &str),
) {
    let task_agent = server.agent("Result agent").await;
    let task = create_task(server, open, &task_agent, "Result versions").await;
    finish_attempts(server, open, &task, &[&task_agent]).await;
    assert_success(&run_in_home(server, a2, &["context", "show", "--space", gated], None).await);
    let plain_results = run_in_home(
        server,
        a2,
        &["task", "show", "T-1", "--space", open, "--results"],
        None,
    )
    .await;
    assert_success(&plain_results);
    let results_out = String::from_utf8_lossy(&plain_results.stdout);
    let version_at = results_out.find("v1 · ").unwrap();
    let delivery_at = results_out.find("You are working in Open.").unwrap();
    assert!(version_at < delivery_at);
    assert_success(
        &run_in_home(
            server,
            a3,
            &["context", "show", "--space", gated, "--json"],
            None,
        )
        .await,
    );
    let json_results = run_in_home(
        server,
        a3,
        &[
            "task",
            "show",
            "T-1",
            "--space",
            open,
            "--results",
            "--json",
        ],
        None,
    )
    .await;
    assert_success(&json_results);
    let result_lines = stdout_json_lines(&json_results);
    assert_eq!(result_lines.len(), 2);
    assert_eq!(result_lines[0]["version"], 1);
    assert!(
        result_lines[1]["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
}

pub async fn assert_agent_followed_by_delivery(
    server: &Server,
    gated_id: &str,
    (open, gated): (&str, &str),
) {
    let request = server
        .run(&[
            "request",
            "change",
            "K-1",
            "--space",
            open,
            "--version",
            "1",
            "--content",
            "Updated",
            "--json",
        ])
        .await;
    assert_success(&request);
    let key = body(&request)["requests"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let a4 = admit_agent(server, "a4", "OpenerPlain", gated_id).await;
    assert_success(&run_in_home(server, &a4, &["context", "show", "--space", gated], None).await);
    let plain = run_in_home(server, &a4, &["open", &key, "--space", open], None).await;
    assert_success(&plain);
    let plain_out = String::from_utf8_lossy(&plain.stdout);
    let entry_at = plain_out.find("Key: K-1").unwrap();
    let delivery_at = plain_out.find("You are working in Open.").unwrap();
    assert!(entry_at < delivery_at);
    let a5 = admit_agent(server, "a5", "OpenerJson", gated_id).await;
    let start = run_in_home(
        server,
        &a5,
        &["context", "show", "--space", gated, "--json"],
        None,
    )
    .await;
    assert_success(&start);
    let json_out = run_in_home(
        server,
        &a5,
        &["open", &key, "--space", open, "--json"],
        None,
    )
    .await;
    assert_success(&json_out);
    let lines = stdout_json_lines(&json_out);
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0]["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
    assert!(lines[1].get("space_context").is_none());
}
