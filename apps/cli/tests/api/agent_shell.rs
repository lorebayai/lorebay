use std::env;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Output, Stdio};
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command as TokioCommand;
use tokio::time::timeout;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::helpers::{
    CHALLENGE, CREDENTIALS_FILE, PASSWORD, REDIRECT, SECOND_USERNAME, Server, VERIFIER, WAIT,
    assert_json_error, assert_success, body, context_revision, create, create_entry,
    create_gated_space, create_task, list_items, oauth, query, space_path, team,
};
use crate::network::{LOSE_CONTEXT_WRITE, Proxy};

const SENTENCE_A: &str = "Lorebay access through Claude Code has expired. Make one Lorebay call through MCP, then run this command again.";
const SENTENCE_B: &str = "This session has no Lorebay agent yet. Call get_session_start through MCP, then run this command again.";
const SENTENCE_C: &str = "This shell can't use its tool's Lorebay connection. Use MCP for this command, or start a new session.";
const CODEX_SENTENCE_A: &str = "Lorebay access through Codex has expired. Make one Lorebay call through MCP, then run this command again.";

struct ClaudeTool {
    cfg_dir: PathBuf,
    data_dir: PathBuf,
    mcp_url: String,
    work_dir: PathBuf,
}

impl ClaudeTool {
    fn new(root: &Path, name: &str, mcp_url: &str, work_dir: &Path) -> Self {
        let base = root.join(name);
        let cfg_dir = base.join("claude-cfg");
        let data_dir = base.join("claude-data");
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&cfg_dir)
            .unwrap();
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&data_dir)
            .unwrap();
        let tool = Self {
            cfg_dir,
            data_dir,
            mcp_url: mcp_url.to_owned(),
            work_dir: fs::canonicalize(work_dir).unwrap(),
        };
        tool.connect(&[("lorebay-team", mcp_url)]);
        tool
    }

    fn connect(&self, connections: &[(&str, &str)]) {
        let servers: Map<String, Value> = connections
            .iter()
            .map(|(name, url)| ((*name).to_owned(), json!({"type": "http", "url": url})))
            .collect();
        let config = json!({"mcpServers": servers}).to_string();
        fs::write(self.cfg_dir.join(".claude.json"), config).unwrap();
    }

    fn write_credentials(&self, token: &str) {
        fs::write(
            self.cfg_dir.join(".credentials.json"),
            json!({
                "mcpOAuth": {
                    "lorebay-team|test": {
                        "serverName": "lorebay-team",
                        "serverUrl": self.mcp_url,
                        "accessToken": token,
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
    }

    fn write_sign_ins(&self, sign_ins: &[(&str, &str, &Value)]) {
        let entries: Map<String, Value> = sign_ins
            .iter()
            .map(|(name, url, tokens)| {
                let entry = json!({"serverName": name, "serverUrl": url, "accessToken": tokens["access_token"]});
                (format!("{name}|test"), entry)
            })
            .collect();
        let store = json!({"mcpOAuth": entries}).to_string();
        fs::write(self.cfg_dir.join(".credentials.json"), store).unwrap();
    }

    fn write_choice(&self, agent_id: Option<&str>, space: Option<&str>) {
        write_choice(
            &self.data_dir.join("choices.json"),
            &self.mcp_url,
            &self.work_dir,
            (agent_id, space),
        );
    }

    async fn start_session(&self, session_id: &str) -> Vec<(String, String)> {
        self.start(session_id, "startup").await
    }

    async fn start(&self, session_id: &str, source: &str) -> Vec<(String, String)> {
        let env_file = self.data_dir.join(format!("{session_id}.env"));
        let _ = fs::remove_file(&env_file);
        let vars = [
            ("HOME", self.cfg_dir.parent().unwrap()),
            ("CLAUDE_CONFIG_DIR", &self.cfg_dir),
            ("CLAUDE_PLUGIN_DATA", &self.data_dir),
            ("CLAUDE_ENV_FILE", &env_file),
        ];
        run_session_start(&vars, &self.work_dir, session_id, source).await;
        let pointer = read_exported_pointer(&env_file).await;
        vec![
            ("LOREBAY_AGENT_SHELL".to_owned(), pointer),
            ("CLAUDE_CODE_SESSION_ID".to_owned(), session_id.to_owned()),
            ("PATH".to_owned(), search_path()),
        ]
    }
}

fn search_path() -> String {
    env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned())
}

fn write_choice(file: &Path, mcp_url: &str, work_dir: &Path, choice: (Option<&str>, Option<&str>)) {
    let (agent_id, space) = choice;
    if agent_id.is_none() && space.is_none() {
        return;
    }
    let mut entry = json!({
        "server": mcp_url,
        "tenant": "team",
        "namespace": "team",
        "confirmed": true,
    });
    let mut snap = json!({"server": mcp_url});
    if let Some(id) = agent_id {
        entry["agent_id"] = json!(id);
        snap["agent_id"] = json!(id);
    }
    if let Some(space) = space {
        let field = if Uuid::parse_str(space).is_ok() {
            "space_id"
        } else {
            "space_slug"
        };
        entry[field] = json!(space);
        snap[field] = json!(space);
    }
    let key = work_dir.to_string_lossy().into_owned();
    let doc = json!({
        "version": 1,
        "repositories": {},
        "folders": { key.clone(): entry },
        "snapshots": { format!("folders:{key}"): snap },
    });
    fs::write(file, doc.to_string()).unwrap();
}

async fn run_session_start(
    vars: &[(&str, &Path)],
    work_dir: &Path,
    session_id: &str,
    source: &str,
) {
    let payload = json!({
        "session_id": session_id,
        "cwd": work_dir,
        "source": source,
    });
    run_hook(&["session-start"], vars, &payload).await;
}

async fn run_hook(arguments: &[&str], vars: &[(&str, &Path)], payload: &Value) {
    let run_sh = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../skill/hooks/run.sh")
        .canonicalize()
        .unwrap();
    let skill_root = run_sh.parent().unwrap().parent().unwrap();
    let mut child = TokioCommand::new(&run_sh)
        .args(arguments)
        .env_clear()
        .env("PATH", search_path())
        .env("CLAUDE_PLUGIN_ROOT", skill_root)
        .envs(vars.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .await
        .unwrap();
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "run.sh failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// Runs the real hook as Codex for a new session, with `~/.lorebay` a link to another folder.
async fn start_codex_session(
    server: &Server,
    token: &str,
    choice: (&str, &str),
) -> Vec<(String, String)> {
    let mcp_url = mcp_team_url(server).await;
    let root = fs::canonicalize(server.directory.path()).unwrap();
    let (codex_home, home) = (root.join("codex-home"), root.join("home"));
    fs::create_dir_all(&codex_home).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir(root.join("linked")).unwrap();
    symlink("../linked", home.join(".lorebay")).unwrap();
    let config = format!("[mcp_servers.lorebay]\nurl = \"{mcp_url}\"\n");
    fs::write(codex_home.join("config.toml"), config).unwrap();
    let credentials = json!({"lorebay|test": {
        "server_name": "lorebay",
        "server_url": mcp_url,
        "token_response": {"access_token": token},
    }});
    fs::write(
        codex_home.join(".credentials.json"),
        credentials.to_string(),
    )
    .unwrap();
    let choices = codex_home.join("lorebay-choices.json");
    write_choice(&choices, &mcp_url, &root, (Some(choice.0), Some(choice.1)));
    let data_dir = codex_home.join("plugins/data/lorebay-lorebay");
    let lorebay_home = server.home();
    let vars = [
        ("HOME", home.as_path()),
        ("LOREBAY_HOME", &lorebay_home),
        ("CODEX_HOME", &codex_home),
        ("PLUGIN_DATA", &data_dir),
        ("CLAUDE_PLUGIN_DATA", &data_dir),
    ];
    let session = Uuid::now_v7().to_string();
    run_session_start(&vars, &root, &session, "startup").await;
    codex_shell(&session)
}

// Runs the real hook as Antigravity for a new conversation, and gives a subagent's shell of it.
async fn start_antigravity_session(
    server: &Server,
    token: &str,
    choice: (&str, &str),
) -> Vec<(String, String)> {
    let mcp_url = mcp_team_url(server).await;
    let root = fs::canonicalize(server.directory.path()).unwrap();
    let home = root.join("home");
    let (config, app) = (
        home.join(".gemini/config"),
        home.join(".gemini/antigravity-cli"),
    );
    let data_dir = app.join("plugin_data/lorebay");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    let connections = json!({"mcpServers": {"lorebay": {"serverUrl": mcp_url}}});
    fs::write(config.join("mcp_config.json"), connections.to_string()).unwrap();
    let mut sign_ins = Map::new();
    sign_ins.insert(mcp_url.clone(), json!({"token": {"access_token": token}}));
    let sign_ins = Value::Object(sign_ins).to_string();
    fs::write(app.join("mcp_oauth_tokens.json"), sign_ins).unwrap();
    let choices = data_dir.join("choices.json");
    write_choice(&choices, &mcp_url, &root, (Some(choice.0), Some(choice.1)));
    let session = Uuid::now_v7().to_string();
    let payload = json!({"conversationId": session, "rootConversationId": session,
        "cwd": root, "workspacePaths": [root]});
    let vars = [("HOME", home.as_path()), ("PLUGIN_DATA", &data_dir)];
    run_hook(&["session-start", "antigravity"], &vars, &payload).await;
    vec![
        ("ANTIGRAVITY_ROOT_CONVERSATION_ID".to_owned(), session),
        (
            "ANTIGRAVITY_CONVERSATION_ID".to_owned(),
            Uuid::now_v7().to_string(),
        ),
        ("PATH".to_owned(), search_path()),
    ]
}

fn codex_shell(session_id: &str) -> Vec<(String, String)> {
    vec![
        ("CODEX_SESSION_ID".to_owned(), session_id.to_owned()),
        ("PATH".to_owned(), search_path()),
    ]
}

fn codex_pointer_file(server: &Server, session_id: &str) -> PathBuf {
    server
        .directory
        .path()
        .join("home/.lorebay/agent-shells")
        .join(format!("{session_id}.json"))
}

fn write_codex_pointer(server: &Server, session_id: &str, contents: &str) {
    let file = codex_pointer_file(server, session_id);
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(file.parent().unwrap())
        .unwrap();
    fs::write(&file, contents).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
}

// The same pointer as Claude Code's, delivered as Codex's file.
fn into_codex_pointer(claude_shell: &[(String, String)]) -> Value {
    let mut pointer: Value = serde_json::from_str(&claude_shell[0].1).unwrap();
    pointer["tool"] = json!("codex");
    pointer
}

async fn read_exported_pointer(env_file: &Path) -> String {
    let exported = timeout(
        WAIT,
        TokioCommand::new("sh")
            .args([
                "-c",
                ". \"$1\" && printf '%s' \"$LOREBAY_AGENT_SHELL\"",
                "_",
                env_file.to_str().unwrap(),
            ])
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(exported.status.success());
    let pointer = String::from_utf8(exported.stdout).unwrap();
    assert!(
        !pointer.is_empty(),
        "hook did not export LOREBAY_AGENT_SHELL"
    );
    pointer
}

async fn mcp_team_url(server: &Server) -> String {
    let discovery: Value = server
        .client
        .get(format!("{}/v1/discovery", server.url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let team_id = server.team_id().await;
    format!(
        "{}/team/{team_id}",
        discovery["bases"]["mcp"]
            .as_str()
            .unwrap()
            .trim_end_matches('/')
    )
}

pub(crate) async fn agent_shell(
    server: &Server,
    tokens: Option<&Value>,
    choice: (Option<&str>, Option<&str>),
    session_id: &str,
) -> Vec<(String, String)> {
    let mcp_url = mcp_team_url(server).await;
    let tool = ClaudeTool::new(
        server.directory.path(),
        &format!("tool-{session_id}"),
        &mcp_url,
        server.directory.path(),
    );
    if let Some(tokens) = tokens {
        tool.write_credentials(tokens["access_token"].as_str().unwrap());
    }
    tool.write_choice(choice.0, choice.1);
    tool.start_session(session_id).await
}

pub(crate) async fn run_shell(server: &Server, env: &[(String, String)], args: &[&str]) -> Output {
    let mut command = server.cli(args);
    for (key, value) in env {
        command.env(key, value);
    }
    timeout(WAIT, command.output()).await.unwrap().unwrap()
}

pub(crate) async fn find_agent_id(server: &Server, name: &str) -> String {
    let listed = server.run(&["agent", "list", "--json"]).await;
    assert_success(&listed);
    list_items(&listed)
        .into_iter()
        .find(|item| item["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn authorize_mcp_tokens(server: &Server, client_name: &str, bearer: &str) -> Value {
    let client = server
        .json(
            Method::POST,
            &oauth("/register"),
            json!({"client_name": client_name, "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none"}),
            None,
        )
        .await;
    let resource = mcp_team_url(server).await;
    let request = json!({"client_id": client["client_id"], "redirect_uri": REDIRECT,
        "response_type": "code", "code_challenge": CHALLENGE, "code_challenge_method": "S256", "resource": resource});
    let mut qs = form_urlencoded::Serializer::new(String::new());
    for (k, v) in request.as_object().unwrap() {
        qs.append_pair(k, v.as_str().unwrap());
    }
    server
        .internal_json(
            Method::GET,
            &format!("/v1/me/sign-in-requests/authorize?{}", qs.finish()),
            Value::Null,
            Some(bearer),
        )
        .await;
    let auth = server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/sign-ins",
            json!({"request": request, "decision": "connect", "posts": false}),
            Some(bearer),
        )
        .await;
    let code = query(
        &Url::parse(auth["redirect"].as_str().unwrap()).unwrap(),
        "code",
    );
    server
        .token(&[
            ("grant_type", "authorization_code"),
            ("client_id", client["client_id"].as_str().unwrap()),
            ("redirect_uri", REDIRECT),
            ("code", &code),
            ("code_verifier", VERIFIER),
        ])
        .await
}

async fn confirm_waiting_join(server: &Server, waiting: &Value, bearer: &str) {
    if waiting["outcome"] != "waiting" {
        return;
    }
    let code = waiting["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let resolved = server
        .internal_json(
            Method::GET,
            &format!("/v1/namespaces/team/links/{code}"),
            Value::Null,
            Some(bearer),
        )
        .await;
    server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/sign-ins",
            json!({"request": resolved["request"], "decision": "connect"}),
            Some(bearer),
        )
        .await;
}

async fn join_second_agent(server: &Server, space: &str, first: &str, second: &str) -> Value {
    let person = server
        .internal_json(
            Method::POST,
            "/v1/me/sessions",
            json!({"method": "password", "login": &server.username, "password": PASSWORD}),
            None,
        )
        .await;
    let bearer = person["access_token"].as_str().unwrap();
    let tokens = authorize_mcp_tokens(server, first, bearer).await;
    let prompt = server
        .internal_json(
            Method::GET,
            &format!("{}/join-prompt?tool=other", space_path(space)),
            Value::Null,
            Some(bearer),
        )
        .await;
    let token = tokens["access_token"].as_str();
    server
        .json(
            Method::POST,
            &format!("{}/join", space_path(space)),
            json!({"name": first, "code": prompt["join_code"]}),
            token,
        )
        .await;
    let waiting = server
        .json(
            Method::POST,
            &format!("{}/join", space_path(space)),
            json!({"name": second, "code": prompt["join_code"], "new_agent": true}),
            token,
        )
        .await;
    confirm_waiting_join(server, &waiting, bearer).await;
    tokens
}

fn pointer_with_script(
    server: &Server,
    mcp_url: &str,
    session_id: &str,
    script_body: &str,
) -> Vec<(String, String)> {
    let script = server.directory.path().join(format!("cmd-{session_id}.py"));
    let python = env::var("PYTHON3").unwrap_or_else(|_| "python3".to_owned());
    fs::write(&script, script_body).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let pointer = json!({
        "tool": "claude-code",
        "server": mcp_url,
        "session": session_id,
        "command": [python, script],
    });
    vec![
        ("LOREBAY_AGENT_SHELL".to_owned(), pointer.to_string()),
        ("CLAUDE_CODE_SESSION_ID".to_owned(), session_id.to_owned()),
        ("PATH".to_owned(), search_path()),
    ]
}

#[tokio::test]
async fn agent_shell_records_write_as_agent_when_person_is_signed_in() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "s1",
    )
    .await;
    let rev = context_revision(&server, &space).await;
    let proposed = run_shell(
        &server,
        &env,
        &[
            "context",
            "propose",
            "--space",
            &space,
            "--revision",
            &rev,
            "--text",
            "Agent note",
            "--json",
        ],
    )
    .await;
    assert_success(&proposed);
    let shown = server
        .run(&["context", "show", "--space", &space, "--json"])
        .await;
    assert_eq!(body(&shown)["proposals"][0]["writer"]["name"], "Harbor");

    let status = run_shell(&server, &env, &["status"]).await;
    assert_success(&status);
    let expected = format!(
        "{} · self-hosted · extensions: none\nSigned in as Harbor (Claude) for {} in Team · through Claude Code's connection\n",
        server.url.trim_start_matches("http://"),
        server.username
    );
    assert_eq!(String::from_utf8_lossy(&status.stdout), expected);
    let status_json = run_shell(&server, &env, &["status", "--json"]).await;
    assert_success(&status_json);
    assert_eq!(body(&status_json)["sign_in"]["kind"], "agent_connection");

    let outside = server.run(&["status"]).await;
    assert_success(&outside);
    assert!(String::from_utf8_lossy(&outside.stdout).contains("CLI sign-in"));
}

#[tokio::test]
async fn agent_shell_pursues_goal_and_records_its_claim() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let set = [
        "goal",
        "set",
        "--space",
        &space,
        "--outcome",
        "Ship the export",
    ];
    let terms = ["--check", "The export opens", "--due", "2099-12-05"];
    assert_success(&server.run(&[&set[..], &terms[..]].concat()).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), choice, "s1").await;

    let pursued = run_shell(&server, &env, &["goal", "pursue", "G-1"]).await;
    assert_success(&pursued);
    let text = String::from_utf8_lossy(&pursued.stdout);
    assert!(text.contains("Harbor"), "{text}");
    assert!(text.contains("working on G-1 since "), "{text}");
    let claim = ["goal", "check", "G-1", "C-1", "--pass"];
    let evidence = ["--evidence", "https://ci.example.com/runs/1"];
    let checked = run_shell(&server, &env, &[&claim[..], &evidence[..]].concat()).await;
    assert_success(&checked);
    assert_eq!(
        String::from_utf8_lossy(&checked.stdout).trim_end(),
        "Recorded: Harbor says C-1 passes. It counts once someone else checks it."
    );

    let person = server
        .run(&["goal", "pursue", "G-1", "--space", &space])
        .await;
    assert_eq!(person.status.code(), Some(1));
    let refusal = String::from_utf8_lossy(&person.stderr);
    let sentence = "Only agents pursue goals. Ask your agent to work on G-1.";
    assert!(refusal.contains(sentence), "{refusal}");
}

#[tokio::test]
async fn agent_shell_joins_goal_as_verifying() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let set = [
        "goal",
        "set",
        "--space",
        &space,
        "--outcome",
        "Ship the export",
    ];
    let terms = ["--check", "The export opens", "--due", "2099-12-05"];
    assert_success(&server.run(&[&set[..], &terms[..]].concat()).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), choice, "s1").await;

    let joined = run_shell(&server, &env, &["goal", "join", "G-1"]).await;
    assert_success(&joined);
    let text = String::from_utf8_lossy(&joined.stdout);
    assert!(text.contains("Harbor"), "{text}");
    assert!(text.contains("verifying G-1 since "), "{text}");

    let person = server
        .run(&["goal", "join", "G-1", "--space", &space])
        .await;
    assert_eq!(person.status.code(), Some(1));
    let refusal = String::from_utf8_lossy(&person.stderr);
    let sentence = "Only agents join a goal as verifying. Ask your agent to verify G-1.";
    assert!(refusal.contains(sentence), "{refusal}");
}

#[tokio::test]
async fn agent_shell_names_its_agent_and_session_on_shared_sign_in() {
    let server = Server::signed_in().await;
    let space = create(&server, "Shared").await;
    let tokens = join_second_agent(&server, &space, "Harbor", "Tern").await;
    let harbor_id = find_agent_id(&server, "Harbor").await;
    let mcp_url = mcp_team_url(&server).await;
    let tool = ClaudeTool::new(
        server.directory.path(),
        "shared",
        &mcp_url,
        server.directory.path(),
    );
    tool.write_choice(Some(&harbor_id), Some(&space));
    let shell_1 = tool.start_session("shell-1").await;
    let shell_2 = tool.start_session("shell-2").await;
    tool.write_credentials(tokens["access_token"].as_str().unwrap());

    let p1 = run_shell(&server, &shell_1, &["person", "list", "--json"]).await;
    assert_success(&p1);
    let p2 = run_shell(&server, &shell_2, &["person", "list", "--json"]).await;
    assert_success(&p2);
    let last_line: Value =
        serde_json::from_str(String::from_utf8_lossy(&p2.stdout).lines().last().unwrap()).unwrap();
    assert!(last_line.get("space_context").is_some(), "{last_line}");

    let rev = context_revision(&server, &space).await;
    let write = run_shell(
        &server,
        &shell_1,
        &[
            "context",
            "propose",
            "--space",
            &space,
            "--revision",
            &rev,
            "--text",
            "From Harbor",
        ],
    )
    .await;
    assert_success(&write);
    let shown = server
        .run(&["context", "show", "--space", &space, "--json"])
        .await;
    assert_eq!(body(&shown)["proposals"][0]["writer"]["name"], "Harbor");
}

#[tokio::test]
async fn agent_shell_status_names_agent_in_no_space() {
    let server = Server::signed_in().await;
    create_gated_space(&server, "Gated", "Private").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(&server, Some(&tokens), (Some(&agent_id), None), "no-space").await;
    let text = run_shell(&server, &env, &["status"]).await;
    assert_success(&text);
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        format!(
            "{} · self-hosted · extensions: none\nSigned in as Harbor (Claude) for {} in team · through Claude Code's connection\n",
            server.url.trim_start_matches("http://"),
            server.username
        )
    );
    let json = run_shell(&server, &env, &["status", "--json"]).await;
    assert_success(&json);
    assert_eq!(
        body(&json)["sign_in"]["namespace"],
        json!({"id": null, "slug": "team", "name": null})
    );
}

#[tokio::test]
async fn agent_shell_refuses_login_and_logout() {
    let server = Server::signed_in().await;
    create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(&server, Some(&tokens), (Some(&agent_id), None), "auth-cmds").await;

    let login = run_shell(&server, &env, &["login", "--server", &server.url, "--json"]).await;
    let login_err = assert_json_error(&login, 1, "caller.person_only");
    assert_eq!(
        login_err["detail"],
        format!(
            "This shell runs as Harbor (Claude) for {}, through Claude Code's connection. Agents sign in only as themselves.",
            server.username
        )
    );
    let login_other = run_shell(
        &server,
        &env,
        &[
            "login",
            "--server",
            &server.url,
            "--namespace",
            "other",
            "--json",
        ],
    )
    .await;
    assert_eq!(
        assert_json_error(&login_other, 1, "caller.person_only")["detail"],
        login_err["detail"]
    );

    let logout = run_shell(&server, &env, &["logout", "--json"]).await;
    let logout_err = assert_json_error(&logout, 1, "caller.person_only");
    assert_eq!(
        logout_err["detail"],
        "lorebay logout runs only as a person."
    );
    assert_success(&server.run(&["status"]).await);
}

#[tokio::test]
async fn agent_shell_refuses_person_only_command() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "person-only",
    )
    .await;

    let pins = run_shell(&server, &env, &["pin", "list", "--space", &space, "--json"]).await;
    assert_eq!(
        assert_json_error(&pins, 1, "caller.person_only")["detail"],
        "A person is required"
    );

    let before = body(&server.run(&["profile", "show", "--json"]).await);
    for args in [
        &["profile", "show", "--json"][..],
        &["profile", "change", "--name", "Changed", "--json"],
    ] {
        let refused = run_shell(&server, &env, args).await;
        assert_eq!(
            assert_json_error(&refused, 1, "caller.person_only")["detail"],
            format!(
                "lorebay profile runs only as a person. {} can do this in Lorebay: {}/settings/profile.",
                server.username, server.url
            )
        );
    }
    let after = server.run(&["profile", "show", "--json"]).await;
    assert_success(&after);
    assert_eq!(body(&after), before);

    for (args, command) in [
        (vec!["namespace", "list"], "namespace list"),
        (vec!["request", "not-me", "R-1"], "request not-me"),
        (
            vec!["knowledge", "not-me", "K-1", "--version", "1"],
            "knowledge not-me",
        ),
    ] {
        let args = [&args[..], &["--json"]].concat();
        let refused = run_shell(&server, &env, &args).await;
        assert_eq!(
            assert_json_error(&refused, 1, "caller.person_only")["detail"],
            format!("lorebay {command} runs only as a person.")
        );
    }
}

#[tokio::test]
async fn member_remove_waits_for_person_in_agent_shell() {
    let server = team().await;
    let space = create(&server, "Ops").await;
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--role",
        "contributor",
        "--space",
        &space,
    ];
    assert_success(&server.run(&add).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "member-change",
    )
    .await;
    let list = ["member", "list", "--space", &space, "--json"];
    let before = list_items(&server.run(&list).await);

    let remove = &["member", "remove", SECOND_USERNAME][..];
    let make_viewer = &["member", "change", SECOND_USERNAME, "--role", "viewer"][..];
    for command in [remove, make_viewer] {
        let args = [command, &["--space", &space, "--json"]].concat();
        let asked = run_shell(&server, &env, &args).await;
        assert_eq!(asked.status.code(), Some(5), "{asked:?}");
        let answer = body(&asked);
        assert_eq!(answer["outcome"], "waiting", "{answer}");
        let link = answer["request"]["short_link"].as_str().unwrap();
        assert!(
            answer["destination"].is_string() && !link.is_empty(),
            "{answer}"
        );
    }
    assert_eq!(list_items(&server.run(&list).await), before);
}

#[tokio::test]
async fn agent_shell_person_add_raises_approval() {
    let mut server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let chosen = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), chosen, "person-add").await;
    // Only database accounts add people, and they leave the fixture no password to sign in with.
    server.enable_username_changes().await;

    let add = ["person", "add", "Lee Park", "--username", "lee", "--json"];
    let asked = run_shell(&server, &env, &add).await;

    assert_eq!(asked.status.code(), Some(5), "{asked:?}");
    assert_eq!(body(&asked)["outcome"], "waiting", "{asked:?}");
}

#[tokio::test]
async fn agent_shell_takes_key_in_session_space() {
    let server = Server::signed_in().await;
    let s1 = create(&server, "First").await;
    let s2 = create(&server, "Second").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    create_task(&server, &s1, &tokens, "First title").await;
    create_task(&server, &s2, &tokens, "Second title").await;

    let second_space = server.run(&["space", "show", &s2, "--json"]).await;
    assert_success(&second_space);
    let s2_id = body(&second_space)["id"].as_str().unwrap().to_owned();
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&s2_id)),
        "with-space",
    )
    .await;
    let shown = run_shell(&server, &env, &["task", "show", "T-1", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["title"], "Second title");
    let pin = run_shell(&server, &env, &["pin", "add", "F-1", "--json"]).await;
    assert_json_error(&pin, 1, "caller.person_only");

    let used = run_shell(&server, &env, &["space", "use", &s1, "--json"]).await;
    assert_json_error(&used, 1, "caller.person_only");
    assert_success(&server.run(&["space", "use", &s1]).await);
    let no_space = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), None),
        "without-space",
    )
    .await;
    let missing_t = run_shell(&server, &no_space, &["task", "show", "T-1", "--json"]).await;
    assert_eq!(
        assert_json_error(&missing_t, 2, "cli.usage")["detail"],
        "T-1 needs its space. Add --space <slug>."
    );
    let missing_f = run_shell(&server, &no_space, &["pin", "add", "F-1", "--json"]).await;
    assert_eq!(
        assert_json_error(&missing_f, 2, "cli.usage")["detail"],
        "F-1 needs its space. Add --space <slug>."
    );
}

#[tokio::test]
async fn agent_shell_exits_3_when_agent_or_sign_in_ended() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let t1 = join_second_agent(&server, &space, "Harbor", "Other").await;
    let id1 = find_agent_id(&server, "Harbor").await;
    let env1 = agent_shell(&server, Some(&t1), (Some(&id1), Some(&space)), "disc-1").await;
    assert_success(&server.run(&["agent", "disconnect", &id1, "--yes"]).await);
    assert_json_error(
        &run_shell(
            &server,
            &env1,
            &["task", "list", "--space", &space, "--json"],
        )
        .await,
        3,
        "agent.disconnected",
    );

    let t2 = server.agent("Tern").await;
    let id2 = find_agent_id(&server, "Tern").await;
    let env2 = agent_shell(&server, Some(&t2), (Some(&id2), Some(&space)), "ended-2").await;
    assert_success(&server.run(&["agent", "disconnect", &id2, "--yes"]).await);
    assert_json_error(
        &run_shell(
            &server,
            &env2,
            &["task", "list", "--space", &space, "--json"],
        )
        .await,
        3,
        "agent_sign_in.ended",
    );
}

fn script_pointer(
    server: &Server,
    mcp_url: &str,
    label: &str,
    scope: (&str, &str),
    second: (&str, &str),
) -> Vec<(String, String)> {
    let (agent_id, space) = scope;
    let (second_tok, second_agent) = second;
    let count_file = server.directory.path().join(format!("cnt-{label}"));
    let code = format!(
        "import json, pathlib\n\
p = pathlib.Path({count_file:?})\n\
c = int(p.read_text()) if p.exists() else 0\n\
p.write_text(str(c + 1))\n\
out = [{{'session':'{label}','access_token':'bad-1','agent_id':'{agent_id}','space':'{space}'}}, \
{{'session':'{label}','access_token':{second_tok:?},'agent_id':{second_agent},'space':'{space}'}}]\n\
print(json.dumps(out[min(c, 1)]))\n"
    );
    pointer_with_script(server, mcp_url, label, &code)
}

async fn assert_reread_login_required(
    server: &Server,
    env: &[(String, String)],
    propose: &[&str],
    sentence: &str,
) {
    let out = run_shell(server, env, propose).await;
    let err = assert_json_error(&out, 3, "cli.login_required");
    assert_eq!(err["detail"], sentence);
}

#[tokio::test]
async fn agent_shell_reads_token_again_once() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let valid = tokens["access_token"].as_str().unwrap();
    let agent_id = find_agent_id(&server, "Harbor").await;
    let rev = context_revision(&server, &space).await;
    let propose = [
        "context",
        "propose",
        "--space",
        &space,
        "--revision",
        &rev,
        "--text",
        "Retry write",
        "--json",
    ];
    let scope = (agent_id.as_str(), space.as_str());
    let mcp_url = mcp_team_url(&server).await;

    let e_a = script_pointer(&server, &mcp_url, "ra", scope, (valid, "None"));
    assert_reread_login_required(&server, &e_a, &propose, SENTENCE_B).await;
    let other = format!("'{}'", Uuid::now_v7());
    let e_b = script_pointer(&server, &mcp_url, "rb", scope, (valid, &other));
    assert_reread_login_required(&server, &e_b, &propose, SENTENCE_C).await;
    let same = format!("'{agent_id}'");
    let e_c = script_pointer(&server, &mcp_url, "rc", scope, ("bad-2", &same));
    assert_reread_login_required(&server, &e_c, &propose, SENTENCE_A).await;
    assert_eq!(
        fs::read_to_string(server.directory.path().join("cnt-rc")).unwrap(),
        "2"
    );
    let proposals = &body(
        &server
            .run(&["context", "show", "--space", &space, "--json"])
            .await,
    )["proposals"];
    assert!(proposals.as_array().unwrap().is_empty());

    let codex = Uuid::now_v7().to_string();
    let e_e = script_pointer(&server, &mcp_url, &codex, scope, ("bad-2", &same));
    write_codex_pointer(&server, &codex, &into_codex_pointer(&e_e).to_string());
    assert_reread_login_required(&server, &codex_shell(&codex), &propose, CODEX_SENTENCE_A).await;

    let e_d = script_pointer(&server, &mcp_url, "rd", scope, (valid, &same));
    assert_success(&run_shell(&server, &e_d, &propose).await);
    let updated = &body(
        &server
            .run(&["context", "show", "--space", &space, "--json"])
            .await,
    )["proposals"];
    assert_eq!(updated.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn agent_shell_acts_in_its_chats_organization_when_two_are_connected() {
    let (team, other) = (Server::signed_in().await, Server::signed_in().await);
    let team_url = mcp_team_url(&team).await;
    let other_url = mcp_team_url(&other).await;
    let (harbor, tern) = (team.agent("Harbor").await, other.agent("Tern").await);
    let work = team.directory.path();
    let tool = ClaudeTool::new(work, "two", &team_url, work);
    tool.write_credentials(harbor["access_token"].as_str().unwrap());
    let first = tool.start_session("one").await;
    tool.connect(&[("lorebay-team", &team_url), ("lorebay-other", &other_url)]);
    tool.write_sign_ins(&[
        ("lorebay-team", &team_url, &harbor),
        ("lorebay-other", &other_url, &tern),
    ]);
    // The new sign-in makes the next chat work in the second organization.
    let second = tool.start_session("two").await;
    let none = tool.start("forked", "fork").await;

    for (server, env, agent) in [(&team, &first, "Harbor"), (&other, &second, "Tern")] {
        let status = run_shell(server, env, &["status", "--json"]).await;
        assert_success(&status);
        assert_eq!(body(&status)["sign_in"]["agent"]["name"], agent);
    }
    let refused = run_shell(&team, &none, &["status", "--json"]).await;
    let detail = &assert_json_error(&refused, 3, "cli.login_required")["detail"];
    assert_eq!(*detail, SENTENCE_C);
}

#[tokio::test]
async fn agent_shell_refuses_broken_pointer() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let cmd = [
        "request",
        "create",
        "p.md",
        "--space",
        &space,
        "--summary",
        "S",
        "--content",
        "C",
        "--json",
    ];
    let mcp_url = mcp_team_url(&server).await;
    // A command that answers, so only the second tool's session can refuse those rows.
    let answer = json!({"session": "s", "access_token": "t", "agent_id": Uuid::now_v7()});
    let answering = json!(["echo", answer.to_string()]);
    let valid_id = mcp_url.rsplit('/').next().unwrap();
    let rows: Vec<Vec<(String, String)>> = vec![
        vec![("LOREBAY_AGENT_SHELL".into(), String::new()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), "{bad".into()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"codex","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":"127.0.0.1/mcp/team","session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        // T8: slug alone, non-UUID ID, and invalid slug with valid UUID must be ignored/refused.
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/team", server.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/team/not-an-id", server.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/Bad_Slug/{valid_id}", server.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "other".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into()), ("CODEX_SESSION_ID".into(), "c".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into()), ("ANTIGRAVITY_ROOT_CONVERSATION_ID".into(), "a".into())],
    ];
    for mut env in rows {
        env.push(("PATH".into(), search_path()));
        let err = assert_json_error(
            &run_shell(&server, &env, &cmd).await,
            3,
            "cli.login_required",
        );
        assert_eq!(err["detail"], SENTENCE_C);
    }
    assert!(
        list_items(
            &server
                .run(&["request", "list", "--space", &space, "--json"])
                .await
        )
        .is_empty()
    );
}

async fn assert_server_mismatch_refusal(
    proxy: &Proxy,
    space: &str,
    valid_token: &str,
    agent_id: &str,
    cmd: &[&str],
) {
    let team_id = proxy.server.team_id().await;
    let direct_mcp = format!("{}/mcp/team/{team_id}", proxy.server.url);
    let tool = ClaudeTool::new(
        proxy.server.directory.path(),
        "mismatch",
        &direct_mcp,
        proxy.server.directory.path(),
    );
    tool.write_credentials(valid_token);
    tool.write_choice(Some(agent_id), Some(space));
    let mismatch_env = tool.start_session("mismatch").await;
    let calls = proxy.calls.load(Ordering::SeqCst);
    let err = assert_json_error(
        &run_shell(&proxy.server, &mismatch_env, cmd).await,
        3,
        "cli.login_required",
    );
    assert_eq!(err["detail"], SENTENCE_C);
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
}

#[tokio::test]
async fn agent_shell_refuses_broken_answer() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Ops").await;
    let tokens = proxy.server.agent("Harbor").await;
    let valid_token = tokens["access_token"].as_str().unwrap();
    let agent_id = find_agent_id(&proxy.server, "Harbor").await;
    let cmd = [
        "request",
        "create",
        "p.md",
        "--space",
        &space,
        "--summary",
        "S",
        "--content",
        "C",
        "--json",
    ];
    let cases = [
        ("exit1", format!("import json; print(json.dumps({{'session':'exit1','access_token':{valid_token:?},'agent_id':{agent_id:?},'space':None}})); raise SystemExit(1)"), SENTENCE_C),
        ("other", format!("import json; print(json.dumps({{'session':'wrong','access_token':{valid_token:?},'agent_id':{agent_id:?},'space':None}}))"), SENTENCE_C),
        ("notok", "import json; print(json.dumps({'session':'notok','access_token':None,'agent_id':None,'space':None}))".to_owned(), SENTENCE_C),
        ("noag", format!("import json; print(json.dumps({{'session':'noag','access_token':{valid_token:?},'agent_id':None,'space':None}}))"), SENTENCE_B),
    ];
    let mcp_url = mcp_team_url(&proxy.server).await;
    for (label, code, sentence) in cases {
        let env = pointer_with_script(&proxy.server, &mcp_url, label, &code);
        let err = assert_json_error(
            &run_shell(&proxy.server, &env, &cmd).await,
            3,
            "cli.login_required",
        );
        assert_eq!(err["detail"], sentence);
    }
    assert_server_mismatch_refusal(&proxy, &space, valid_token, &agent_id, &cmd).await;
    let listed = proxy
        .server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert!(list_items(&listed).is_empty());
}

#[tokio::test]
async fn agent_shell_ignores_person_credentials() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "corrupt",
    )
    .await;
    let rev = context_revision(&server, &space).await;
    fs::write(server.home().join(CREDENTIALS_FILE), "{corrupt").unwrap();
    assert_success(&run_shell(&server, &env, &["status"]).await);
    assert_success(
        &run_shell(
            &server,
            &env,
            &[
                "context",
                "propose",
                "--space",
                &space,
                "--revision",
                &rev,
                "--text",
                "Ok",
            ],
        )
        .await,
    );
}

async fn assert_corrupt_agents_json_refusal(
    server: &Server,
    env: &[(String, String)],
    agents_dir: &Path,
    token: &str,
    args: &[&str],
) {
    let agents_json_path = agents_dir.join("agents.json");
    let agents_json = fs::read_to_string(&agents_json_path).unwrap();
    assert!(!agents_json.contains(token));
    fs::write(&agents_json_path, "{corrupt").unwrap();
    let corrupt = assert_json_error(&run_shell(server, env, args).await, 1, "cli.credentials");
    assert_eq!(
        corrupt["detail"],
        format!(
            "Could not decode agents.json in {}. Delete it, then run this command again.",
            agents_dir.display()
        )
    );
}

#[tokio::test]
async fn agent_shell_reuses_key_after_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Ops").await;
    create_entry(&proxy.server, &space, "ops.md", "Ops", "# Ops").await;
    let tokens = proxy.server.agent("Harbor").await;
    let agent_id = find_agent_id(&proxy.server, "Harbor").await;
    let rev = context_revision(&proxy.server, &space).await;
    let env = agent_shell(
        &proxy.server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "t8",
    )
    .await;
    let _ = fs::remove_file(proxy.server.home().join("credentials.lock"));
    let agents_dir = proxy.server.home().join("agents");
    DirBuilder::new().mode(0o700).create(&agents_dir).unwrap();
    fs::set_permissions(proxy.server.home(), fs::Permissions::from_mode(0o500)).unwrap();

    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    let args = [
        "context",
        "propose",
        "--space",
        &space,
        "--revision",
        &rev,
        "--text",
        "Lost reply",
        "--json",
    ];
    assert_eq!(
        run_shell(&proxy.server, &env, &args).await.status.code(),
        Some(8)
    );
    let replayed = run_shell(&proxy.server, &env, &args).await;
    assert_success(&replayed);
    assert_eq!(body(&replayed)["replayed"], true);
    assert_json_error(
        &run_shell(
            &proxy.server,
            &env,
            &["pin", "remove", "ops.md", "--space", &space, "--json"],
        )
        .await,
        1,
        "caller.person_only",
    );

    fs::set_permissions(proxy.server.home(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_corrupt_agents_json_refusal(
        &proxy.server,
        &env,
        &agents_dir,
        tokens["access_token"].as_str().unwrap(),
        &args,
    )
    .await;
}

#[tokio::test]
async fn agent_shell_runs_as_agent_in_codex_shell() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Quill").await;
    let agent_id = find_agent_id(&server, "Quill").await;
    let token = tokens["access_token"].as_str().unwrap();
    let env = start_codex_session(&server, token, (&agent_id, &space)).await;

    let status = run_shell(&server, &env, &["status"]).await;
    assert_success(&status);
    let line = String::from_utf8_lossy(&status.stdout);
    let signed_in = format!("Signed in as Quill (Codex) for {} in ", server.username);
    assert!(line.contains(&signed_in), "{line}");
    assert!(line.ends_with(" · through Codex's connection\n"), "{line}");
    let status = run_shell(&server, &env, &["status", "--json"]).await;
    assert_eq!(body(&status)["sign_in"]["tool"], "codex");

    let rev = context_revision(&server, &space).await;
    let propose = ["context", "propose", "--space", &space, "--revision", &rev];
    let propose = [&propose[..], &["--text", "Agent note"]].concat();
    assert_success(&run_shell(&server, &env, &propose).await);
    let shown = server
        .run(&["context", "show", "--space", &space, "--json"])
        .await;
    assert_eq!(body(&shown)["proposals"][0]["writer"]["name"], "Quill");

    let login = run_shell(&server, &env, &["login", "--server", &server.url, "--json"]).await;
    assert_eq!(
        assert_json_error(&login, 1, "caller.person_only")["detail"],
        format!(
            "This shell runs as Quill (Codex) for {}, through Codex's connection. Agents sign in only as themselves.",
            server.username
        )
    );
}

#[tokio::test]
async fn agent_shell_runs_as_agent_in_antigravity_shell() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Quill").await;
    let agent_id = find_agent_id(&server, "Quill").await;
    let token = tokens["access_token"].as_str().unwrap();
    let env = start_antigravity_session(&server, token, (&agent_id, &space)).await;

    let status = run_shell(&server, &env, &["status"]).await;

    assert_success(&status);
    let line = String::from_utf8_lossy(&status.stdout);
    let signed_in = format!(
        "Signed in as Quill (Antigravity) for {} in ",
        server.username
    );
    assert!(line.contains(&signed_in), "{line}");
    assert!(
        line.ends_with(" · through Antigravity's connection\n"),
        "{line}"
    );
}

#[tokio::test]
async fn agent_shell_uses_person_sign_in_when_codex_session_has_no_pointer() {
    let server = Server::signed_in().await;
    write_codex_pointer(&server, &Uuid::now_v7().to_string(), "{}");

    let env = codex_shell(&Uuid::now_v7().to_string());
    let shell = run_shell(&server, &env, &["status"]).await;

    assert_success(&shell);
    assert_eq!(shell.stdout, server.run(&["status"]).await.stdout);
}

#[derive(Clone, Copy, Debug)]
enum Broken {
    AntigravitySessionToo,
    ClaudeSessionToo,
    ClaudeTool,
    EmptyHome,
    Fifo,
    Huge,
    Link,
    LooseFile,
    LooseFolder,
    OtherSession,
    Undecodable,
    UppercaseId,
}

// Without its check each row lets the command run, except the FIFO row, which would hang it.
fn break_codex_pointer(
    server: &Server,
    row: Broken,
    working: (&str, &Value),
    other: (&str, &Value),
) -> Vec<(String, String)> {
    let (session, pointer) = working;
    let file = codex_pointer_file(server, session);
    let _ = fs::remove_file(&file);
    write_codex_pointer(server, session, &pointer.to_string());
    let folder = file.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    let mut env = codex_shell(session);
    match row {
        Broken::AntigravitySessionToo => {
            // Another conversation's ID: one naming this file refuses it as another tool's.
            let conversation = Uuid::now_v7().to_string();
            env.push(("ANTIGRAVITY_ROOT_CONVERSATION_ID".into(), conversation));
        }
        Broken::ClaudeSessionToo => env.push(("CLAUDE_CODE_SESSION_ID".into(), session.into())),
        Broken::ClaudeTool => {
            let mut claude = pointer.clone();
            claude["tool"] = json!("claude-code");
            write_codex_pointer(server, session, &claude.to_string());
        }
        Broken::EmptyHome => env.push(("HOME".into(), String::new())),
        Broken::Fifo => {
            fs::remove_file(&file).unwrap();
            let made = StdCommand::new("mkfifo")
                .args(["-m", "600"])
                .arg(&file)
                .status();
            assert!(made.unwrap().success());
        }
        Broken::Huge => {
            let padded = format!("{pointer}{}", " ".repeat(64 * 1024));
            write_codex_pointer(server, session, &padded);
        }
        Broken::Link => {
            let target = folder.join("target.json");
            fs::rename(&file, &target).unwrap();
            symlink(&target, &file).unwrap();
        }
        Broken::LooseFile => {
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        }
        Broken::LooseFolder => {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Broken::OtherSession => write_codex_pointer(server, session, &other.1.to_string()),
        Broken::Undecodable => write_codex_pointer(server, session, "{bad"),
        Broken::UppercaseId => {
            write_codex_pointer(server, other.0, &other.1.to_string());
            env = codex_shell(other.0);
        }
    }
    env
}

#[tokio::test]
async fn agent_shell_refuses_broken_codex_pointer() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Quill").await;
    let token = tokens["access_token"].as_str().unwrap();
    let agent_id = find_agent_id(&server, "Quill").await;
    let answer = format!("'{agent_id}'");
    let scope = (agent_id.as_str(), space.as_str());
    let session = Uuid::now_v7().to_string();
    // Uppercase, so its own row proves that only the form of an ID Codex sets is taken.
    let other = Uuid::now_v7().to_string().to_uppercase();
    let mcp_url = mcp_team_url(&server).await;
    let pointer = |id: &str| {
        let shell = script_pointer(&server, &mcp_url, id, scope, (token, &answer));
        // A first answer the server takes, so only the broken part can refuse.
        fs::write(server.directory.path().join(format!("cnt-{id}")), "1").unwrap();
        into_codex_pointer(&shell)
    };
    let (working, elsewhere) = (pointer(&session), pointer(&other));
    write_codex_pointer(&server, &session, &working.to_string());
    assert_success(&run_shell(&server, &codex_shell(&session), &["status"]).await);

    let cmd = ["request", "create", "p.md", "--space", &space];
    let cmd = [&cmd[..], &["--summary", "S", "--content", "C", "--json"]].concat();
    for row in [
        Broken::AntigravitySessionToo,
        Broken::ClaudeSessionToo,
        Broken::ClaudeTool,
        Broken::EmptyHome,
        Broken::Fifo,
        Broken::Huge,
        Broken::Link,
        Broken::LooseFile,
        Broken::LooseFolder,
        Broken::OtherSession,
        Broken::Undecodable,
        Broken::UppercaseId,
    ] {
        let env = break_codex_pointer(&server, row, (&session, &working), (&other, &elsewhere));
        let err = assert_json_error(
            &run_shell(&server, &env, &cmd).await,
            3,
            "cli.login_required",
        );
        assert_eq!(err["detail"], SENTENCE_C, "{row:?}");
    }
    let listed = server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert!(list_items(&listed).is_empty());
}

#[tokio::test]
async fn task_checkpoint_saves_for_holding_agent() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let task = create_task(&server, &space, &tokens, "Refund letter").await;
    let choice = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), choice, "checkpoint").await;
    let file = server.directory.path().join("checkpoint.md");
    fs::write(&file, "Waiting for the amount.\n").unwrap();
    let arguments = [
        "task",
        "checkpoint",
        task["key"].as_str().unwrap(),
        "--headline",
        "Letter drafted",
        "--body-file",
        file.to_str().unwrap(),
        "--steps",
        "3/7",
    ];
    let saved = run_shell(&server, &env, &arguments).await;
    assert_success(&saved);
    let text = String::from_utf8_lossy(&saved.stdout);
    let rows = "\nSteps: 3 of 7\nBody: Waiting for the amount.\nSaved at: ";
    assert!(text.contains(rows), "{text}");
    let listed = server
        .run(&["task", "list", "--space", &space, "--json"])
        .await;
    assert_eq!(
        list_items(&listed)[0]["latest_checkpoint"]["headline"],
        "Letter drafted"
    );
}

#[tokio::test]
async fn person_remove_waits_for_person_in_agent_shell() {
    let mut server = team().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "person-change",
    )
    .await;
    server.enable_username_changes().await;
    let list = ["person", "list", "--json"];
    let before = list_items(&server.run(&list).await);
    let id = before
        .iter()
        .find(|row| row["username"] == SECOND_USERNAME)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    for command in [
        vec!["person", "remove", "--id", id, "--json"],
        vec!["person", "change", id, "--name", "Robert", "--json"],
    ] {
        let asked = run_shell(&server, &env, &command).await;
        assert_eq!(asked.status.code(), Some(5), "{asked:?}");
        let answer = body(&asked);
        assert_eq!(answer["outcome"], "waiting");
        assert!(answer["request"]["short_link"].is_string(), "{answer}");
    }
    assert_eq!(list_items(&server.run(&list).await), before);
}
