use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tokio::time::{Instant, sleep};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::agent_shell::AgentShell;
use crate::constants::{
    AGENTS_DIR, AGENTS_FILE, AGENTS_LOCK, CLI_CREDENTIALS, CLI_TIMEOUT, CLI_USAGE,
    CREDENTIALS_FILE, CREDENTIALS_LOCK, HOME_FOLDER,
};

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
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliSignIn {
    pub id: Uuid,
    pub namespace: String,
    /// The org keeps this when its address changes and another org takes the old one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub namespace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub personal_account: Option<Uuid>,
    pub surfaces: Vec<String>,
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
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignIn {
    pub id: Uuid,
    pub namespace: String,
    pub surfaces: Vec<String>,
    pub bases: Bases,
    pub credential: Credential,
    /// The kept space's ID when the command acts in it, so a retry key stays with that space.
    #[builder(default = None)]
    pub kept_space: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Store {
    pub directory: PathBuf,
    pub namespace: Option<String>,
    #[builder(default = None)]
    pub agent: Option<AgentShell>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Session {
    pub store: Store,
    pub sign_in: SignIn,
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
    pub current_server: Option<String>,
    pub sign_ins: Vec<CliSignIn>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WriteTargetKind {
    #[default]
    Default,
    Proposal,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteTarget {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub hash: Option<String>,
    /// The record's API path, by its space's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub label: Option<String>,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FollowPhase {
    Finish,
    Prepare,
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

impl CliSignIn {
    fn is_replaced_by(&self, new: &Self) -> bool {
        match &self.namespace_id {
            Some(id) => new.namespace_id.as_ref() == Some(id),
            // An address can pass to another org; a person's ID shows it is the same one.
            None => {
                self.namespace == new.namespace
                    && self.person_id.is_some()
                    && self.person_id == new.person_id
            }
        }
    }
}

impl SignIn {
    pub fn lists(&self, surface: &str) -> bool {
        self.surfaces.iter().any(|listed| listed == surface)
    }
}

impl From<CliSignIn> for SignIn {
    fn from(sign_in: CliSignIn) -> Self {
        Self {
            id: sign_in.id,
            namespace: sign_in.namespace.clone(),
            surfaces: sign_in.surfaces.clone(),
            bases: sign_in.bases.clone(),
            credential: Credential::Person(sign_in),
            kept_space: None,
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

    pub async fn lock(&self) -> Result<File> {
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
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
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

    pub fn load(&self) -> Result<Option<CliSignIn>> {
        self.select(&self.read()?)
    }

    pub fn select(&self, saved: &Saved) -> Result<Option<CliSignIn>> {
        let entries: Vec<_> = saved
            .sign_ins
            .iter()
            .filter(|entry| {
                Some(&entry.bases.api) == saved.current_server.as_ref()
                    && self
                        .namespace
                        .as_ref()
                        .is_none_or(|ns| ns == &entry.namespace)
            })
            .collect();
        // Of two sign-ins under one address, the later one is the org that holds it now.
        let entries: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                let later = &entries[index + 1..];
                !later.iter().any(|other| other.namespace == entry.namespace)
            })
            .map(|(_, entry)| *entry)
            .collect();
        match entries.as_slice() {
            [] => Ok(None),
            [entry] => Ok(Some((*entry).clone())),
            entries => Err(Failure::local(
                CLI_USAGE,
                format!(
                    "Choose --namespace from: {}.",
                    entries
                        .iter()
                        .map(|entry| entry.namespace.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )),
        }
    }

    pub fn session(&self) -> Result<Session> {
        if let Some(agent) = &self.agent {
            let namespace = self
                .namespace
                .clone()
                .unwrap_or_else(|| agent.pointer_namespace.clone());
            return Ok(Session::builder()
                .store(self.clone())
                .sign_in(agent.sign_in(namespace))
                .build());
        }
        let sign_in = self.load()?.ok_or_else(Failure::login_required)?;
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
        Ok(self.read_saved()?.and_then(|saved| saved.current_server))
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
        self.persist(&saved)
    }

    /// Saves the sign-in and returns those it replaced that are to be ended on the server.
    pub fn save(&self, mut sign_in: CliSignIn) -> Result<Vec<CliSignIn>> {
        let mut saved = self.read_saved()?.unwrap_or_default();
        let (replaced, others): (Vec<_>, Vec<_>) = saved.sign_ins.into_iter().partition(|entry| {
            entry.bases.api == sign_in.bases.api && entry.is_replaced_by(&sign_in)
        });
        sign_in.kept_space = replaced
            .iter()
            .filter(|entry| entry.person_id == sign_in.person_id)
            .find_map(|entry| entry.kept_space.clone());
        saved.sign_ins = others;
        saved.current_server = Some(sign_in.bases.api.clone());
        saved.sign_ins.push(sign_in);
        self.persist(&saved)?;
        // Without an ID the match was by address, which another org may have held.
        let known = replaced
            .into_iter()
            .filter(|entry| entry.namespace_id.is_some());
        Ok(known.collect())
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

    pub(crate) async fn follow_username(
        &self,
        sign_in: &CliSignIn,
        account: Uuid,
        username: &str,
        phase: FollowPhase,
    ) -> Result<Option<CliSignIn>> {
        let _lock = self.lock().await?;
        let mut saved = self.read()?;
        let is_tagged = |entry: &CliSignIn| {
            entry.bases.api == sign_in.bases.api && entry.personal_account == Some(account)
        };
        let is_untagged = |entry: &CliSignIn| {
            entry.bases.api == sign_in.bases.api
                && entry.personal_account.is_none()
                && entry.namespace == username
        };
        let Some(kept_id) = pick_sign_in(&saved.sign_ins, sign_in.id, is_tagged).or_else(|| {
            (phase == FollowPhase::Prepare)
                .then(|| pick_sign_in(&saved.sign_ins, sign_in.id, is_untagged))
                .flatten()
        }) else {
            return Ok(None);
        };
        saved.sign_ins.retain(|entry| {
            entry.id == kept_id
                || !(entry.bases.api == sign_in.bases.api
                    && (entry.personal_account == Some(account) || entry.namespace == username))
        });
        let mut kept = None;
        if let Some(entry) = saved.sign_ins.iter_mut().find(|entry| entry.id == kept_id) {
            entry.personal_account = Some(account);
            entry.namespace = username.to_owned();
            kept = Some(entry.clone());
        }
        let replacement = (!saved.sign_ins.iter().any(|entry| entry.id == sign_in.id))
            .then_some(kept)
            .flatten();
        self.persist(&saved)?;
        Ok(replacement)
    }

    pub fn remove_sign_in(&self, sign_in: &CliSignIn) -> Result<()> {
        let mut saved = self.read()?;
        saved.sign_ins.retain(|entry| entry.id != sign_in.id);
        // `current_server` stays: signing out must never move later commands to another server.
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

const PRIVATE_MODE: u32 = 0o600;
const DIRECTORY_MODE: u32 = 0o700;
const LOCK_WAIT: Duration = Duration::from_secs(15);
const LOCK_POLL: Duration = Duration::from_millis(25);

fn is_default_target_kind(kind: &WriteTargetKind) -> bool {
    matches!(kind, WriteTargetKind::Default)
}

fn pick_sign_in(
    sign_ins: &[CliSignIn],
    sign_in_id: Uuid,
    matches: impl Fn(&CliSignIn) -> bool,
) -> Option<Uuid> {
    sign_ins
        .iter()
        .find(|entry| entry.id == sign_in_id && matches(entry))
        .or_else(|| sign_ins.iter().rev().find(|entry| matches(entry)))
        .map(|entry| entry.id)
}
