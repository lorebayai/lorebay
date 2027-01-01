use std::collections::BTreeMap;
use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lorebay_types::{Secret, now_millis as types_now_millis, sha256_hex};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tokio::sync::Mutex as RefreshMutex;
use tokio::time::{Instant, sleep};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::agent_shell::AgentShell;
use crate::cli_env::{CliEnv, DEFAULT_WRITE_REPLAY_MS, DiscoveryLimits, ResolvedLimits};
use crate::constants::{
    AGENTS_DIR, AGENTS_FILE, AGENTS_LOCK, CLI_CREDENTIALS, CLI_LOGIN_REQUIRED, CLI_TIMEOUT,
    CLI_USAGE, CREDENTIALS_FILE, CREDENTIALS_LOCK, HOME_FOLDER,
};
use crate::http::{DiscoveredCommand, Http};
use crate::personal_token::PersonalToken;

use crate::error::{Failure, Result};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Bases {
    pub web: String,
    pub api: String,
    pub mcp: String,
    pub previews: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SavedState {
    #[serde(default)]
    #[builder(default = Vec::new())]
    pub pending: Vec<PendingWrite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub private_pending: Vec<PrivatePendingWrite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub spaces: Vec<CachedSpace>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[builder(default = BTreeMap::new())]
    pub reviewed_proposals: BTreeMap<Uuid, ReviewedProposal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[builder(default = BTreeMap::new())]
    pub reviewed_goal_proposals: BTreeMap<Uuid, i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReviewedProposal {
    pub id: Uuid,
    pub revision: i64,
    pub hash: String,
}

impl ReviewedProposal {
    pub fn fingerprint(&self, request: Uuid) -> String {
        sha256_hex(&format!(
            "{request}:{}:{}:{}",
            self.id, self.revision, self.hash
        ))
    }

    pub fn mark(&self, request: Uuid) -> String {
        const APPROVAL_MARK_HEX_DIGITS: usize = 24;
        self.fingerprint(request)
            .chars()
            .take(APPROVAL_MARK_HEX_DIGITS)
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliSignIn {
    pub id: Uuid,
    /// The slug, shown and matched against a typed name; requests go by `namespace_id`.
    pub namespace: String,
    pub namespace_id: String,
    pub surfaces: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub commands: Vec<DiscoveredCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub device: Option<String>,
    /// Who signed in, so a kept space never passes to another person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub person_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub kept_space: Option<KeptSpace>,
    #[serde(flatten)]
    #[builder(default = SavedState::default())]
    pub state: SavedState,
    pub bases: Bases,
    pub token_endpoint: String,
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub limits: Option<DiscoveryLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub limits_fetched_at: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KeptSpace {
    pub id: String,
    pub name: String,
    pub slug: String,
}

#[derive(Clone, Debug)]
pub(crate) enum Credential {
    Agent(AgentShell),
    Person(CliSignIn),
    Token(PersonalToken),
}

#[derive(Debug)]
pub(crate) struct PersonLimitsCache {
    refresh_lock: RefreshMutex<()>,
    state: Mutex<PersonLimitsState>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignIn {
    pub id: Uuid,
    /// The name requests carry: as the command typed it, else the ID.
    pub namespace: String,
    /// The slug, for the commands and sentences the CLI prints.
    pub slug: String,
    pub surfaces: Vec<String>,
    pub bases: Bases,
    pub credential: Credential,
    /// The kept space's ID when the command acts in it, so a retry key stays with that space.
    #[builder(default = None)]
    pub kept_space: Option<String>,
    #[builder(default = None)]
    limits_cache: Option<Arc<PersonLimitsCache>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Store {
    #[builder(default = None)]
    pub token: Option<SignIn>,
    pub directory: PathBuf,
    pub namespace: Option<String>,
    #[builder(default = None)]
    pub agent: Option<AgentShell>,
    #[builder(default = CliEnv::default())]
    pub env: CliEnv,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Session {
    pub store: Store,
    pub sign_in: SignIn,
}

impl Session {
    pub async fn remember_goal_proposal(&self, request: Uuid, version: i64) -> Result<()> {
        let _lock = self.store.lock().await?;
        self.store
            .with_state(self.sign_in.id, StateAccess::Update, |state| {
                let Some(state) = state else {
                    return Ok((false, ()));
                };
                let changed =
                    state.reviewed_goal_proposals.insert(request, version) != Some(version);
                Ok((changed, ()))
            })
    }

    pub async fn remember_proposal(&self, request: Uuid, proposal: ReviewedProposal) -> Result<()> {
        let _lock = self.store.lock().await?;
        self.store
            .with_state(self.sign_in.id, StateAccess::Update, |state| {
                let Some(state) = state else {
                    return Ok((false, ()));
                };
                let changed = state.reviewed_proposals.get(&request) != Some(&proposal);
                if changed {
                    state.reviewed_proposals.insert(request, proposal);
                }
                Ok((changed, ()))
            })
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SavedAgents {
    #[serde(default)]
    #[builder(default = Vec::new())]
    pub agents: Vec<AgentStateEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentStateEntry {
    pub api: String,
    pub agent_id: Uuid,
    #[serde(flatten)]
    #[builder(default = SavedState::default())]
    pub state: SavedState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StateAccess {
    CreateForAgent,
    ReadOnly,
    Update,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Saved {
    #[builder(default = None)]
    pub current: Option<Current>,
    pub sign_ins: Vec<CliSignIn>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Current {
    pub server: String,
    /// `None` after the person signed the current one out. An ID no sign-in has means the server
    /// ended it, which switches nothing.
    pub namespace: Option<String>,
}

/// Which saved sign-in of the current server a command runs on.
#[derive(Debug)]
pub(crate) enum Selection {
    /// No saved sign-in has the typed name, so the server says which of these it names.
    Ask(Vec<CliSignIn>),
    Picked(Box<CliSignIn>),
    SignedOut,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WriteTargetKind {
    #[default]
    Default,
    Proposal,
    TaskVerdict,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteTarget {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub request: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub mark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub held: Option<String>,
    /// The record's API path, by its space's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub label: Option<String>,
    /// The confirmed preview, which a resend must carry unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub preview: Option<Vec<String>>,
    /// The preview confirmation value, which a resend must carry unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub confirmation: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_target_kind")]
    #[builder(default = WriteTargetKind::Default)]
    pub kind: WriteTargetKind,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PendingWrite {
    pub command: Vec<String>,
    pub input_digest: Option<String>,
    pub key: Uuid,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub created_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub replay_for_ms: Option<u64>,
    #[serde(
        default,
        alias = "knowledge_target",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub write_target: Option<WriteTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub kept_space: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrivateContextOp {
    Approve,
    Decline,
    Delete,
    Propose,
    Set,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PrivateWriteIndex {
    pub subcommand: PrivateContextOp,
    pub namespace_id: Uuid,
    pub space_id: Uuid,
    pub revision: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub proposal_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PrivatePendingWrite {
    #[serde(flatten)]
    pub index: PrivateWriteIndex,
    pub key: Uuid,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub created_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub replay_for_ms: Option<u64>,
}

impl PendingWrite {
    pub fn is_within_replay(&self, now_ms: u64) -> bool {
        within_replay(
            self.created_at,
            self.created_at_ms,
            self.replay_for_ms,
            now_ms,
        )
    }
}

impl PrivatePendingWrite {
    pub fn is_within_replay(&self, now_ms: u64) -> bool {
        within_replay(
            self.created_at,
            self.created_at_ms,
            self.replay_for_ms,
            now_ms,
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CachedSpace {
    pub space_slug: String,
    pub namespace_id: Uuid,
    pub space_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub space_name: Option<String>,
}

impl Saved {
    pub fn login_required(&self) -> Failure {
        self.current
            .as_ref()
            .map_or_else(Failure::login_required, |current| {
                Failure::local(
                    CLI_LOGIN_REQUIRED,
                    format!(
                        "No active sign-in. Run lorebay login --server {} again.",
                        current.server
                    ),
                )
            })
    }

    /// The current server's sign-ins: the current one first, then from the newest.
    pub fn on_current_server(&self) -> Vec<&CliSignIn> {
        let Some(current) = &self.current else {
            return Vec::new();
        };
        let mut entries: Vec<_> = self
            .sign_ins
            .iter()
            .rev()
            .filter(|entry| entry.bases.api == current.server)
            .collect();
        entries.sort_by_key(|entry| Some(&entry.namespace_id) != current.namespace.as_ref());
        entries
    }

    fn current_sign_in(&self) -> Option<&CliSignIn> {
        let id = self.current.as_ref()?.namespace.as_ref()?;
        let entries = self.on_current_server().into_iter();
        entries.take(1).find(|entry| entry.namespace_id == *id)
    }

    fn of_server<'a>(&'a self, api: &'a str) -> impl Iterator<Item = &'a CliSignIn> {
        let sign_ins = self.sign_ins.iter();
        sign_ins.filter(move |entry| entry.bases.api == api)
    }

    fn make_current(&mut self, sign_in: &CliSignIn) {
        self.current = Some(
            Current::builder()
                .server(&sign_in.bases.api)
                .namespace(Some(sign_in.namespace_id.clone()))
                .build(),
        );
    }

    /// How to choose among the sign-ins of the current server, where `None` is current.
    fn how_to_choose(&self) -> Option<String> {
        let server = &self.current.as_ref()?.server;
        let slugs: Vec<_> = self
            .of_server(server)
            .map(|entry| entry.namespace.as_str())
            .collect();
        (!slugs.is_empty()).then(|| {
            format!(
                "Signed in to: {}. Choose one with --namespace <namespace>, or for later commands \
                 too with `lorebay space use <namespace>/<space>`.",
                slugs.join(", ")
            )
        })
    }
}

impl CliSignIn {
    pub fn lists_command(&self, group: &str, verb: &str) -> bool {
        command_listed(&self.commands, group, verb)
    }

    pub fn limits(&self) -> ResolvedLimits {
        self.limits
            .as_ref()
            .map_or_else(ResolvedLimits::default, DiscoveryLimits::resolve)
    }
}

fn command_listed(commands: &[DiscoveredCommand], group: &str, verb: &str) -> bool {
    commands
        .iter()
        .any(|command| command.group == group && command.verb == verb)
}

impl SignIn {
    pub fn limits(&self) -> ResolvedLimits {
        if let Some(cache) = &self.limits_cache {
            return cache.lock_state().resolved;
        }
        match &self.credential {
            Credential::Agent(agent) => agent.limits(),
            Credential::Person(person) => person.limits(),
            Credential::Token(token) => token.discovery.resolved_limits(),
        }
    }

    pub fn discovery_limits(&self) -> Option<Option<DiscoveryLimits>> {
        self.limits_cache
            .as_ref()
            .map(|cache| cache.lock_state().discovery.clone())
    }

    pub async fn ensure_limits(&self, store: &Store) -> Result<()> {
        let (Credential::Person(person), Some(cache)) = (&self.credential, &self.limits_cache)
        else {
            return Ok(());
        };
        if cache.lock_state().checked {
            return Ok(());
        }
        let _guard = cache.refresh_lock.lock().await;
        let request_timeout = {
            let mut state = cache.lock_state();
            if state.checked {
                return Ok(());
            }
            if limits_are_fresh(state.fetched_at, state.resolved.refresh_every, now()) {
                state.checked = true;
                return Ok(());
            }
            state.resolved.request_timeout
        };
        let Ok(http) = Http::with_timeout(store.env, request_timeout) else {
            cache.lock_state().checked = true;
            return Ok(());
        };
        if let Ok(discovery) = http.discover(&person.bases.api).await {
            let fetched_at = now();
            store
                .patch_limits(person.id, discovery.limits.clone(), fetched_at)
                .await?;
            let resolved = discovery.resolved_limits();
            let mut state = cache.lock_state();
            state.discovery = discovery.limits;
            state.resolved = resolved;
            state.fetched_at = Some(fetched_at);
        }
        cache.lock_state().checked = true;
        Ok(())
    }

    pub fn lists_command(&self, group: &str, verb: &str) -> bool {
        match &self.credential {
            Credential::Agent(agent) => command_listed(&agent.discovery.commands, group, verb),
            Credential::Person(person) => person.lists_command(group, verb),
            Credential::Token(token) => command_listed(&token.discovery.commands, group, verb),
        }
    }

    pub fn lists(&self, surface: &str) -> bool {
        self.surfaces.iter().any(|listed| listed == surface)
    }

    /// The authenticated person's namespace UUID, never a typed slug.
    pub fn namespace_id(&self) -> Option<&str> {
        match &self.credential {
            Credential::Person(person) => Some(person.namespace_id.as_str()),
            Credential::Token(_) => Some(self.namespace.as_str()),
            Credential::Agent(_) => None,
        }
    }
}

impl From<CliSignIn> for SignIn {
    fn from(sign_in: CliSignIn) -> Self {
        let limits_cache = Some(Arc::new(PersonLimitsCache::new(&sign_in)));
        Self {
            id: sign_in.id,
            namespace: sign_in.namespace_id.clone(),
            slug: sign_in.namespace.clone(),
            surfaces: sign_in.surfaces.clone(),
            bases: sign_in.bases.clone(),
            credential: Credential::Person(sign_in),
            kept_space: None,
            limits_cache,
        }
    }
}

impl Store {
    pub fn agent_space(&self) -> Option<&str> {
        self.agent.as_ref().and_then(|agent| agent.space.as_deref())
    }

    pub fn folder(&self) -> PathBuf {
        if self.agent.is_some() {
            self.directory.join(AGENTS_DIR)
        } else {
            self.directory.clone()
        }
    }

    pub fn from_environment() -> Result<Self> {
        let directory = match env::var_os("LOREBAY_HOME") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            Some(_) => {
                return Err(Failure::local(
                    CLI_CREDENTIALS,
                    "LOREBAY_HOME must not be empty.",
                ));
            }
            None => env::var_os("HOME")
                .filter(|home| !home.is_empty())
                .map(PathBuf::from)
                .map(|home| home.join(HOME_FOLDER))
                .ok_or_else(|| {
                    Failure::local(
                        CLI_CREDENTIALS,
                        "Set HOME or LOREBAY_HOME to locate credentials.",
                    )
                })?,
        };
        Ok(Self::builder().directory(directory).namespace(None).build())
    }

    pub async fn lock(&self) -> Result<Option<File>> {
        if self.token.is_some() {
            return Ok(None);
        }
        let folder = self.folder();
        if !folder.try_exists()? {
            DirBuilder::new()
                .recursive(true)
                .mode(DIRECTORY_MODE)
                .create(&folder)?;
        }
        let lock_file = if self.agent.is_some() {
            AGENTS_LOCK
        } else {
            CREDENTIALS_LOCK
        };
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(PRIVATE_MODE)
            .open(folder.join(lock_file))?;
        file.set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        let deadline = Instant::now() + self.env.lock_wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::Error(error)) => return Err(error.into()),
                Err(TryLockError::WouldBlock) => {}
            }
            if Instant::now() >= deadline {
                return Err(Failure::local(
                    CLI_TIMEOUT,
                    "Timed out waiting for the credentials lock.",
                ));
            }
            sleep(LOCK_POLL).await;
        }
    }

    /// The sign-in of a command that names no namespace.
    pub fn load(&self) -> Result<Option<CliSignIn>> {
        match self.select(&self.read()?, None)? {
            Selection::Picked(sign_in) => Ok(Some(*sign_in)),
            Selection::Ask(_) | Selection::SignedOut => Ok(None),
        }
    }

    pub fn require_sign_in(&self) -> Result<CliSignIn> {
        let saved = self.read()?;
        match self.select(&saved, None)? {
            Selection::Picked(sign_in) => Ok(*sign_in),
            Selection::Ask(_) | Selection::SignedOut => Err(saved.login_required()),
        }
    }

    /// The one place that picks a sign-in. `typed` is the namespace a reference, an address or
    /// `namespace show` names; `--namespace` picks ahead of it.
    pub fn select(&self, saved: &Saved, typed: Option<&str>) -> Result<Selection> {
        let entries = saved.on_current_server();
        if entries.is_empty() {
            return Ok(Selection::SignedOut);
        }
        let named = |name: &str| {
            let mut entries = entries.iter();
            entries.find(|entry| entry.namespace_id == name || entry.namespace == name)
        };
        let picked = |entry: &CliSignIn| Selection::Picked(Box::new(entry.clone()));
        let refused = || {
            let sentence = saved.how_to_choose().unwrap_or_default();
            Failure::local(CLI_USAGE, sentence)
        };
        if let Some(flag) = &self.namespace {
            return named(flag).map(|entry| picked(entry)).ok_or_else(refused);
        }
        let Some(typed) = typed else {
            return saved.current_sign_in().map(picked).ok_or_else(refused);
        };
        Ok(match (named(typed), entries.as_slice()) {
            (Some(entry), _) | (None, [entry]) => picked(entry),
            (None, _) => Selection::Ask(entries.into_iter().cloned().collect()),
        })
    }

    /// The store for the rest of a command, once a link or an old name has found its sign-in.
    pub fn pinned(&self, sign_in: &SignIn) -> Self {
        let mut store = self.clone();
        if let Credential::Person(person) = &sign_in.credential {
            store.namespace = Some(person.namespace_id.clone());
        }
        store
    }

    pub fn session(&self) -> Result<Session> {
        if let Some(token) = &self.token {
            return Ok(Session::builder()
                .store(self.clone())
                .sign_in(token.clone())
                .build());
        }
        if let Some(agent) = &self.agent {
            let namespace = self.namespace.clone();
            let namespace = namespace.unwrap_or_else(|| agent.pointer_id.clone());
            return Ok(Session::builder()
                .store(self.clone())
                .sign_in(agent.sign_in(namespace))
                .build());
        }
        let sign_in = self.require_sign_in()?;
        Ok(Session::builder()
            .store(self.clone())
            .sign_in(SignIn::from(sign_in))
            .build())
    }

    pub fn with_state<R>(
        &self,
        sign_in_id: Uuid,
        access: StateAccess,
        f: impl FnOnce(Option<&mut SavedState>) -> Result<(bool, R)>,
    ) -> Result<R> {
        if let Some(SignIn {
            credential: Credential::Token(token),
            ..
        }) = &self.token
        {
            let mut state = token.state.lock().map_err(|_| {
                Failure::local(
                    CLI_CREDENTIALS,
                    "Could not read the script's command state.",
                )
            })?;
            return f(Some(&mut state)).map(|(_, value)| value);
        }
        if let Some(agent) = &self.agent {
            let mut saved = self.read_agents()?;
            let pos = saved
                .agents
                .iter()
                .position(|entry| entry.api == agent.bases.api && entry.agent_id == sign_in_id);
            let (created, state) = match pos {
                Some(index) => (false, Some(&mut saved.agents[index].state)),
                None if access == StateAccess::CreateForAgent => {
                    saved.agents.push(
                        AgentStateEntry::builder()
                            .api(&agent.bases.api)
                            .agent_id(sign_in_id)
                            .build(),
                    );
                    (true, saved.agents.last_mut().map(|entry| &mut entry.state))
                }
                None => (false, None),
            };
            let (changed, output) = f(state)?;
            if access != StateAccess::ReadOnly && (changed || created) {
                self.persist_to(AGENTS_FILE, &saved)?;
            }
            return Ok(output);
        }
        let mut saved = self.read()?;
        let state = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in_id)
            .map(|entry| &mut entry.state);
        let (changed, output) = f(state)?;
        if access != StateAccess::ReadOnly && changed {
            self.persist(&saved)?;
        }
        Ok(output)
    }

    pub fn cached_space(&self, sign_in_id: Uuid, slug_or_id: &str) -> Result<Option<CachedSpace>> {
        self.with_state(sign_in_id, StateAccess::ReadOnly, |state| {
            let found = state.and_then(|state| {
                state
                    .spaces
                    .iter()
                    .find(|space| {
                        space.space_slug == slug_or_id || space.space_id.to_string() == slug_or_id
                    })
                    .cloned()
            });
            Ok((false, found))
        })
    }

    pub async fn cache_spaces(&self, sign_in_id: Uuid, items: &[CachedSpace]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let _lock = self.lock().await?;
        self.with_state(sign_in_id, StateAccess::CreateForAgent, |state| {
            let Some(state) = state else {
                return Ok((false, ()));
            };
            let mut changed = false;
            for item in items {
                if state.spaces.iter().any(|existing| existing == item) {
                    continue;
                }
                state.spaces.retain(|existing| {
                    existing.space_id != item.space_id && existing.space_slug != item.space_slug
                });
                state.spaces.push(item.clone());
                changed = true;
            }
            Ok((changed, ()))
        })
    }

    pub fn read(&self) -> Result<Saved> {
        self.read_saved()?.ok_or_else(|| {
            Failure::local(
                CLI_CREDENTIALS,
                "Could not decode credentials.json; run `lorebay login --server <server>` again.",
            )
        })
    }

    /// The API base of the last successful sign-in.
    pub fn last_server(&self) -> Result<Option<String>> {
        let current = self.read_saved()?.and_then(|saved| saved.current);
        Ok(current.map(|current| current.server))
    }

    pub async fn keep_space(&self, sign_in_id: Uuid, space: KeptSpace) -> Result<()> {
        let _lock = self.lock().await?;
        let mut saved = self.read()?;
        let entry = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in_id)
            .ok_or_else(Failure::login_required)?;
        entry.kept_space = Some(space);
        let used = entry.clone();
        saved.make_current(&used);
        self.persist(&saved)
    }

    /// Saves the sign-in and returns those it replaced that are to be ended on the server.
    pub fn save(&self, mut sign_in: CliSignIn) -> Result<Vec<CliSignIn>> {
        let mut saved = self.read_saved()?.unwrap_or_default();
        let (replaced, others): (Vec<_>, Vec<_>) = saved.sign_ins.into_iter().partition(|entry| {
            entry.bases.api == sign_in.bases.api && entry.namespace_id == sign_in.namespace_id
        });
        sign_in.kept_space = replaced
            .iter()
            .filter(|entry| entry.person_id == sign_in.person_id)
            .find_map(|entry| entry.kept_space.clone());
        saved.sign_ins = others;
        saved.make_current(&sign_in);
        saved.sign_ins.push(sign_in);
        self.persist(&saved)?;
        Ok(replaced)
    }

    pub fn update(&self, sign_in: &CliSignIn) -> Result<()> {
        let mut saved = self.read()?;
        let entry = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        entry.access_token = sign_in.access_token.clone();
        entry.refresh_token = sign_in.refresh_token.clone();
        entry.expires_at = sign_in.expires_at;
        self.persist(&saved)
    }

    pub async fn patch_limits(
        &self,
        sign_in_id: Uuid,
        limits: Option<DiscoveryLimits>,
        fetched_at: u64,
    ) -> Result<()> {
        let _lock = self.lock().await?;
        let mut saved = self.read()?;
        let Some(entry) = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in_id)
        else {
            return Ok(());
        };
        if entry.limits == limits
            && limits_are_fresh(
                entry.limits_fetched_at,
                entry.limits().refresh_every,
                fetched_at,
            )
        {
            return Ok(());
        }
        entry.limits = limits;
        entry.limits_fetched_at = Some(fetched_at);
        self.persist(&saved)
    }

    /// Saves the slugs the server answered with, so a renamed namespace shows and matches by
    /// its new one. An agent's command never writes the person's file.
    pub async fn keep_slugs(&self, sign_in: &SignIn, named: &[(&str, &str)]) -> Result<()> {
        let Credential::Person(person) = &sign_in.credential else {
            return Ok(());
        };
        let _lock = self.lock().await?;
        let mut saved = self.read()?;
        let mut changed = false;
        for entry in &mut saved.sign_ins {
            if entry.bases.api == person.bases.api
                && let Some((_, slug)) = named.iter().find(|(id, _)| *id == entry.namespace_id)
                && entry.namespace != *slug
            {
                entry.namespace = (*slug).to_owned();
                changed = true;
            }
        }
        if changed {
            self.persist(&saved)?;
        }
        Ok(())
    }

    /// Whether commands that name no namespace run on this sign-in, or did until it was removed.
    pub fn is_current(&self, sign_in: &CliSignIn) -> Result<bool> {
        let current = self.read()?.current;
        Ok(current.is_some_and(|current| {
            current.server == sign_in.bases.api
                && current.namespace.as_ref() == Some(&sign_in.namespace_id)
        }))
    }

    /// Removes a sign-in the person signed out. Where that leaves one for its server and none is
    /// current, or this one was, the one left becomes current and its slug is returned.
    pub fn sign_out(&self, signed_out: &CliSignIn) -> Result<Option<String>> {
        let mut saved = self.read()?;
        saved.sign_ins.retain(|entry| entry.id != signed_out.id);
        let left: Vec<_> = saved.of_server(&signed_out.bases.api).collect();
        let only = <[_; 1]>::try_from(left).ok().map(|[only]| only.clone());
        let mut moved = None;
        if let Some(current) = &mut saved.current
            && current.server == signed_out.bases.api
            && current
                .namespace
                .as_ref()
                .is_none_or(|id| *id == signed_out.namespace_id)
        {
            current.namespace = only.as_ref().map(|entry| entry.namespace_id.clone());
            moved = only.map(|entry| entry.namespace);
        }
        self.persist(&saved)?;
        Ok(moved)
    }

    /// Removes a sign-in the server ended, which switches nothing, and adds to its refusal how
    /// to choose another where one is left.
    pub fn remove_ended(&self, sign_in: &CliSignIn, refusal: Failure) -> Result<Failure> {
        self.remove_sign_in(sign_in)?;
        let saved = self.read()?;
        let others = saved
            .current
            .as_ref()
            .filter(|current| current.server == sign_in.bases.api)
            .and_then(|_| saved.how_to_choose());
        Ok(match others {
            Some(sentence) => refusal.context(&sentence),
            None => refusal,
        })
    }

    pub fn remove_sign_in(&self, sign_in: &CliSignIn) -> Result<()> {
        let mut saved = self.read()?;
        saved.sign_ins.retain(|entry| entry.id != sign_in.id);
        // `current` stays: signing out must never move later commands to another server.
        self.persist(&saved)
    }

    pub fn persist(&self, saved: &Saved) -> Result<()> {
        self.persist_to(CREDENTIALS_FILE, saved)
    }

    fn persist_to<T: Serialize>(&self, file_name: &str, value: &T) -> Result<()> {
        let folder = self.folder();
        let mut temporary = NamedTempFile::new_in(&folder)?;
        temporary
            .as_file()
            .set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        let bytes = serde_json::to_vec(value)
            .map_err(|_| Failure::local(CLI_CREDENTIALS, "Could not encode credentials."))?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(folder.join(file_name))
            .map_err(|error| error.error)?;
        File::open(&folder)?.sync_all()?;
        Ok(())
    }

    pub fn remove(&self) -> Result<()> {
        match fs::remove_file(self.directory.join(CREDENTIALS_FILE)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Failure::local(
                CLI_CREDENTIALS,
                "The credentials could not be removed.",
            )),
        }
    }

    fn read_agents(&self) -> Result<SavedAgents> {
        let folder = self.folder();
        let file = match File::open(folder.join(AGENTS_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(SavedAgents::default());
            }
            Err(error) => return Err(error.into()),
        };
        file.set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        match serde_json::from_reader(file) {
            Ok(saved) => Ok(saved),
            Err(error) if error.is_io() => Err(io::Error::other(error).into()),
            Err(_) => Err(Failure::local(
                CLI_CREDENTIALS,
                format!(
                    "Could not decode agents.json in {}. Delete it, then run this command again.",
                    folder.display()
                ),
            )),
        }
    }

    fn read_saved(&self) -> Result<Option<Saved>> {
        let file = match File::open(self.directory.join(CREDENTIALS_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Some(Saved::default()));
            }
            Err(error) => return Err(error.into()),
        };
        file.set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        match serde_json::from_reader(file) {
            Ok(saved) => Ok(Some(saved)),
            Err(error) if error.is_io() => Err(io::Error::other(error).into()),
            Err(_) => Ok(None),
        }
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn limits_are_fresh(fetched_at: Option<u64>, refresh_every: Duration, now_secs: u64) -> bool {
    fetched_at.is_some_and(|fetched_at| {
        Duration::from_secs(now_secs.saturating_sub(fetched_at)) < refresh_every
    })
}

pub(crate) fn current_unix_millis() -> u64 {
    types_now_millis()
        .ok()
        .and_then(|millis| u64::try_from(millis).ok())
        .unwrap_or_else(|| now().saturating_mul(1000))
}

fn within_replay(
    created_at: u64,
    created_at_ms: Option<u64>,
    replay_for_ms: Option<u64>,
    now_ms: u64,
) -> bool {
    let start_ms = created_at_ms.unwrap_or_else(|| created_at.saturating_mul(1000));
    let replay_ms = replay_for_ms.unwrap_or(DEFAULT_WRITE_REPLAY_MS);
    now_ms.saturating_sub(start_ms) < replay_ms
}

const PRIVATE_MODE: u32 = 0o600;
const DIRECTORY_MODE: u32 = 0o700;
const LOCK_POLL: Duration = Duration::from_millis(25);

fn is_default_target_kind(kind: &WriteTargetKind) -> bool {
    matches!(kind, WriteTargetKind::Default)
}

#[derive(Debug)]
struct PersonLimitsState {
    checked: bool,
    discovery: Option<DiscoveryLimits>,
    resolved: ResolvedLimits,
    fetched_at: Option<u64>,
}

impl PersonLimitsCache {
    fn new(person: &CliSignIn) -> Self {
        Self {
            refresh_lock: RefreshMutex::new(()),
            state: Mutex::new(PersonLimitsState {
                checked: false,
                discovery: person.limits.clone(),
                resolved: person.limits(),
                fetched_at: person.limits_fetched_at,
            }),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, PersonLimitsState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}
