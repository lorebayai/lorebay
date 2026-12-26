use std::process::Output;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::{
    PostgresDatabase, Server, assert_success, body, create, human_time, mcp_path_for, output_args,
    space_path, token_tenant_id,
};

pub const AGENT_FILE_BYTES: &str = "Scenario file\n";

pub async fn task_context() -> (Server, String, Value) {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let agent = server.agent("Task agent").await;
    (server, space, agent)
}

pub async fn create_task(server: &Server, space: &str, agent: &Value, title: &str) -> Value {
    server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(space)),
            json!({"title": title}),
            agent["access_token"].as_str(),
        )
        .await
        .clone()
}

pub async fn finish_attempts(server: &Server, space: &str, task: &Value, agents: &[&Value]) {
    let path = format!(
        "{}/tasks/{}",
        space_path(space),
        task["task_id"].as_str().unwrap()
    );
    for (i, agent) in agents.iter().enumerate() {
        if i > 0 {
            server.json(Method::POST, &format!("{path}/return"),
                json!({"version":i,"reason":format!("Attempt {i} needs work"),"review_revision":0}),
                server.credentials()["access_token"].as_str()).await;
            let claimed = server
                .json(
                    Method::POST,
                    &format!("{path}/claim"),
                    json!({}),
                    agent["access_token"].as_str(),
                )
                .await;
            assert_eq!(claimed["attempt"], i + 1);
        }
        let finished = server
            .json(
                Method::POST,
                &format!("{path}/finish"),
                json!({"state":"done","review":true,"result":{
                "headline":format!("Attempt {}", i + 1),"next":format!("Step {}", i + 1)}}),
                agent["access_token"].as_str(),
            )
            .await;
        assert_eq!(finished["outcome"], "done");
    }
}

pub async fn result_page(server: &Server, space: &str, key: &str) -> Value {
    server
        .json(
            Method::GET,
            &format!("{}/tasks/{key}?include_results=true", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await["results"]
        .clone()
}

pub async fn append_checkpoint(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    checkpoint: &Value,
) -> String {
    let id = task["task_id"].as_str().unwrap();
    server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/checkpoints", space_path(space)),
            checkpoint.clone(),
            agent["access_token"].as_str(),
        )
        .await["checkpoint"]["at"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn task_pages(server: &Server, command: &[&str], mode: &str) -> (Output, Output) {
    let first = server.run(&output_args(mode, command)).await;
    super::assert_success(&first);
    let hint = if mode == "json" {
        assert!(first.stderr.is_empty());
        super::next_command(&first).unwrap()
    } else {
        String::from_utf8(first.stderr.clone())
            .unwrap()
            .trim()
            .strip_prefix("Next page: ")
            .unwrap()
            .to_owned()
    };
    assert!(hint.contains(" --after "));
    assert_eq!(hint.ends_with(" --json"), mode == "json");
    assert!(hint.contains("--space 'team/"));
    let last = super::run_list_hint(server, &hint).await;
    super::assert_success(&last);
    assert!(last.stderr.is_empty());
    assert!(super::next_command(&last).is_none());
    (first, last)
}

pub fn assert_task_error(output: &Output, mode: &str, code: &str) {
    let exit = if code == "validation.failed" { 2 } else { 4 };
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["exit_code"], exit);
        assert!(
            error["detail"]
                .as_str()
                .is_some_and(|detail| !detail.is_empty())
        );
        if code == "validation.failed" {
            assert!(!error["errors"].as_array().unwrap().is_empty());
        }
    } else {
        let text = String::from_utf8_lossy(&output.stderr);
        if code == "validation.failed" {
            assert!(!text.trim().is_empty());
            assert!(!text.starts_with("Some values in this call aren't valid."));
        } else {
            assert!(text.starts_with("It doesn't exist or you don't have access."));
        }
    }
}

pub async fn assert_task_opened(server: &Server, space: &str, expected: &Value, human: &[u8]) {
    let base = format!("{}/team/{space}/tasks", server.url);
    let address = format!("{base}/T-1");
    let live = format!("{address}/live?at=1");
    let task_id = expected["task_id"].as_str().unwrap();
    let by_id = format!("{base}/{task_id}");
    let live_by_id = format!("{by_id}/live?at=1");
    let schemeless = address.trim_start_matches("http://").to_owned();
    let lowercase = format!("{base}/t-1");
    let reference = format!("team/{space}#T-1");
    for arguments in [
        vec!["open", &address],
        vec!["open", &live],
        vec!["open", &by_id],
        vec!["open", &live_by_id],
        vec!["open", &schemeless],
        vec!["open", &lowercase],
        vec!["open", "#T-1", "--space", space],
        vec!["open", &reference],
    ] {
        let read = server.run(&output_args("json", &arguments)).await;
        assert_success(&read);
        assert_eq!(body(&read), *expected);
    }
    let opened = server.run(&["open", &address]).await;
    assert_success(&opened);
    assert!(opened.stderr.is_empty());
    assert_eq!(opened.stdout, human);
    assert_file_opened(server, space, &expected["files"][0]).await;
}

pub async fn assert_unknown_links(server: &Server, space: &str, mode: &str) {
    for link in [
        format!("{}/team/{space}/tasks/T-99", server.url),
        format!("{}/t/9kd3mx2q", server.url),
        format!("{}/team/{space}/unknown", server.url),
    ] {
        let output = server.run(&output_args(mode, &["open", &link])).await;
        if mode == "json" {
            assert_task_error(&output, mode, "not_found.generic");
        } else {
            let json = server.run(&["open", &link, "--json"]).await;
            assert_task_error(&json, "json", "not_found.generic");
            assert_eq!(output.status.code(), Some(4));
            assert!(output.stdout.is_empty());
            let problem: Value = serde_json::from_slice(&json.stderr).unwrap();
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                format!("{}\n", problem["detail"].as_str().unwrap())
            );
        }
    }
}

pub async fn read_task(server: &Server, space: &str, key: &str) -> Value {
    server
        .json(
            Method::GET,
            &format!("{}/tasks/{key}", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await
        .clone()
}

pub async fn task_with_agent_files(
    server: &Server,
    space: &str,
    agent: &Value,
    title: &str,
    result: &str,
) -> Value {
    let (headline, next) = result.split_once('\n').unwrap_or((result, ""));
    let result_payload = if next.is_empty() {
        json!({"result": {"headline": headline}})
    } else {
        json!({"result": {"headline": headline, "next": next}})
    };
    let task = create_task(server, space, agent, title).await;
    let id = task["task_id"].as_str().unwrap();
    server
        .json(
            Method::PATCH,
            &format!("{}/tasks/{id}", space_path(space)),
            result_payload,
            agent["access_token"].as_str(),
        )
        .await;
    let first = upload_task_agent_file(server, space, &task, agent, "report.txt").await;
    let second = upload_task_agent_file(server, space, &task, agent, "chart.csv").await;
    register_task_agent_file(server, space, &task, agent, "pending.txt").await;
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    assert_eq!(read["files"], json!([first, second]));
    assert_eq!(read["result"]["headline"], headline.replace('\u{202e}', ""));
    let deliverables = read["result"]["deliverables"].as_array().unwrap();
    assert_eq!(deliverables.len(), 2);
    assert_eq!(deliverables[0]["key"], first["key"]);
    assert_eq!(deliverables[1]["key"], second["key"]);
    assert_eq!(read["result"]["decisions"], json!([]));
    assert_eq!(read["result"]["verified"], json!([]));
    assert_eq!(read["result"]["open"], json!([]));
    let expected_next = if next.is_empty() {
        Value::Null
    } else {
        json!(next.replace('\u{202e}', ""))
    };
    assert_eq!(read["result"]["next"], expected_next);
    assert_eq!(read["result"]["confidence"], Value::Null);
    let expected_empty = if next.is_empty() {
        json!(["decisions", "verified", "open", "next", "confidence"])
    } else {
        json!(["decisions", "verified", "open", "confidence"])
    };
    assert_eq!(read["result"]["empty_sections"], expected_empty);
    read
}

pub async fn task_waiting_for_review(
    server: &Server,
    space: &str,
    agent: &Value,
    title: &str,
    result: &str,
) -> Value {
    let task = task_with_agent_files(server, space, agent, title, result).await;
    let peer = agent.clone();
    upload_task_agent_file(server, space, &task, &peer, "continued.txt").await;
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    let people = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == server.username)
        .unwrap()["id"];
    server
        .json(
            Method::POST,
            &format!("{}/requests/ask", space_path(space)),
            json!({"to":to,"question":"Review?","task_id":task["task_id"],"wait":true}),
            peer["access_token"].as_str(),
        )
        .await;
    assert_eq!(
        read["space"]["id"],
        read_task(server, space, task["key"].as_str().unwrap()).await["space"]["id"]
    );
    read_task(server, space, task["key"].as_str().unwrap()).await
}

pub async fn change_task(server: &Server, task: &Value, agent: &Value, changes: Value) {
    call_task_tool(server, task, agent, "change_task", changes).await;
}

pub async fn task_id_from_show(server: &Server, space: &str, key: &str, mode: &str) -> String {
    let output = server
        .run(&output_args(mode, &["task", "show", key, "--space", space]))
        .await;
    super::assert_success(&output);
    assert!(output.stderr.is_empty());
    if mode == "json" {
        return super::body(&output)["task_id"].as_str().unwrap().to_owned();
    }
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Task ID: "))
        .unwrap()
        .to_owned()
}

pub async fn assert_waiting_task_listed(server: &Server, space: &str) {
    let agent = server.agent("Waiting agent").await;
    let task = create_task(server, space, &agent, "Awaiting a person").await;
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    let people = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == server.username)
        .unwrap()["id"];
    server
        .json(
            Method::POST,
            &format!("{}/requests/ask", space_path(space)),
            json!({"to":to,"question":"Review?","task_id":task["task_id"],"wait":true}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(
        read["space"]["id"],
        read_task(server, space, task["key"].as_str().unwrap()).await["space"]["id"]
    );
    for filter in [vec!["--own"], vec!["--state", "waiting"]] {
        let mut args = vec!["task", "list", "--space", space, "--json"];
        args.extend(filter);
        let listed = server.run(&args).await;
        super::assert_success(&listed);
        assert_eq!(super::list_items(&listed).len(), 1);
        assert_eq!(super::list_items(&listed)[0]["state"], "waiting");
        assert_eq!(super::list_items(&listed)[0]["holder"], "Waiting agent");
        assert!(super::list_items(&listed)[0]["state_reason"].is_null());
    }
}

async fn assert_file_opened(server: &Server, space: &str, file: &Value) {
    let base = format!("{}/team/{space}/files", server.url);
    let by_key = format!("{base}/{}", file["key"].as_str().unwrap());
    let by_name = format!("{base}/T-1/{}", file["file_name"].as_str().unwrap());
    let opened_by_key = server.run(&["open", &by_key, "--json"]).await;
    assert_success(&opened_by_key);
    let record = body(&opened_by_key);
    assert_eq!(record["id"], file["id"]);
    let opened_by_name = server.run(&["open", &by_name, "--json"]).await;
    assert_success(&opened_by_name);
    assert_eq!(body(&opened_by_name), record);
    let human = server.run(&["open", &by_key]).await;
    assert_success(&human);
    let field = |name: &str| match &record[name] {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    };
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        format!(
            "Key: {}\nShort link: {}\nName: {}\nTitle: {}\nKind: {}\nSummary: {}\nSize: {}\nAgent name: {}\nVersion: 1\nState: draft\nHash: {}\nTask: T-1\nCreated at: {}\nCompleted at: {}\nVersions: v1 · draft\nText: {}\n",
            field("key"),
            field("short_link"),
            field("name"),
            field("title"),
            field("kind"),
            field("summary"),
            field("size"),
            field("agent_name"),
            field("hash"),
            human_time(&record["created_at"]),
            human_time(&record["completed_at"]),
            field("text"),
        )
    );
}

async fn call_task_tool(
    server: &Server,
    task: &Value,
    agent: &Value,
    tool: &str,
    mut arguments: Value,
) {
    arguments["task_id"] = task["task_id"].clone();
    let tenant_id = token_tenant_id(agent["access_token"].as_str().unwrap());
    let response = server
        .client
        .post(format!("{}{}", server.url, mcp_path_for(&tenant_id)))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", tool)
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion":"2026-07-28",
                    "io.modelcontextprotocol/clientInfo":{"name":"integration","version":"1"},
                    "io.modelcontextprotocol/clientCapabilities":{}
                },
                "name":tool,"arguments":arguments
            }}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["result"]["isError"], false, "{body}");
    assert_eq!(
        body["result"]["structuredContent"]["task_id"],
        task["task_id"]
    );
}

async fn register_task_agent_file(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    file_name: &str,
) -> Value {
    let id = task["task_id"].as_str().unwrap();
    let answer = server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(space)),
        json!({"name": file_name, "description": "Completed file", "size": AGENT_FILE_BYTES.len()}),
        agent["access_token"].as_str()).await;
    assert_eq!(answer["state"], "open");
    assert_eq!(answer["received"], 0);
    answer
}

pub async fn upload_task_agent_file(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    file_name: &str,
) -> Value {
    let id = task["task_id"].as_str().unwrap();
    let answer = server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(space)),
        json!({"name": file_name, "description": "Completed file", "size": AGENT_FILE_BYTES.len(),
               "content": AGENT_FILE_BYTES, "encoding": "utf-8"}), agent["access_token"].as_str()).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(answer["name"], file_name);
    assert_eq!(answer["size"], AGENT_FILE_BYTES.len());
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    let file = read["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["key"] == answer["key"])
        .unwrap()
        .clone();
    assert_eq!(file["id"], answer["id"]);
    assert_eq!(file["file_name"], file_name);
    assert_eq!(file["summary"], answer["description"]);
    assert_eq!(file["size"], answer["size"]);
    assert_eq!(file["created_at"], answer["created_at"]);
    assert_eq!(file["completed_at"], answer["completed_at"]);
    file
}

pub async fn abandon_task(server: &Server, task: &Value) {
    use sea_orm::Database;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait};
    use uuid::Uuid;
    let url = server.postgres.as_ref().map_or_else(
        || {
            format!(
                "sqlite:{}",
                server
                    .directory
                    .path()
                    .join("data/lorebay.sqlite3")
                    .display()
            )
        },
        PostgresDatabase::url,
    );
    let database = Database::connect(url).await.unwrap();
    let matching = Expr::col(Alias::new("space_id"))
        .eq(Uuid::parse_str(task["space"]["id"].as_str().unwrap()).unwrap())
        .and(
            Expr::col(Alias::new("number")).eq(task["key"]
                .as_str()
                .unwrap()
                .trim_start_matches("T-")
                .parse::<i64>()
                .unwrap()),
        );
    lorebay_testkit::age_task(&database, matching)
        .await
        .unwrap();
    database.close().await.unwrap();
}
