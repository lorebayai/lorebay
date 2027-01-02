use std::env;
use std::fs::{self, DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Output, Stdio};

use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command as TokioCommand;
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    CREDENTIALS_FILE, CliHome, FakeServer, Server, WAIT, api, assert_json_error, assert_success,
    body, create, goal_check_args, list_items, write_test_file,
};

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

    fn write_sign_ins(&self, sign_ins: &[(&str, &str, &str)]) {
        let entries: Map<String, Value> = sign_ins
            .iter()
            .map(|(name, url, token)| {
                let entry = json!({"serverName": name, "serverUrl": url, "accessToken": token});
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

async fn start_codex_session(
    home: &CliHome,
    mcp_url: &str,
    token: &str,
    choice: (&str, &str),
) -> Vec<(String, String)> {
    let root = fs::canonicalize(home.directory.path()).unwrap();
    let (codex_home, user_home) = (root.join("codex-home"), root.join("home"));
    fs::create_dir_all(&codex_home).unwrap();
    fs::create_dir_all(&user_home).unwrap();
    let _ = fs::create_dir(root.join("linked"));
    let _ = symlink("../linked", user_home.join(".lorebay"));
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
    write_choice(&choices, mcp_url, &root, (Some(choice.0), Some(choice.1)));
    let data_dir = codex_home.join("plugins/data/lorebay-lorebay");
    let lorebay_home = home.home();
    let vars = [
        ("HOME", user_home.as_path()),
        ("LOREBAY_HOME", &lorebay_home),
        ("CODEX_HOME", &codex_home),
        ("PLUGIN_DATA", &data_dir),
        ("CLAUDE_PLUGIN_DATA", &data_dir),
    ];
    let session = Uuid::now_v7().to_string();
    run_session_start(&vars, &root, &session, "startup").await;
    codex_shell(&session)
}

async fn start_antigravity_session(
    home: &CliHome,
    mcp_url: &str,
    token: &str,
    choice: (&str, &str),
) -> Vec<(String, String)> {
    let root = fs::canonicalize(home.directory.path()).unwrap();
    let user_home = root.join("home");
    let (config, app) = (
        user_home.join(".gemini/config"),
        user_home.join(".gemini/antigravity-cli"),
    );
    let data_dir = app.join("plugin_data/lorebay");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    let connections = json!({"mcpServers": {"lorebay": {"serverUrl": mcp_url}}});
    fs::write(config.join("mcp_config.json"), connections.to_string()).unwrap();
    let mut sign_ins = Map::new();
    sign_ins.insert(
        mcp_url.to_owned(),
        json!({"token": {"access_token": token}}),
    );
    fs::write(
        app.join("mcp_oauth_tokens.json"),
        Value::Object(sign_ins).to_string(),
    )
    .unwrap();
    let choices = data_dir.join("choices.json");
    write_choice(&choices, mcp_url, &root, (Some(choice.0), Some(choice.1)));
    let session = Uuid::now_v7().to_string();
    let payload = json!({
        "conversationId": session,
        "rootConversationId": session,
        "cwd": root,
        "workspacePaths": [root],
    });
    let vars = [("HOME", user_home.as_path()), ("PLUGIN_DATA", &data_dir)];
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

fn codex_pointer_file(home: &CliHome, session_id: &str) -> PathBuf {
    home.directory
        .path()
        .join("home/.lorebay/agent-shells")
        .join(format!("{session_id}.json"))
}

fn write_codex_pointer(home: &CliHome, session_id: &str, contents: &str) {
    let file = codex_pointer_file(home, session_id);
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(file.parent().unwrap())
        .unwrap();
    fs::write(&file, contents).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
}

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

fn fake_mcp_url(fake: &FakeServer) -> String {
    format!("{}/mcp/team/{}", fake.url, fake.namespace_id)
}

pub(crate) async fn fake_agent_shell(
    fake: &FakeServer,
    token: Option<&str>,
    choice: (Option<&str>, Option<&str>),
    session_id: &str,
) -> Vec<(String, String)> {
    let mcp_url = fake_mcp_url(fake);
    let tool = ClaudeTool::new(
        fake.home.directory.path(),
        &format!("tool-{session_id}"),
        &mcp_url,
        fake.home.directory.path(),
    );
    if let Some(token) = token {
        tool.write_credentials(token);
    }
    tool.write_choice(choice.0, choice.1);
    tool.start_session(session_id).await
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
        server.cli_home.directory.path(),
        &format!("tool-{session_id}"),
        &mcp_url,
        server.cli_home.directory.path(),
    );
    if let Some(tokens) = tokens {
        tool.write_credentials(tokens["access_token"].as_str().unwrap());
    }
    tool.write_choice(choice.0, choice.1);
    tool.start_session(session_id).await
}

pub(crate) async fn run_shell(home: &CliHome, env: &[(String, String)], args: &[&str]) -> Output {
    let mut command = home.cli(args);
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

pub(crate) fn pointer_for_token(
    home: &CliHome,
    mcp_url: &str,
    session_id: &str,
    agent_id: &str,
    token: &str,
) -> Vec<(String, String)> {
    let script = format!(
        "import json\nprint(json.dumps({{'session': '{session_id}', 'access_token': '{token}', 'agent_id': '{agent_id}'}}))\n"
    );
    pointer_with_script(home, mcp_url, session_id, &script)
}

fn pointer_with_script(
    home: &CliHome,
    mcp_url: &str,
    session_id: &str,
    script_body: &str,
) -> Vec<(String, String)> {
    let script = home.directory.path().join(format!("cmd-{session_id}.py"));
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

async fn mount_agent_status(fake: &FakeServer, agent_id: &str, name: &str) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_path}/session-start"),
        200,
        json!({
            "agent": {"id": agent_id, "name": name},
            "sponsor": {"id": fake.person_id, "name": fake.username},
            "namespace": {"id": fake.namespace_id, "slug": "team", "name": "Team"},
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/agents/{agent_id}"),
        200,
        json!({"id": agent_id, "name": name, "state": "connected"}),
    )
    .await;
    fake.mount_json(
        "GET",
        &ns_path,
        200,
        json!({
            "id": fake.namespace_id,
            "slug": "team",
            "name": "Team",
            "kind": "org",
            "person_id": fake.person_id,
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/people"),
        200,
        json!({
            "items": [{"id": fake.person_id, "username": fake.username, "name": fake.username}],
            "next_cursor": null,
        }),
    )
    .await;
}

async fn mount_ops_space(fake: &FakeServer) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/ops"),
        200,
        json!({
            "id": Uuid::now_v7(),
            "slug": "ops",
            "name": "Ops",
            "role": "admin",
            "namespace": {"id": fake.namespace_id},
        }),
    )
    .await;
}

#[tokio::test]
async fn agent_shell_records_write_as_agent_when_person_is_signed_in() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let rev1 = Uuid::now_v7().to_string();
    mount_agent_status(&fake, &agent_id, "Harbor").await;
    mount_ops_space(&fake).await;
    let space_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}/spaces/ops", fake.namespace_id))
    );
    Mock::given(method("POST"))
        .and(path(format!("{space_path}/personal-context/proposals")))
        .and(header("authorization", "Bearer agent-tok"))
        .and(body_partial_json(
            json!({"text": "Agent note", "revision": rev1}),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(
            json!({"outcome": "done", "id": Uuid::now_v7(), "writer": {"name": "Harbor"}}),
        ))
        .expect(1)
        .mount(&fake.server)
        .await;
    fake.mount_json(
        "GET",
        &format!("{space_path}/personal-context"),
        200,
        json!({"revision": rev1, "proposals": [{"writer": {"name": "Harbor"}}]}),
    )
    .await;

    let env = fake_agent_shell(
        &fake,
        Some("agent-tok"),
        (Some(&agent_id), Some("ops")),
        "s1",
    )
    .await;
    let proposed = run_shell(
        &fake.home,
        &env,
        &[
            "context",
            "propose",
            "--space",
            "ops",
            "--revision",
            &rev1,
            "--text",
            "Agent note",
            "--json",
        ],
    )
    .await;
    assert_success(&proposed);
    let shown = fake
        .run(&["context", "show", "--space", "ops", "--json"])
        .await;
    assert_eq!(body(&shown)["proposals"][0]["writer"]["name"], "Harbor");
    assert_harbor_status(&fake, &env).await;
}

async fn assert_harbor_status(fake: &FakeServer, env: &[(String, String)]) {
    let status = run_shell(&fake.home, env, &["status"]).await;
    assert_success(&status);
    let expected = format!(
        "{} · self-hosted · extensions: none\nSigned in as Harbor (Claude) for {} in Team · through Claude Code's connection\n",
        fake.url.trim_start_matches("http://"),
        fake.username
    );
    assert_eq!(String::from_utf8_lossy(&status.stdout), expected);
    let status_json = run_shell(&fake.home, env, &["status", "--json"]).await;
    assert_success(&status_json);
    assert_eq!(body(&status_json)["sign_in"]["kind"], "agent_connection");
    let outside = fake.run(&["status"]).await;
    assert_success(&outside);
    assert!(String::from_utf8_lossy(&outside.stdout).contains("CLI sign-in"));
}

#[tokio::test]
async fn agent_shell_refuses_person_only_command() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    mount_agent_status(&fake, &agent_id, "Harbor").await;
    fake.mount_json(
        "GET",
        &format!(
            "/api{}/spaces/ops/pins",
            api(&format!("/namespaces/{}", fake.namespace_id))
        ),
        403,
        json!({"code": "caller.person_only", "status": 403, "exit_code": 1, "detail": "A person is required"}),
    )
    .await;
    let env = fake_agent_shell(
        &fake,
        Some("agent-tok"),
        (Some(&agent_id), Some("ops")),
        "person-only",
    )
    .await;

    let pins = run_shell(
        &fake.home,
        &env,
        &["pin", "list", "--space", "ops", "--json"],
    )
    .await;
    assert_eq!(
        assert_json_error(&pins, 1, "caller.person_only")["detail"],
        "A person is required"
    );

    let refused = run_shell(&fake.home, &env, &["account", "delete", "--json"]).await;
    assert_eq!(
        assert_json_error(&refused, 1, "caller.person_only")["detail"],
        format!(
            "lorebay account delete runs only as a person. {} can do this in Lorebay: {}/settings/profile.",
            fake.username, fake.url
        )
    );
    let refused = run_shell(&fake.home, &env, &["inbox", "list", "--json"]).await;
    assert_eq!(
        assert_json_error(&refused, 1, "caller.person_only")["detail"],
        format!(
            "lorebay inbox runs only as a person. Ask {} to run it from their own CLI sign-in.",
            fake.username
        )
    );
    assert_profile_and_attachment_refusals(&fake, &env).await;
    assert_person_only_commands(&fake.home, &env, &fake.username).await;
}

async fn assert_profile_and_attachment_refusals(fake: &FakeServer, env: &[(String, String)]) {
    for args in [
        &["profile", "show", "--json"][..],
        &["profile", "change", "--name", "Changed", "--json"],
    ] {
        let refused = run_shell(&fake.home, env, args).await;
        assert_eq!(
            assert_json_error(&refused, 1, "caller.person_only")["detail"],
            format!(
                "lorebay profile runs only as a person. {} can do this in Lorebay: {}/settings/profile.",
                fake.username, fake.url
            )
        );
    }
    let entry_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let entry = json!({"id": entry_id, "key": "K-1", "path": "Guide", "version": 1});
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/ops/knowledge/K-1"),
        200,
        entry,
    )
    .await;
    let forbidden = json!({"code": "caller.person_only", "status": 403, "exit_code": 1, "detail": "A person is required"});
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/ops/knowledge/{entry_id}/attach"),
        403,
        forbidden,
    )
    .await;
    let file = write_test_file(fake.home.directory.path(), "note.txt", b"evidence");
    let check_args = goal_check_args(&file, "ops", true);
    assert_json_error(
        &run_shell(&fake.home, env, &check_args).await,
        2,
        "validation.failed",
    );
    let attach = run_shell(
        &fake.home,
        env,
        &[
            "knowledge",
            "attach",
            "K-1",
            &file,
            "--space",
            "ops",
            "--json",
        ],
    )
    .await;
    assert_eq!(
        assert_json_error(&attach, 1, "caller.person_only")["detail"],
        "A person is required"
    );
    let reqs = fake.server.received_requests().await.unwrap();
    assert!(!reqs.iter().any(|r| r.url.path().contains("/files/")));
}

async fn assert_person_only_commands(home: &CliHome, env: &[(String, String)], sponsor: &str) {
    let refused = run_shell(
        home,
        env,
        &["feed", "add-mute", "G-1", "--space", "hidden", "--json"],
    )
    .await;
    assert_eq!(
        assert_json_error(&refused, 1, "caller.person_only")["detail"],
        format!(
            "lorebay feed runs only as a person. Ask {sponsor} to run it from their own CLI sign-in."
        )
    );
    let task_id = "00000000-0000-4000-8000-000000000001";
    for (args, command) in [
        (&["namespace", "list"][..], "namespace list"),
        (&["request", "not-me", "R-1"], "request not-me"),
        (
            &["knowledge", "not-me", "K-1", "--version", "1"],
            "knowledge not-me",
        ),
        (
            &["task", "not-me", "T-1", "--decision", task_id],
            "task not-me",
        ),
    ] {
        let args = [args, &["--json"]].concat();
        let refused = run_shell(home, env, &args).await;
        assert_eq!(
            assert_json_error(&refused, 1, "caller.person_only")["detail"],
            format!("lorebay {command} runs only as a person.")
        );
    }
}

#[tokio::test]
async fn agent_shell_exits_3_when_agent_or_sign_in_ended() {
    let fake = FakeServer::start().await;
    let id1 = Uuid::now_v7().to_string();
    let tasks_route = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/ops/tasks",
            fake.namespace_id
        ))
    );
    fake.mount_json(
        "GET",
        &tasks_route,
        401,
        json!({"code": "agent.disconnected", "status": 401, "exit_code": 3, "detail": "Agent disconnected."}),
    )
    .await;
    let env1 = fake_agent_shell(&fake, Some("tok-1"), (Some(&id1), Some("ops")), "disc-1").await;
    assert_json_error(
        &run_shell(
            &fake.home,
            &env1,
            &["task", "list", "--space", "ops", "--json"],
        )
        .await,
        3,
        "agent.disconnected",
    );

    fake.reset_default().await;
    fake.mount_json(
        "GET",
        &tasks_route,
        401,
        json!({"code": "agent_sign_in.ended", "status": 401, "exit_code": 3, "detail": "Agent sign-in ended."}),
    )
    .await;
    let id2 = Uuid::now_v7().to_string();
    let env2 = fake_agent_shell(&fake, Some("tok-2"), (Some(&id2), Some("ops")), "ended-2").await;
    assert_json_error(
        &run_shell(
            &fake.home,
            &env2,
            &["task", "list", "--space", "ops", "--json"],
        )
        .await,
        3,
        "agent_sign_in.ended",
    );
}

fn script_pointer(
    home: &CliHome,
    mcp_url: &str,
    label: &str,
    scope: (&str, &str),
    second: (&str, &str),
) -> Vec<(String, String)> {
    let (agent_id, space) = scope;
    let (second_tok, second_agent) = second;
    let count_file = home.directory.path().join(format!("cnt-{label}"));
    let code = format!(
        "import json, pathlib\n\
p = pathlib.Path({count_file:?})\n\
c = int(p.read_text()) if p.exists() else 0\n\
p.write_text(str(c + 1))\n\
out = [{{'session':'{label}','access_token':'bad-1','agent_id':'{agent_id}','space':'{space}'}}, \
{{'session':'{label}','access_token':{second_tok:?},'agent_id':{second_agent},'space':'{space}'}}]\n\
print(json.dumps(out[min(c, 1)]))\n"
    );
    pointer_with_script(home, mcp_url, label, &code)
}

async fn assert_reread_login_required(
    home: &CliHome,
    env: &[(String, String)],
    propose: &[&str],
    sentence: &str,
) {
    let out = run_shell(home, env, propose).await;
    let err = assert_json_error(&out, 3, "cli.login_required");
    assert_eq!(err["detail"], sentence);
}

#[tokio::test]
async fn agent_shell_reads_token_again_once() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let rev1 = Uuid::now_v7().to_string();
    let valid = "good-agent-token";
    mount_ops_space(&fake).await;
    mount_reread_routes(&fake, valid).await;

    let propose = [
        "context",
        "propose",
        "--space",
        "ops",
        "--revision",
        &rev1,
        "--text",
        "Retry write",
        "--json",
    ];
    let scope = (agent_id.as_str(), "ops");
    let mcp_url = fake_mcp_url(&fake);

    let e_a = script_pointer(&fake.home, &mcp_url, "ra", scope, (valid, "None"));
    assert_reread_login_required(&fake.home, &e_a, &propose, SENTENCE_B).await;
    let other = format!("'{}'", Uuid::now_v7());
    let e_b = script_pointer(&fake.home, &mcp_url, "rb", scope, (valid, &other));
    assert_reread_login_required(&fake.home, &e_b, &propose, SENTENCE_C).await;
    let same = format!("'{agent_id}'");
    let e_c = script_pointer(&fake.home, &mcp_url, "rc", scope, ("bad-2", &same));
    assert_reread_login_required(&fake.home, &e_c, &propose, SENTENCE_A).await;
    assert_eq!(
        fs::read_to_string(fake.home.directory.path().join("cnt-rc")).unwrap(),
        "2"
    );

    let codex = Uuid::now_v7().to_string();
    let e_e = script_pointer(&fake.home, &mcp_url, &codex, scope, ("bad-2", &same));
    write_codex_pointer(&fake.home, &codex, &into_codex_pointer(&e_e).to_string());
    assert_reread_login_required(&fake.home, &codex_shell(&codex), &propose, CODEX_SENTENCE_A)
        .await;

    let e_d = script_pointer(&fake.home, &mcp_url, "rd", scope, (valid, &same));
    assert_success(&run_shell(&fake.home, &e_d, &propose).await);
}

async fn mount_reread_routes(fake: &FakeServer, valid: &str) {
    use wiremock::matchers::header;
    let space_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}/spaces/ops", fake.namespace_id))
    );
    for token in ["bad-1", "bad-2"] {
        Mock::given(method("POST"))
            .and(path(format!("{space_path}/personal-context/proposals")))
            .and(header("authorization", format!("Bearer {token}")))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "code": "auth.unauthorized", "status": 401, "exit_code": 3, "detail": "Unauthorized."
            })))
            .mount(&fake.server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path(format!("{space_path}/personal-context/proposals")))
        .and(header("authorization", format!("Bearer {valid}")))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_json(json!({"outcome": "done", "id": Uuid::now_v7()})),
        )
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn agent_shell_acts_in_its_chats_organization_when_two_are_connected() {
    let (team, other) = (FakeServer::start().await, FakeServer::start().await);
    let (team_url, other_url) = (fake_mcp_url(&team), fake_mcp_url(&other));
    let (id_harbor, id_tern) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    mount_agent_status(&team, &id_harbor, "Harbor").await;
    mount_agent_status(&other, &id_tern, "Tern").await;

    let work = team.home.directory.path();
    let tool = ClaudeTool::new(work, "two", &team_url, work);
    tool.write_credentials("harbor-tok");
    tool.write_choice(Some(&id_harbor), Some("ops"));
    let first = tool.start_session("one").await;
    tool.connect(&[("lorebay-team", &team_url), ("lorebay-other", &other_url)]);
    tool.write_sign_ins(&[
        ("lorebay-team", &team_url, "harbor-tok"),
        ("lorebay-other", &other_url, "tern-tok"),
    ]);
    tool.write_choice(Some(&id_tern), Some("ops"));
    let second = tool.start_session("two").await;
    let none = tool.start("forked", "fork").await;

    for (fake, env, agent) in [(&team, &first, "Harbor"), (&other, &second, "Tern")] {
        let status = run_shell(&fake.home, env, &["status", "--json"]).await;
        assert_success(&status);
        assert_eq!(body(&status)["sign_in"]["agent"]["name"], agent);
    }
    let refused = run_shell(&team.home, &none, &["status", "--json"]).await;
    let detail = &assert_json_error(&refused, 3, "cli.login_required")["detail"];
    assert_eq!(*detail, SENTENCE_C);
}

#[tokio::test]
async fn agent_shell_refuses_broken_pointer() {
    let fake = FakeServer::start().await;
    let cmd = [
        "request",
        "create",
        "p.md",
        "--space",
        "ops",
        "--summary",
        "S",
        "--content",
        "C",
        "--json",
    ];
    let mcp_url = fake_mcp_url(&fake);
    let answer = json!({"session": "s", "access_token": "t", "agent_id": Uuid::now_v7()});
    let answering = json!(["echo", answer.to_string()]);
    let valid_id = &fake.namespace_id;
    let rows: Vec<Vec<(String, String)>> = vec![
        vec![("LOREBAY_AGENT_SHELL".into(), String::new()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), "{bad".into()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"codex","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":"127.0.0.1/mcp/team","session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/team", fake.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/team/not-an-id", fake.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":format!("{}/mcp/Bad_Slug/{valid_id}", fake.url),"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "other".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into()), ("CODEX_SESSION_ID".into(), "c".into())],
        vec![("LOREBAY_AGENT_SHELL".into(), json!({"tool":"claude-code","server":mcp_url,"session":"s","command":answering}).to_string()), ("CLAUDE_CODE_SESSION_ID".into(), "s".into()), ("ANTIGRAVITY_ROOT_CONVERSATION_ID".into(), "a".into())],
    ];
    for mut env in rows {
        env.push(("PATH".into(), search_path()));
        let err = assert_json_error(
            &run_shell(&fake.home, &env, &cmd).await,
            3,
            "cli.login_required",
        );
        assert_eq!(err["detail"], SENTENCE_C);
    }
}

#[tokio::test]
async fn agent_shell_refuses_pointer_file_others_can_read() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let mcp_url = fake_mcp_url(&fake);
    let env = start_codex_session(&fake.home, &mcp_url, "quill-tok", (&agent_id, "ops")).await;
    let file = codex_pointer_file(&fake.home, &env[0].1);
    fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();

    let refused = run_shell(&fake.home, &env, &["status", "--json"]).await;

    assert_json_error(&refused, 3, "cli.login_required");
}

#[tokio::test]
async fn agent_shell_refuses_answer_for_another_session() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let code = format!(
        "import json; print(json.dumps({{'session':'wrong','access_token':'tok','agent_id':{agent_id:?},'space':None}}))"
    );
    let mcp_url = fake_mcp_url(&fake);
    let env = pointer_with_script(&fake.home, &mcp_url, "other", &code);
    let cmd = [
        "request",
        "create",
        "p.md",
        "--space",
        "ops",
        "--summary",
        "S",
        "--content",
        "C",
        "--json",
    ];

    let refused = run_shell(&fake.home, &env, &cmd).await;

    assert_json_error(&refused, 3, "cli.login_required");
}

#[tokio::test]
async fn agent_shell_ignores_person_credentials() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let rev1 = Uuid::now_v7().to_string();
    mount_agent_status(&fake, &agent_id, "Harbor").await;
    mount_ops_space(&fake).await;
    let space_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}/spaces/ops", fake.namespace_id))
    );
    fake.mount_json(
        "POST",
        &format!("{space_path}/personal-context/proposals"),
        201,
        json!({"outcome": "done"}),
    )
    .await;
    let env = fake_agent_shell(
        &fake,
        Some("tok"),
        (Some(&agent_id), Some("ops")),
        "corrupt",
    )
    .await;
    fs::write(fake.home.home().join(CREDENTIALS_FILE), "{corrupt").unwrap();
    assert_success(&run_shell(&fake.home, &env, &["status"]).await);
    assert_success(
        &run_shell(
            &fake.home,
            &env,
            &[
                "context",
                "propose",
                "--space",
                "ops",
                "--revision",
                &rev1,
                "--text",
                "Ok",
            ],
        )
        .await,
    );
}

#[tokio::test]
async fn agent_shell_runs_as_agent_in_codex_shell() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let rev1 = Uuid::now_v7().to_string();
    mount_agent_status(&fake, &agent_id, "Quill").await;
    mount_ops_space(&fake).await;
    let space_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}/spaces/ops", fake.namespace_id))
    );
    fake.mount_json(
        "POST",
        &format!("{space_path}/personal-context/proposals"),
        201,
        json!({"outcome": "done"}),
    )
    .await;
    let mcp_url = fake_mcp_url(&fake);
    let env = start_codex_session(&fake.home, &mcp_url, "quill-tok", (&agent_id, "ops")).await;

    let status = run_shell(&fake.home, &env, &["status"]).await;
    assert_success(&status);
    let line = String::from_utf8_lossy(&status.stdout);
    let signed_in = format!("Signed in as Quill (Codex) for {} in ", fake.username);
    assert!(line.contains(&signed_in), "{line}");
    assert!(line.ends_with(" · through Codex's connection\n"), "{line}");
    let status = run_shell(&fake.home, &env, &["status", "--json"]).await;
    assert_eq!(body(&status)["sign_in"]["tool"], "codex");

    assert_success(
        &run_shell(
            &fake.home,
            &env,
            &[
                "context",
                "propose",
                "--space",
                "ops",
                "--revision",
                &rev1,
                "--text",
                "Agent note",
            ],
        )
        .await,
    );

    let login = run_shell(
        &fake.home,
        &env,
        &["login", "--server", &fake.url, "--json"],
    )
    .await;
    assert_eq!(
        assert_json_error(&login, 1, "caller.person_only")["detail"],
        format!(
            "This shell runs as Quill (Codex) for {}, through Codex's connection. Agents sign in only as themselves.",
            fake.username
        )
    );
}

#[tokio::test]
async fn agent_shell_runs_as_agent_in_antigravity_shell() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    mount_agent_status(&fake, &agent_id, "Quill").await;
    let mcp_url = fake_mcp_url(&fake);
    let env =
        start_antigravity_session(&fake.home, &mcp_url, "quill-tok", (&agent_id, "ops")).await;

    let status = run_shell(&fake.home, &env, &["status"]).await;

    assert_success(&status);
    let line = String::from_utf8_lossy(&status.stdout);
    let signed_in = format!("Signed in as Quill (Antigravity) for {} in ", fake.username);
    assert!(line.contains(&signed_in), "{line}");
    assert!(
        line.ends_with(" · through Antigravity's connection\n"),
        "{line}"
    );
}

#[tokio::test]
async fn task_start_create_claim_change_as_agent() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), choice, "task-work").await;
    let start = ["task", "start", "--title", "Refund letter"];
    let start = [&start[..], &["--space", &space]].concat();
    let started = run_shell(&server.cli_home, &env, &start).await;
    assert_success(&started);
    let text = String::from_utf8_lossy(&started.stdout);
    assert!(text.contains("Key: T-1\n"), "{text}");
    assert!(text.contains("Claim lapses at: "), "{text}");
    let list = server
        .run(&["task", "list", "--space", &space, "--json"])
        .await;
    assert_eq!(list_items(&list)[0]["state"], "working");
    let create = [
        "task",
        "create",
        "--parent",
        "T-1",
        "--title",
        "Check amount",
    ];
    let create = [&create[..], &["--brief", "Confirm the refund amount."]].concat();
    assert_success(&run_shell(&server.cli_home, &env, &create).await);
    let shown = run_shell(&server.cli_home, &env, &["task", "show", "T-2", "--json"]).await;
    let child = body(&shown);
    assert_eq!(child["state"], "planned");
    assert_eq!(child["parent"]["key"], "T-1");
    assert_eq!(child["brief"], "Confirm the refund amount.");
    let claimed = run_shell(&server.cli_home, &env, &["task", "claim", "T-2"]).await;
    assert_success(&claimed);
    let text = String::from_utf8_lossy(&claimed.stdout);
    assert!(text.contains("State: working\n"), "{text}");
    assert!(text.contains("Holder: Harbor\n"), "{text}");
    let file = server.cli_home.directory.path().join("result.json");
    fs::write(
        &file,
        json!({"result":{"headline":"Amount confirmed"}}).to_string(),
    )
    .unwrap();
    let change = ["task", "change", "T-1", "--title", "Refund letter v2"];
    let change = [&change[..], &["--body-file", file.to_str().unwrap()]].concat();
    assert_success(&run_shell(&server.cli_home, &env, &change).await);
    let shown = run_shell(&server.cli_home, &env, &["task", "show", "T-1", "--json"]).await;
    assert_eq!(body(&shown)["title"], "Refund letter v2");
    assert_eq!(body(&shown)["result"]["headline"], "Amount confirmed");
    for command in [&start[..], &["task", "claim", "T-2", "--space", &space]] {
        let refused = server.run(command).await;
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let text = String::from_utf8_lossy(&refused.stderr);
        assert!(
            text.contains("Only agents start and claim tasks. Ask your agent to start it."),
            "{text}"
        );
    }
}

#[tokio::test]
async fn agent_shell_person_add_raises_approval() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "POST",
        &format!("{ns_path}/people"),
        202,
        json!({"outcome": "waiting", "request": {"short_link": format!("{}/r/add1", fake.url)}}),
    )
    .await;
    let env = fake_agent_shell(
        &fake,
        Some("tok"),
        (Some(&agent_id), Some("ops")),
        "person-add",
    )
    .await;
    let asked = run_shell(
        &fake.home,
        &env,
        &["person", "add", "Lee Park", "--username", "lee", "--json"],
    )
    .await;
    assert_eq!(asked.status.code(), Some(5), "{asked:?}");
    assert_eq!(body(&asked)["outcome"], "waiting", "{asked:?}");
}

#[tokio::test]
async fn person_remove_waits_for_person_in_agent_shell() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let person_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let waiting =
        json!({"outcome": "waiting", "request": {"short_link": format!("{}/r/chg1", fake.url)}});
    fake.mount_json(
        "DELETE",
        &format!("{ns_path}/people/{person_id}"),
        202,
        waiting.clone(),
    )
    .await;
    fake.mount_json(
        "PATCH",
        &format!("{ns_path}/people/{person_id}"),
        202,
        waiting,
    )
    .await;
    let env = fake_agent_shell(
        &fake,
        Some("tok"),
        (Some(&agent_id), Some("ops")),
        "person-change",
    )
    .await;
    for command in [
        vec!["person", "remove", "--id", &person_id, "--json"],
        vec!["person", "change", &person_id, "--name", "Robert", "--json"],
    ] {
        let asked = run_shell(&fake.home, &env, &command).await;
        assert_eq!(asked.status.code(), Some(5), "{asked:?}");
        let answer = body(&asked);
        assert_eq!(answer["outcome"], "waiting");
        assert!(answer["request"]["short_link"].is_string(), "{answer}");
    }
}

#[tokio::test]
async fn agent_shell_respects_timeout_and_output_env_bounds() {
    let fake = FakeServer::start().await;
    let mcp_url = fake_mcp_url(&fake);
    let fifo = fake.home.home().join("hold.pipe");
    fs::create_dir_all(fake.home.home()).unwrap();
    assert!(
        StdCommand::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let _hold = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .unwrap();
    let hung = json!({
        "tool": "claude-code",
        "server": mcp_url,
        "session": "s",
        "command": ["sh", "-c", "exec cat \"$1\"", "sh", fifo.to_string_lossy()],
    })
    .to_string();
    let timed_out = timeout(
        WAIT,
        fake.cli(&["agent", "list", "--json"])
            .env("LOREBAY_AGENT_SHELL", hung)
            .env("CLAUDE_CODE_SESSION_ID", "s")
            .env("LOREBAY_AGENT_SHELL_TIMEOUT", "100ms")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_json_error(&timed_out, 3, "cli.login_required");
    drop(_hold);

    let large_cmd = "printf '{\"session\":\"s\",\"access_token\":\"tok\",\"agent_id\":\"00000000-0000-0000-0000-000000000000\",\"pad\":\"%1200s\"}' ''";
    let large = json!({"tool":"claude-code","server":mcp_url,"session":"s","command":["sh","-c",large_cmd]}).to_string();
    let capped = fake
        .cli(&["agent", "list", "--json"])
        .env("LOREBAY_AGENT_SHELL", large)
        .env("CLAUDE_CODE_SESSION_ID", "s")
        .env("LOREBAY_AGENT_SHELL_OUTPUT", "1KiB")
        .output()
        .await
        .unwrap();
    assert_json_error(&capped, 3, "cli.login_required");
}
