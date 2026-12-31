use std::env;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use lorebay_types::{Reference, Secret};
use reqwest::Method;
use rustix::fs::{FileType, Mode, OFlags, fstat, open, openat};
use rustix::io::Errno;
use rustix::process::geteuid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::addressing::valid_username;
use crate::cli_env::{CliEnv, ResolvedLimits};
use crate::commands::api_path;
use crate::constants::{
    AGENT_SHELL_ENV, AGENT_SHELLS_DIR, ANTIGRAVITY_SESSION_ENV, CALLER_PERSON_ONLY,
    CLAUDE_SESSION_ENV, CLI_LOGIN_REQUIRED, CODEX_SESSION_ENV, HOME_FOLDER, NAMESPACES,
    RUN_CREDENTIAL_ENV, WEB_SURFACE,
};
use crate::credentials::{Bases, Credential, Session, SignIn, Store};
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http, allowed, invalid_response};
use crate::output::Outcome;
use crate::unattended_run::{self, Run};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Tool {
    Antigravity,
    ClaudeCode,
    Codex,
}

impl Tool {
    pub(crate) fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Antigravity => ("Antigravity", "Antigravity"),
            Self::ClaudeCode => ("Claude", "Claude Code"),
            Self::Codex => ("Codex", "Codex"),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Pointer {
    tool: Tool,
    server: String,
    session: String,
    command: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentShell {
    pub id: Uuid,
    /// The slug in the tool's address, which a rename can leave behind.
    pub pointer_namespace: String,
    pub pointer_id: String,
    pub space: Option<String>,
    pub bases: Bases,
    pub surfaces: Vec<String>,
    pub discovery: Discovery,
    pub source: Source,
    pub env: CliEnv,
    token_state: Arc<Mutex<AgentTokenState>>,
}

/// Where the agent's sign-in came from.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    Run(Run),
    Shell(Shell),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Shell {
    pub tool: Tool,
    session: String,
    command: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentNames {
    pub agent: String,
    pub sponsor_id: String,
    pub sponsor_name: String,
}

#[derive(Debug)]
pub(crate) struct AgentTokenState {
    token: Secret<String>,
    refreshed: bool,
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

const TOOL_SESSION_ENVS: [(Tool, &str); 3] = [
    (Tool::Antigravity, ANTIGRAVITY_SESSION_ENV),
    (Tool::ClaudeCode, CLAUDE_SESSION_ENV),
    (Tool::Codex, CODEX_SESSION_ENV),
];
const MAX_POINTER_BYTES: usize = 64 * 1024;
const SENTENCE_B: &str = "This session has no Lorebay agent yet. Call get_session_start through MCP, then run this command again.";
const SENTENCE_C: &str = "This shell can't use its tool's Lorebay connection. Use MCP for this command, or start a new session.";

pub(crate) fn sentence_a(tool: Tool) -> Failure {
    let (_, tool_long) = tool.names();
    Failure::local(
        CLI_LOGIN_REQUIRED,
        format!(
            "Lorebay access through {tool_long} has expired. Make one Lorebay call through MCP, then run this command again."
        ),
    )
}

pub(crate) fn sentence_b() -> Failure {
    Failure::local(CLI_LOGIN_REQUIRED, SENTENCE_B)
}

pub(crate) fn sentence_c() -> Failure {
    Failure::local(CLI_LOGIN_REQUIRED, SENTENCE_C)
}

// `None` means no agent's sign-in is present, so the person acts.
pub(crate) fn read_pointer() -> Result<Option<Pointer>> {
    let pointer = match env::var_os(AGENT_SHELL_ENV) {
        Some(raw) => Some(parse_environment_pointer(&raw)?),
        None => read_file_pointer()?,
    };
    // A tool started from another tool's shell keeps both sessions, so neither sign-in is surely its own.
    if pointer.is_some() && has_several_sessions() {
        return Err(sentence_c());
    }
    Ok(pointer)
}

pub(crate) async fn from_environment(env: CliEnv) -> Result<Option<AgentShell>> {
    // A run's credential comes before an agent's shell and every saved sign-in, broken or not.
    if let Some(credential) = env::var_os(RUN_CREDENTIAL_ENV) {
        return unattended_run::sign_in(&credential, env).await.map(Some);
    }
    let Some(pointer) = read_pointer()? else {
        return Ok(None);
    };
    let (pointer_namespace, pointer_id) = parse_server_namespace(&pointer.server)?;
    let (token, agent_id, space) =
        read_command_answer(&pointer.command, &pointer.session, env).await?;
    let discovery = Http::default_for(env)?.discover(&pointer.server).await?;
    verify_mcp_base(
        &discovery.bases.mcp,
        &pointer_namespace,
        &pointer_id,
        &pointer.server,
    )?;
    let shell = Shell::builder()
        .tool(pointer.tool)
        .session(pointer.session)
        .command(pointer.command)
        .build();
    Ok(Some(
        AgentShell::builder()
            .id(agent_id)
            .pointer_namespace(pointer_namespace)
            .pointer_id(pointer_id)
            .space(space)
            .bases(discovery.bases.clone())
            .surfaces(discovery.surfaces.clone())
            .discovery(discovery)
            .source(Source::Shell(shell))
            .env(env)
            .token_state(AgentTokenState::shared(token))
            .build(),
    ))
}

impl AgentShell {
    pub(crate) fn limits(&self) -> ResolvedLimits {
        self.discovery.resolved_limits()
    }
    pub(crate) fn sign_in(&self, namespace: String) -> SignIn {
        SignIn::builder()
            .id(self.id)
            .namespace(namespace)
            .slug(&self.pointer_namespace)
            .surfaces(self.surfaces.clone())
            .bases(self.bases.clone())
            .credential(Credential::Agent(self.clone()))
            .build()
    }

    /// Whether `name` is the ID or the slug in the tool's address.
    pub(crate) fn is_named(&self, name: &str) -> bool {
        name == self.pointer_id || name == self.pointer_namespace
    }

    pub(crate) async fn token(&self) -> Secret<String> {
        self.token_state.lock().await.token.clone()
    }

    /// The `Lorebay-Session` header; a run sends none, so its sign-in is its one Session.
    pub(crate) fn session(&self) -> Option<&str> {
        match &self.source {
            Source::Run(_) => None,
            Source::Shell(shell) => Some(&shell.session),
        }
    }

    /// What a command says once a new access token didn't help.
    pub(crate) fn ended(&self) -> Failure {
        match &self.source {
            Source::Run(_) => unattended_run::ended(),
            Source::Shell(shell) => sentence_a(shell.tool),
        }
    }

    pub(crate) async fn refresh_token(&self) -> Result<Secret<String>> {
        let mut state = self.token_state.lock().await;
        if state.refreshed {
            return Err(self.ended());
        }
        state.refreshed = true;
        let new_token = match &self.source {
            Source::Run(run) => {
                run.grant
                    .access_token(&Http::for_agent(self.env, self)?)
                    .await?
            }
            Source::Shell(shell) => shell.reread(self.id, &state.token, self.env).await?,
        };
        state.token = new_token.clone();
        Ok(new_token)
    }
}

impl AgentTokenState {
    pub(crate) fn shared(token: Secret<String>) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            token,
            refreshed: false,
        }))
    }
}

impl Shell {
    async fn reread(
        &self,
        agent: Uuid,
        refused: &Secret<String>,
        env: CliEnv,
    ) -> Result<Secret<String>> {
        let (token, agent_id, _) = read_command_answer(&self.command, &self.session, env).await?;
        if agent_id != agent {
            return Err(sentence_c());
        }
        if token.expose() == refused.expose() {
            return Err(sentence_a(self.tool));
        }
        Ok(token)
    }
}

pub(crate) async fn read_names(store: &Store, agent: &AgentShell) -> Result<AgentNames> {
    if let Source::Run(run) = &agent.source {
        return Ok(run.names.clone());
    }
    let session = Session::builder()
        .store(store.clone())
        .sign_in(agent.sign_in(agent.pointer_id.clone()))
        .build();
    let base = api_path(&[NAMESPACES, &agent.pointer_id, "session-start"])?;
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("check", "true")
        .append_pair("agent_id", &agent.id.to_string())
        .finish();
    let body = Http::for_agent(store.env, agent)?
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
    let signed_in = match &agent.source {
        Source::Run(_) => format!(
            "{} for {}, through an unattended run's sign-in",
            names.agent, names.sponsor_name
        ),
        Source::Shell(shell) => {
            let (tool_short, tool_long) = shell.tool.names();
            format!(
                "{} ({tool_short}) for {}, through {tool_long}'s connection",
                names.agent, names.sponsor_name
            )
        }
    };
    Err(Failure::local(
        CALLER_PERSON_ONLY,
        format!("This shell runs as {signed_in}. Agents sign in only as themselves."),
    ))
}

pub(crate) async fn refuse_person_only(
    store: &Store,
    agent: &AgentShell,
    command: &str,
    web_page: Option<&str>,
) -> Result<Outcome> {
    let mut detail = format!("lorebay {command} runs only as a person.");
    let web = agent.bases.web.trim_end_matches('/');
    let served = !web.is_empty() && agent.surfaces.iter().any(|name| name == WEB_SURFACE);
    if let Some(page) = web_page.filter(|_| served) {
        let name = read_names(store, agent).await?.sponsor_name;
        detail = format!("{detail} {name} can do this in Lorebay: {web}{page}.");
    }
    Err(Failure::local(CALLER_PERSON_ONLY, detail))
}

fn parse_environment_pointer(raw: &OsStr) -> Result<Pointer> {
    let pointer: Pointer = raw
        .to_str()
        .and_then(|text| serde_json::from_str(text).ok())
        .ok_or_else(sentence_c)?;
    if pointer.tool != Tool::ClaudeCode
        || pointer.session.is_empty()
        || env::var(CLAUDE_SESSION_ENV).ok().as_deref() != Some(pointer.session.as_str())
    {
        return Err(sentence_c());
    }
    Ok(pointer)
}

fn read_file_pointer() -> Result<Option<Pointer>> {
    TOOL_SESSION_ENVS
        .into_iter()
        // Claude Code hands its pointer over in the environment, never in a file.
        .filter(|(tool, _)| *tool != Tool::ClaudeCode)
        .find_map(|(tool, variable)| read_session_file(tool, variable).transpose())
        .transpose()
}

fn read_session_file(tool: Tool, variable: &str) -> Result<Option<Pointer>> {
    let Some(raw) = env::var_os(variable).filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    // The ID names a file, so only the form the tool sets is taken.
    let session = raw
        .to_str()
        .filter(|id| Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == *id))
        .ok_or_else(sentence_c)?;
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or_else(sentence_c)?;
    let folder = PathBuf::from(home).join(HOME_FOLDER).join(AGENT_SHELLS_DIR);
    let Some(bytes) = read_private_file(&folder, &format!("{session}.json"))? else {
        return Ok(None);
    };
    let pointer: Pointer = serde_json::from_slice(&bytes).map_err(|_| sentence_c())?;
    if pointer.tool != tool || pointer.session != session {
        return Err(sentence_c());
    }
    Ok(Some(pointer))
}

fn has_several_sessions() -> bool {
    TOOL_SESSION_ENVS
        .iter()
        .filter(|(_, variable)| env::var_os(variable).is_some_and(|id| !id.is_empty()))
        .count()
        > 1
}

// The file names a command to run, so only the person may have written the folder and the file.
fn read_private_file(folder: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = match open(folder, flags | OFlags::DIRECTORY, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(None),
        opened => opened.map_err(|_| sentence_c())?,
    };
    check_private(&folder, FileType::Directory)?;
    // `NONBLOCK` keeps a FIFO from blocking the open.
    let file = match openat(&folder, name, flags | OFlags::NONBLOCK, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(None),
        opened => opened.map_err(|_| sentence_c())?,
    };
    check_private(&file, FileType::RegularFile)?;
    let mut buffer = Vec::new();
    File::from(file)
        .take((MAX_POINTER_BYTES + 1) as u64)
        .read_to_end(&mut buffer)
        .map_err(|_| sentence_c())?;
    if buffer.len() > MAX_POINTER_BYTES {
        return Err(sentence_c());
    }
    Ok(Some(buffer))
}

fn check_private(handle: &OwnedFd, expected: FileType) -> Result<()> {
    let stat = fstat(handle).map_err(|_| sentence_c())?;
    if FileType::from_raw_mode(stat.st_mode) != expected
        || stat.st_uid != geteuid().as_raw()
        || stat.st_mode & 0o077 != 0
    {
        return Err(sentence_c());
    }
    Ok(())
}

fn required_str(value: &Value, field: &str) -> Result<String> {
    value[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(invalid_response)
}

fn parse_server_namespace(server: &str) -> Result<(String, String)> {
    let url = Url::parse(server).map_err(|_| sentence_c())?;
    if !allowed(&url) {
        return Err(sentence_c());
    }
    let trimmed = url.path().trim_end_matches('/');
    let (prefix, id) = trimmed.rsplit_once('/').ok_or_else(sentence_c)?;
    let (_, slug) = prefix.rsplit_once('/').ok_or_else(sentence_c)?;
    if !valid_username(slug) || !matches!(Reference::parse(id), Reference::Id(_)) {
        return Err(sentence_c());
    }
    Ok((slug.to_owned(), id.to_owned()))
}

fn verify_mcp_base(mcp_base: &str, slug: &str, id: &str, pointer_server: &str) -> Result<()> {
    let expected = Url::parse(&format!("{}/{slug}/{id}", mcp_base.trim_end_matches('/')))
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
    env: CliEnv,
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
    let max_output = env.agent_shell_output;
    let (status, buffer) = timeout(env.agent_shell_timeout, async {
        let mut buffer = Vec::new();
        (&mut stdout)
            .take((max_output + 1) as u64)
            .read_to_end(&mut buffer)
            .await?;
        if buffer.len() > max_output {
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
