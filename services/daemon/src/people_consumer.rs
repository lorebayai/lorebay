use std::sync::{Arc, OnceLock, Weak};

use anyhow::{Context, Result};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{change_account_stop, org_person_account};
use lorebay_core::{
    ChangeConsumer, Event, LibraryState, PERSON_ADDED, PERSON_CHANGED, PERSON_REMOVED,
};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use crate::person_grants::set_person_grants;

/// In the write that changes who is in the org, stops or restarts their account and sets their
/// grants.
pub(crate) struct PeopleConsumer {
    // The library's event log holds this consumer, so a strong handle would never drop.
    library: OnceLock<Weak<LibraryState>>,
    reach: bool,
}

impl PeopleConsumer {
    pub(crate) fn new(reach: bool) -> Self {
        Self {
            library: OnceLock::new(),
            reach,
        }
    }

    pub(crate) fn bind(&self, library: &Arc<LibraryState>) -> Result<()> {
        self.library
            .set(Arc::downgrade(library))
            .map_err(|_| anyhow::anyhow!("people consumer library is already bound"))
    }

    fn library(&self) -> Result<Arc<LibraryState>> {
        self.library
            .get()
            .and_then(Weak::upgrade)
            .context("people consumer library is not bound")
    }

    async fn set_stop(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        person_id: Uuid,
        stopped: bool,
    ) -> Result<()> {
        let Some(account_id) = org_person_account(transaction, tenant_id, person_id).await? else {
            return Ok(());
        };
        self.library()?
            .run_consumer_write(transaction, async |write| {
                change_account_stop(write, account_id, stopped).await
            })
            .await
    }

    async fn set_grants(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        person_id: Uuid,
    ) -> Result<()> {
        self.library()?
            .run_consumer_write(transaction, async |write| {
                set_person_grants(write, tenant_id, person_id, self.reach).await
            })
            .await
    }
}

impl ChangeConsumer for PeopleConsumer {
    fn name(&self) -> &str {
        "lorebayd_people"
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        async move {
            for event in events {
                let kind = event.kind.as_str();
                let added = kind == PERSON_ADDED.name;
                let removed = kind == PERSON_REMOVED.name;
                let role_changed = kind == PERSON_CHANGED.name
                    && event
                        .metadata
                        .get("after")
                        .is_some_and(|after| after.get("role").is_some());
                if !(added || removed || role_changed) {
                    continue;
                }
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
                if added || removed {
                    self.set_stop(transaction, tenant_id, person_id, removed)
                        .await?;
                }
                if added || role_changed {
                    self.set_grants(transaction, tenant_id, person_id).await?;
                }
            }
            Ok(())
        }
        .boxed()
    }
}
