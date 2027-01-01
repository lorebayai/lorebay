use std::env;
use std::fs::{File, OpenOptions, TryLockError, remove_file};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::constants::{CLI_CREDENTIALS, CONNECTION_EXIT};
use crate::credentials::{
    PendingWrite, PrivatePendingWrite, PrivateWriteIndex, SavedState, SignIn, StateAccess, Store,
    WriteTarget, current_unix_millis,
};
use crate::error::{Failure, Result};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteKey {
    sign_in: Uuid,
    pub key: Uuid,
    #[builder(default = false)]
    pub reused: bool,
    #[builder(default = None)]
    users: Option<Arc<File>>,
}

impl WriteKey {
    pub async fn begin(
        store: &Store,
        sign_in: &SignIn,
        input_digest: Option<&str>,
    ) -> Result<Self> {
        sign_in.ensure_limits(store).await?;
        let _lock = store.lock().await?;
        Self::pending_key(store, sign_in, input_digest)
    }

    pub async fn begin_with_target(store: &Store, sign_in: &SignIn) -> Result<Self> {
        Self::begin_with_target_and_digest(store, sign_in, None).await
    }

    pub async fn begin_with_target_and_digest(
        store: &Store,
        sign_in: &SignIn,
        input_digest: Option<&str>,
    ) -> Result<Self> {
        sign_in.ensure_limits(store).await?;
        let _lock = store.lock().await?;
        let mut write = Self::pending_key(store, sign_in, input_digest)?;
        if store.token.is_some() {
            return Ok(write);
        }
        let users = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(write.users_path(store))?;
        users.lock_shared()?;
        write.users = Some(Arc::new(users));
        Ok(write)
    }

    fn pending_key(store: &Store, sign_in: &SignIn, input_digest: Option<&str>) -> Result<Self> {
        store.with_state(sign_in.id, StateAccess::CreateForAgent, |state| {
            let state = state.ok_or_else(Failure::login_required)?;
            let command = command_arguments();
            let now_ms = current_unix_millis();
            let replay_for_ms = sign_in.limits().write_replay_ms;
            state
                .pending
                .retain(|pending| pending.is_within_replay(now_ms));
            let (key, reused) = if let Some(pending) = state.pending.iter().find(|pending| {
                pending.command == command
                    && pending.kept_space == sign_in.kept_space
                    && pending.input_digest.as_deref() == input_digest
            }) {
                (pending.key, true)
            } else {
                let key = Uuid::now_v7();
                state.pending.push(
                    PendingWrite::builder()
                        .command(command)
                        .kept_space(sign_in.kept_space.clone())
                        .input_digest(input_digest.map(str::to_owned))
                        .key(key)
                        .created_at(now_ms / 1000)
                        .created_at_ms(Some(now_ms))
                        .replay_for_ms(Some(replay_for_ms))
                        .build(),
                );
                (key, false)
            };
            Ok((
                true,
                Self::builder()
                    .sign_in(sign_in.id)
                    .key(key)
                    .reused(reused)
                    .build(),
            ))
        })
    }

    pub async fn has_pending(
        store: &Store,
        sign_in: &SignIn,
        input_digest: Option<&str>,
    ) -> Result<bool> {
        let _lock = store.lock().await?;
        store.with_state(sign_in.id, StateAccess::ReadOnly, |state| {
            let Some(state) = state else {
                if store.agent.is_some() {
                    return Ok((false, false));
                }
                return Err(Failure::login_required());
            };
            let command = command_arguments();
            let now_ms = current_unix_millis();
            let found = state.pending.iter().any(|pending| {
                pending.command == command
                    && pending.kept_space == sign_in.kept_space
                    && pending.input_digest.as_deref() == input_digest
                    && pending.is_within_replay(now_ms)
            });
            Ok((false, found))
        })
    }

    /// What this command line's unanswered write was bound to.
    pub async fn saved_target(store: &Store, sign_in: &SignIn) -> Result<Option<WriteTarget>> {
        let _lock = store.lock().await?;
        store.with_state(sign_in.id, StateAccess::ReadOnly, |state| {
            let command = command_arguments();
            let now_ms = current_unix_millis();
            let target = state.and_then(|state| {
                let pending = state.pending.iter().find(|pending| {
                    pending.command == command
                        && pending.kept_space == sign_in.kept_space
                        && pending.is_within_replay(now_ms)
                })?;
                pending.write_target.clone()
            });
            Ok((false, target))
        })
    }

    /// Copies the unanswered key and target for the same command and input.
    pub async fn saved_with_target(
        store: &Store,
        sign_in: &SignIn,
        input_digest: Option<&str>,
    ) -> Result<Option<(Self, WriteTarget)>> {
        let _lock = store.lock().await?;
        store.with_state(sign_in.id, StateAccess::ReadOnly, |state| {
            let command = command_arguments();
            let now_ms = current_unix_millis();
            let found = state.and_then(|state| {
                let pending = state.pending.iter().find(|pending| {
                    pending.command == command
                        && pending.kept_space == sign_in.kept_space
                        && pending.input_digest.as_deref() == input_digest
                        && pending.is_within_replay(now_ms)
                })?;
                let write = Self::builder()
                    .sign_in(sign_in.id)
                    .key(pending.key)
                    .reused(true)
                    .build();
                Some((write, pending.write_target.clone()?))
            });
            Ok((false, found))
        })
    }

    pub async fn begin_private(
        store: &Store,
        sign_in: &SignIn,
        index: PrivateWriteIndex,
    ) -> Result<Self> {
        sign_in.ensure_limits(store).await?;
        let _lock = store.lock().await?;
        store.with_state(sign_in.id, StateAccess::CreateForAgent, |state| {
            let state = state.ok_or_else(Failure::login_required)?;
            let now_ms = current_unix_millis();
            let replay_for_ms = sign_in.limits().write_replay_ms;
            state
                .private_pending
                .retain(|pending| pending.is_within_replay(now_ms));
            let key = if let Some(pending) = state
                .private_pending
                .iter()
                .find(|pending| pending.index == index)
            {
                pending.key
            } else {
                let key = Uuid::now_v7();
                state.private_pending.push(
                    PrivatePendingWrite::builder()
                        .index(index)
                        .key(key)
                        .created_at(now_ms / 1000)
                        .created_at_ms(Some(now_ms))
                        .replay_for_ms(Some(replay_for_ms))
                        .build(),
                );
                key
            };
            Ok((true, Self::builder().sign_in(sign_in.id).key(key).build()))
        })
    }

    pub async fn has_private_pending(
        store: &Store,
        sign_in: &SignIn,
        index: &PrivateWriteIndex,
    ) -> Result<bool> {
        let _lock = store.lock().await?;
        store.with_state(sign_in.id, StateAccess::ReadOnly, |state| {
            let Some(state) = state else {
                if store.agent.is_some() {
                    return Ok((false, false));
                }
                return Err(Failure::login_required());
            };
            let now_ms = current_unix_millis();
            let found = state
                .private_pending
                .iter()
                .any(|pending| &pending.index == index && pending.is_within_replay(now_ms));
            Ok((false, found))
        })
    }

    pub async fn finish(&self, store: &Store, exit: u8) -> Result<()> {
        if exit == CONNECTION_EXIT && self.users.is_none() {
            return Ok(());
        }
        let _lock = store.lock().await?;
        if let Some(users) = &self.users {
            // Overlapping lookups still need the pending target after the first reply.
            users.unlock()?;
            match users.try_lock() {
                Ok(()) => remove_file(self.users_path(store))?,
                Err(TryLockError::WouldBlock) => return Ok(()),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
            if exit == CONNECTION_EXIT {
                return Ok(());
            }
        }
        store.with_state(self.sign_in, StateAccess::Update, |state| {
            let Some(state) = state else {
                return Ok((false, ()));
            };
            let before = (state.pending.len(), state.private_pending.len());
            state.pending.retain(|pending| pending.key != self.key);
            state
                .private_pending
                .retain(|pending| pending.key != self.key);
            let changed = (state.pending.len(), state.private_pending.len()) != before;
            Ok((changed, ()))
        })
    }

    pub async fn target(&self, store: &Store) -> Result<Option<WriteTarget>> {
        let _lock = store.lock().await?;
        store.with_state(self.sign_in, StateAccess::ReadOnly, |state| {
            let state = state.ok_or_else(|| missing_write_entry(store))?;
            Ok((false, Self::pending(state, self.key)?.write_target.clone()))
        })
    }

    pub async fn bind_target(&self, store: &Store, observed: WriteTarget) -> Result<WriteTarget> {
        let _lock = store.lock().await?;
        store.with_state(self.sign_in, StateAccess::Update, |state| {
            let state = state.ok_or_else(|| missing_write_entry(store))?;
            let target = Self::pending(state, self.key)?
                .write_target
                .get_or_insert(observed)
                .clone();
            Ok((true, target))
        })
    }

    /// Replaces the saved confirmation value after a `request.preview_changed` retry.
    pub async fn update_target_confirmation(
        &self,
        store: &Store,
        confirmation: String,
    ) -> Result<()> {
        let _lock = store.lock().await?;
        store.with_state(self.sign_in, StateAccess::Update, |state| {
            let state = state.ok_or_else(|| missing_write_entry(store))?;
            let pending = Self::pending(state, self.key)?;
            let target = pending
                .write_target
                .as_mut()
                .ok_or_else(another_command_finished)?;
            target.confirmation = Some(confirmation);
            Ok((true, ()))
        })
    }

    fn users_path(&self, store: &Store) -> PathBuf {
        store.folder().join(format!("write-{}.lock", self.key))
    }

    fn pending(state: &mut SavedState, key: Uuid) -> Result<&mut PendingWrite> {
        state
            .pending
            .iter_mut()
            .find(|pending| pending.key == key)
            .ok_or_else(another_command_finished)
    }
}

fn missing_write_entry(store: &Store) -> Failure {
    if store.agent.is_some() {
        another_command_finished()
    } else {
        Failure::login_required()
    }
}

/// A write that already holds another target sends nothing and keeps it.
pub(crate) fn bound_elsewhere() -> Failure {
    Failure::local(
        CLI_CREDENTIALS,
        "Another run of this command is changing something else, so nothing was sent. Run it again.",
    )
}

fn another_command_finished() -> Failure {
    Failure::local(
        CLI_CREDENTIALS,
        "Another command finished this write. Run it again.",
    )
}

fn command_arguments() -> Vec<String> {
    env::args_os()
        .skip(1)
        .map(|argument| {
            argument
                .as_encoded_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
        .collect()
}
