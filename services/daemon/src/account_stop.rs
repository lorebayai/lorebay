use std::sync::{Arc, OnceLock, Weak};

use anyhow::{Context, Result};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{change_account_stop, org_person_account};
use lorebay_core::{ChangeConsumer, Event, LibraryState, PERSON_ADDED, PERSON_REMOVED};
use sea_orm::DatabaseTransaction;

#[derive(Default)]
pub(crate) struct AccountStopConsumer {
    // The library's event log holds this consumer, so a strong handle would never drop.
    library: OnceLock<Weak<LibraryState>>,
}

impl AccountStopConsumer {
    pub(crate) fn bind(&self, library: &Arc<LibraryState>) -> Result<()> {
        self.library
            .set(Arc::downgrade(library))
            .map_err(|_| anyhow::anyhow!("account stop consumer library is already bound"))
    }
}

impl ChangeConsumer for AccountStopConsumer {
    fn name(&self) -> &str {
        "lorebayd_account_stop"
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        async move {
            for event in events {
                let stopped = match event.kind.as_str() {
                    kind if kind == PERSON_REMOVED.name => true,
                    kind if kind == PERSON_ADDED.name => false,
                    _ => continue,
                };
                let Some(tenant_id) = event.tenant_id else {
                    continue;
                };
                let Some(person_id) = event
                    .refs
                    .record
                    .as_ref()
                    .filter(|record| record.kind == "person")
                    .map(|record| record.id)
                else {
                    continue;
                };
                let Some(account_id) =
                    org_person_account(transaction, tenant_id, person_id).await?
                else {
                    continue;
                };
                let library = self
                    .library
                    .get()
                    .and_then(Weak::upgrade)
                    .context("account stop consumer library is not bound")?;
                library
                    .run_consumer_write(transaction, async |write| {
                        change_account_stop(write, account_id, stopped).await
                    })
                    .await?;
            }
            Ok(())
        }
        .boxed()
    }
}
