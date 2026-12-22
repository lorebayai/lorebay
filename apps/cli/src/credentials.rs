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

use crate::constants::{CLI_CREDENTIALS, CLI_TIMEOUT, CLI_USAGE, CREDENTIALS_FILE};

use crate::error::{Failure, Result};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Bases {
    pub web: String,
    pub api: String,
    pub mcp: String,
    pub previews: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliSignIn {
    pub id: Uuid,
    pub namespace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub personal_account: Option<Uuid>,
    pub surfaces: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub device: Option<String>,
    pub pending: Vec<PendingWrite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub private_pending: Vec<PrivatePendingWrite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub spaces: Vec<CachedSpace>,
    pub bases: Bases,
    pub token_endpoint: String,
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_at: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Store {
    pub directory: PathBuf,
    pub namespace: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Session {
    pub store: Store,
    pub sign_in: CliSignIn,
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
    pub fn lists(&self, surface: &str) -> bool {
        self.surfaces.iter().any(|listed| listed == surface)
    }
}

impl Store {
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
                .map(|home| home.join(".lorebay"))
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
        DirBuilder::new()
            .recursive(true)
            .mode(DIRECTORY_MODE)
            .create(&self.directory)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(PRIVATE_MODE)
            .open(self.directory.join("credentials.lock"))?;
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
        let sign_in = self.load()?.ok_or_else(Failure::login_required)?;
        Ok(Session::builder()
            .store(self.clone())
            .sign_in(sign_in)
            .build())
    }

    pub fn cached_space(&self, sign_in_id: Uuid, slug_or_id: &str) -> Result<Option<CachedSpace>> {
        let saved = self.read()?;
        let Some(entry) = saved.sign_ins.iter().find(|entry| entry.id == sign_in_id) else {
            return Ok(None);
        };
        Ok(entry
            .spaces
            .iter()
            .find(|space| {
                space.space_slug == slug_or_id || space.space_id.to_string() == slug_or_id
            })
            .cloned())
    }

    pub async fn cache_spaces(&self, sign_in_id: Uuid, items: &[CachedSpace]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let _lock = self.lock().await?;
        let mut saved = self.read()?;
        let Some(entry) = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in_id)
        else {
            return Ok(());
        };
        let mut changed = false;
        for item in items {
            if entry.spaces.iter().any(|existing| existing == item) {
                continue;
            }
            entry.spaces.retain(|existing| {
                existing.space_id != item.space_id && existing.space_slug != item.space_slug
            });
            entry.spaces.push(item.clone());
            changed = true;
        }
        if changed {
            self.persist(&saved)?;
        }
        Ok(())
    }

    pub fn read(&self) -> Result<Saved> {
        self.read_saved()?.ok_or_else(|| {
            Failure::local(
                CLI_CREDENTIALS,
                "Could not decode credentials.json; run `lorebay login --server <server>` again.",
            )
        })
    }

    pub fn save(&self, sign_in: CliSignIn) -> Result<()> {
        let mut saved = self.read_saved()?.unwrap_or_default();
        saved.sign_ins.retain(|entry| {
            entry.bases.api != sign_in.bases.api || entry.namespace != sign_in.namespace
        });
        saved.current_server = Some(sign_in.bases.api.clone());
        saved.sign_ins.push(sign_in);
        self.persist(&saved)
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
        let mut temporary = NamedTempFile::new_in(&self.directory)?;
        temporary
            .as_file()
            .set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
        let bytes = serde_json::to_vec(saved)
            .map_err(|_| Failure::local(CLI_CREDENTIALS, "Could not encode credentials."))?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(self.directory.join(CREDENTIALS_FILE))
            .map_err(|error| error.error)?;
        File::open(&self.directory)?.sync_all()?;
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
