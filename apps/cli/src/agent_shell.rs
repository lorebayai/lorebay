use std::env;
use std::io;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use lorebay_types::Secret;
use reqwest::Method;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::commands::api_path;
use crate::constants::{AGENT_SHELL_ENV, CALLER_PERSON_ONLY, CLI_LOGIN_REQUIRED, NAMESPACES};
use crate::credentials::{Bases, Credential, Session, SignIn, Store};
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http, allowed, invalid_response};
use crate::output::Outcome;

#[derive(Clone, Debug)]
pub(crate) struct AgentShell {
    pub id: Uuid,
    pub session: String,
    pub pointer_namespace: String,
    pub space: Option<String>,
    pub tool: String,
    pub bases: Bases,
    pub surfaces: Vec<String>,
    pub discovery: Discovery,
    command: Vec<String>,
    token_state: Arc<Mutex<AgentTokenState>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentNames {
    pub agent: String,
    pub sponsor_id: String,
    pub sponsor_name: String,
}

#[derive(Debug)]
struct AgentTokenState {
    token: Secret<String>,
    refreshed: bool,
}

#[derive(Deserialize)]
struct Pointer {
    tool: String,
    server: String,
    session: String,
    command: Vec<String>,
}

#[derive(Deserialize)]
struct CommandAnswer {
    session: String,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    space: Option<String>,
}

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const CLAUDE_CODE_TOOL: &str = "claude-code";
const SENTENCE_A: &str = "Lorebay access through Claude Code has expired. Make one Lorebay call through MCP, then run this command again.";
const SENTENCE_B: &str = "This session has no Lorebay agent yet. Call get_session_start through MCP, then run this command again.";
const SENTENCE_C: &str = "This shell can't use its tool's Lorebay connection. Use MCP for this command, or start a new session.";

pub(crate) fn sentence_a() -> Failure {
    Failure::local(CLI_LOGIN_REQUIRED, SENTENCE_A)
}

pub(crate) fn sentence_b() -> Failure {
    Failure::local(CLI_LOGIN_REQUIRED, SENTENCE_B)
}

pub(crate) fn sentence_c() -> Failure {
    Failure::local(CLI_LOGIN_REQUIRED, SENTENCE_C)
}

pub(crate) async fn from_environment() -> Result<Option<AgentShell>> {
    let Some(raw) = env::var_os(AGENT_SHELL_ENV) else {
        return Ok(None);
    };
    let text = raw.to_str().ok_or_else(sentence_c)?;
    let pointer: Pointer = serde_json::from_str(text).map_err(|_| sentence_c())?;
    if pointer.tool != CLAUDE_CODE_TOOL {
        return Err(sentence_c());
    }
    let pointer_namespace = parse_server_namespace(&pointer.server)?;
    if pointer.session.is_empty()
        || env::var("CLAUDE_CODE_SESSION_ID").ok().as_deref() != Some(pointer.session.as_str())
        || env::var_os("CODEX_SESSION_ID").is_some_and(|value| !value.is_empty())
    {
        return Err(sentence_c());
    }
    let (token, agent_id, space) = read_command_answer(&pointer.command, &pointer.session).await?;
    let discovery = Http::new()?.discover(&pointer.server).await?;
    verify_mcp_base(&discovery.bases.mcp, &pointer_namespace, &pointer.server)?;
    Ok(Some(AgentShell {
        id: agent_id,
        session: pointer.session,
        pointer_namespace,
        space,
        tool: pointer.tool,
        bases: discovery.bases.clone(),
        surfaces: discovery.surfaces.clone(),
        discovery,
        command: pointer.command,
        token_state: Arc::new(Mutex::new(AgentTokenState {
            token,
            refreshed: false,
        })),
    }))
}

impl AgentShell {
    pub(crate) fn sign_in(&self, namespace: String) -> SignIn {
        SignIn::builder()
            .id(self.id)
            .namespace(namespace)
            .surfaces(self.surfaces.clone())
            .bases(self.bases.clone())
            .credential(Credential::Agent(self.clone()))
            .build()
    }

    pub(crate) async fn token(&self) -> Secret<String> {
        self.token_state.lock().await.token.clone()
    }

    pub(crate) async fn refresh_token(&self) -> Result<Secret<String>> {
        let mut state = self.token_state.lock().await;
        if state.refreshed {
            return Err(sentence_a());
        }
        state.refreshed = true;
        let (new_token, new_agent_id, _) =
            read_command_answer(&self.command, &self.session).await?;
        if new_agent_id != self.id {
            return Err(sentence_c());
        }
        if new_token.expose() == state.token.expose() {
            return Err(sentence_a());
        }
        state.token = new_token.clone();
        Ok(new_token)
    }

    pub(crate) fn tool_names(&self) -> (&'static str, &'static str) {
        ("Claude", "Claude Code")
    }
}

pub(crate) async fn read_names(store: &Store, agent: &AgentShell) -> Result<AgentNames> {
    let session = Session::builder()
        .store(store.clone())
        .sign_in(agent.sign_in(agent.pointer_namespace.clone()))
        .build();
    let base = api_path(&[NAMESPACES, &agent.pointer_namespace, "session-start"])?;
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("check", "true")
        .append_pair("agent_id", &agent.id.to_string())
        .finish();
    let body = Http::new()?
        .authorized(&session, Method::GET, &format!("{base}?{query}"), None)
        .await?;
    Ok(AgentNames::builder()
        .agent(required_str(&body["agent"], "name")?)
        .sponsor_id(required_str(&body["sponsor"], "id")?)
        .sponsor_name(required_str(&body["sponsor"], "name")?)
        .build())
}

pub(crate) async fn refuse_login(store: &Store, agent: &AgentShell) -> Result<Outcome> {
    let names = read_names(store, agent).await?;
    let (tool_short, tool_long) = agent.tool_names();
    Err(Failure::local(
        CALLER_PERSON_ONLY,
        format!(
            "This shell runs as {} ({tool_short}) for {}, through {tool_long}'s connection. Agents sign in only as themselves.",
            names.agent, names.sponsor_name
        ),
    ))
}

pub(crate) async fn refuse_person_only(
    store: &Store,
    agent: &AgentShell,
    command: &str,
) -> Result<Outcome> {
    let names = read_names(store, agent).await?;
    Err(Failure::local(
        CALLER_PERSON_ONLY,
        format!(
            "lorebay {command} runs only as a person. Ask {} to run it from their own CLI sign-in.",
            names.sponsor_name
        ),
    ))
}

fn required_str(value: &Value, field: &str) -> Result<String> {
    value[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(invalid_response)
}

fn parse_server_namespace(server: &str) -> Result<String> {
    let url = Url::parse(server).map_err(|_| sentence_c())?;
    if !allowed(&url) {
        return Err(sentence_c());
    }
    url.path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .ok_or_else(sentence_c)
}

fn verify_mcp_base(mcp_base: &str, namespace: &str, pointer_server: &str) -> Result<()> {
    let expected = Url::parse(&format!("{}/{namespace}", mcp_base.trim_end_matches('/')))
        .map_err(|_| sentence_c())?;
    let actual = Url::parse(pointer_server.trim_end_matches('/')).map_err(|_| sentence_c())?;
    if expected != actual {
        return Err(sentence_c());
    }
    Ok(())
}

async fn read_command_answer(
    command: &[String],
    expected_session: &str,
) -> Result<(Secret<String>, Uuid, Option<String>)> {
    let Some((program, args)) = command.split_first().filter(|(prog, _)| !prog.is_empty()) else {
        return Err(sentence_c());
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| sentence_c())?;
    let mut stdout = child.stdout.take().ok_or_else(sentence_c)?;
    let (status, buffer) = timeout(COMMAND_TIMEOUT, async {
        let mut buffer = Vec::new();
        (&mut stdout)
            .take((MAX_OUTPUT_BYTES + 1) as u64)
            .read_to_end(&mut buffer)
            .await?;
        if buffer.len() > MAX_OUTPUT_BYTES {
            return Ok(None);
        }
        let status = child.wait().await?;
        Ok::<_, io::Error>(Some((status, buffer)))
    })
    .await
    .map_err(|_| sentence_c())?
    .map_err(|_| sentence_c())?
    .ok_or_else(sentence_c)?;
    if !status.success() {
        return Err(sentence_c());
    }
    let answer: CommandAnswer = serde_json::from_slice(&buffer).map_err(|_| sentence_c())?;
    if answer.session != expected_session {
        return Err(sentence_c());
    }
    let token = answer
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or_else(sentence_c)?;
    let agent_id = answer
        .agent_id
        .filter(|id| !id.is_empty())
        .ok_or_else(sentence_b)?;
    let agent_id = Uuid::parse_str(&agent_id).map_err(|_| sentence_c())?;
    let space = answer.space.filter(|space| !space.is_empty());
    Ok((Secret::from(token), agent_id, space))
}
