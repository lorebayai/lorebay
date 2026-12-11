use std::env;

use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::constants::CONNECTION_EXIT;
use crate::credentials::{CliSignIn, PendingWrite, Store, now};
use crate::error::{Failure, Result};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteKey {
    sign_in: Uuid,
    pub key: Uuid,
}

impl WriteKey {
    pub async fn begin(
        store: &Store,
        sign_in: &CliSignIn,
        input_digest: Option<&str>,
    ) -> Result<Self> {
        let _lock = store.lock().await?;
        let mut saved = store.read()?;
        let entry = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == sign_in.id)
            .ok_or_else(Failure::login_required)?;
        let command: Vec<String> = env::args_os()
            .skip(1)
            .map(|argument| {
                argument
                    .as_encoded_bytes()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect()
            })
            .collect();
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

    pub async fn finish(&self, store: &Store, exit: u8) -> Result<()> {
        if exit == CONNECTION_EXIT {
            return Ok(());
        }
        let _lock = store.lock().await?;
        let mut saved = store.read()?;
        let Some(entry) = saved
            .sign_ins
            .iter_mut()
            .find(|entry| entry.id == self.sign_in)
        else {
            return Ok(());
        };
        entry.pending.retain(|pending| pending.key != self.key);
        store.persist(&saved)
    }
}

const RETENTION_SECONDS: u64 = 30 * 24 * 60 * 60;
