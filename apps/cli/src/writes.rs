use std::env;
use std::fs::{File, OpenOptions, TryLockError, remove_file};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::constants::{CLI_CREDENTIALS, CONNECTION_EXIT};
use crate::credentials::{
    CliSignIn, PendingWrite, PrivatePendingWrite, PrivateWriteIndex, Saved, Store, WriteTarget, now,
};
use crate::error::{Failure, Result};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteKey {
    sign_in: Uuid,
    pub key: Uuid,
    #[builder(default = None)]
    users: Option<Arc<File>>,
}

impl WriteKey {
    pub async fn begin(
        store: &Store,
        sign_in: &CliSignIn,
        input_digest: Option<&str>,
    ) -> Result<Self> {
        let _lock = store.lock().await?;
        Self::pending_key(store, sign_in, input_digest)
    }

    pub async fn begin_with_target(store: &Store, sign_in: &CliSignIn) -> Result<Self> {
        let _lock = store.lock().await?;
        let mut write = Self::pending_key(store, sign_in, None)?;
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

    fn pending_key(store: &Store, sign_in: &CliSignIn, input_digest: Option<&str>) -> Result<Self> {
        let mut saved = store.read()?;
        let entry = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        let command = command_arguments();
        entry
            .pending
            .retain(|pending| now().saturating_sub(pending.created_at) < RETENTION_SECONDS);
        let key = if let Some(pending) = entry.pending.iter().find(|pending| {
            pending.command == command && pending.input_digest.as_deref() == input_digest
        }) {
            pending.key
        } else {
            let key = Uuid::now_v7();
            entry.pending.push(
                PendingWrite::builder()
                    .command(command)
                    .input_digest(input_digest.map(str::to_owned))
                    .key(key)
                    .created_at(now())
                    .build(),
            );
            key
        };
        store.persist(&saved)?;
        Ok(Self::builder().sign_in(sign_in.id).key(key).build())
    }

    pub async fn has_pending(
        store: &Store,
        sign_in: &CliSignIn,
        input_digest: Option<&str>,
    ) -> Result<bool> {
        let _lock = store.lock().await?;
        let saved = store.read()?;
        let entry = saved
            .sign_ins
            .iter()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        let command = command_arguments();
        Ok(entry.pending.iter().any(|pending| {
            pending.command == command
                && pending.input_digest.as_deref() == input_digest
                && now().saturating_sub(pending.created_at) < RETENTION_SECONDS
        }))
    }

    pub async fn begin_private(
        store: &Store,
        sign_in: &CliSignIn,
        index: PrivateWriteIndex,
    ) -> Result<Self> {
        let _lock = store.lock().await?;
        let mut saved = store.read()?;
        let entry = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        entry
            .private_pending
            .retain(|pending| now().saturating_sub(pending.created_at) < RETENTION_SECONDS);
        let key = if let Some(pending) = entry
            .private_pending
            .iter()
            .find(|pending| pending.index == index)
        {
            pending.key
        } else {
            let key = Uuid::now_v7();
            entry.private_pending.push(
                PrivatePendingWrite::builder()
                    .index(index)
                    .key(key)
                    .created_at(now())
                    .build(),
            );
            key
        };
        store.persist(&saved)?;
        Ok(Self::builder().sign_in(sign_in.id).key(key).build())
    }

    pub async fn has_private_pending(
        store: &Store,
        sign_in: &CliSignIn,
        index: &PrivateWriteIndex,
    ) -> Result<bool> {
        let _lock = store.lock().await?;
        let saved = store.read()?;
        let entry = saved
            .sign_ins
            .iter()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        Ok(entry.private_pending.iter().any(|pending| {
            &pending.index == index && now().saturating_sub(pending.created_at) < RETENTION_SECONDS
        }))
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
        let mut saved = store.read()?;
        let Some(entry) = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == self.sign_in)
        else {
            return Ok(());
        };
        entry.pending.retain(|pending| pending.key != self.key);
        entry
            .private_pending
            .retain(|pending| pending.key != self.key);
        store.persist(&saved)
    }

    pub async fn target(&self, store: &Store) -> Result<Option<WriteTarget>> {
        let _lock = store.lock().await?;
        let mut saved = store.read()?;
        Ok(self.pending(&mut saved)?.write_target.clone())
    }

    pub async fn bind_target(&self, store: &Store, observed: WriteTarget) -> Result<WriteTarget> {
        let _lock = store.lock().await?;
        let mut saved = store.read()?;
        let target = self
            .pending(&mut saved)?
            .write_target
            .get_or_insert(observed)
            .clone();
        store.persist(&saved)?;
        Ok(target)
    }

    fn users_path(&self, store: &Store) -> PathBuf {
        store.directory.join(format!("write-{}.lock", self.key))
    }

    fn pending<'a>(&self, saved: &'a mut Saved) -> Result<&'a mut PendingWrite> {
        saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == self.sign_in)
            .ok_or_else(Failure::login_required)?
            .pending
            .iter_mut()
            .find(|pending| pending.key == self.key)
            .ok_or_else(|| {
                Failure::local(
                    CLI_CREDENTIALS,
                    "Another command finished this write. Run it again.",
                )
            })
    }
}

const RETENTION_SECONDS: u64 = 30 * 24 * 60 * 60;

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
