use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, ensure};
use futures_util::future::BoxFuture;
use lorebay_auth::{account_language_in, confirm_link_email_in, confirm_link_send_in};
use lorebay_core::Event;
use lorebay_database::{Database, begin_read};
use lorebay_messages::{Message, Value, message};
use lorebay_notifications::{AddressRead, AddressedSend, ConfirmLinkNotice, Fields, RenderContext};
use lorebay_types::{Clock, HashKey};
use sea_orm::DatabaseTransaction;
use url::Url;
use uuid::Uuid;

use crate::{ConfirmLinkPage, messages};

pub(crate) struct ServerConfirmLinkReader {
    database: OnceLock<Database>,
    key: HashKey,
    clock: Arc<dyn Clock>,
    pages: Vec<Arc<dyn ConfirmLinkPage>>,
}

impl ServerConfirmLinkReader {
    pub(crate) fn new(
        key: HashKey,
        clock: Arc<dyn Clock>,
        pages: Vec<Arc<dyn ConfirmLinkPage>>,
    ) -> Self {
        Self {
            database: OnceLock::new(),
            key,
            clock,
            pages,
        }
    }

    pub(crate) fn bind(&self, database: Database) -> Result<()> {
        self.database
            .set(database)
            .map_err(|_| anyhow::anyhow!("confirm link reader is already bound"))
    }

    async fn read(&self) -> Result<DatabaseTransaction> {
        let database = self
            .database
            .get()
            .context("confirm link reader is not bound")?;
        Ok(begin_read(database.connection()).await?)
    }

    async fn page(&self, tx: &DatabaseTransaction, link: Uuid) -> Result<String> {
        for resolver in &self.pages {
            if let Some(page) = resolver.confirm_link_page(tx, link).await? {
                return Ok(page);
            }
        }
        Ok("/sign-in/setup".to_owned())
    }
}

impl AddressRead for ServerConfirmLinkReader {
    fn address<'a>(&'a self, event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let record = event
                .refs
                .record
                .as_ref()
                .filter(|record| record.kind == "setup_link_confirm")
                .context("confirm link event is missing its record")?;
            let tx = self.read().await?;
            let email = confirm_link_email_in(&tx, record.id).await?;
            tx.commit().await?;
            Ok(email)
        })
    }

    fn send<'a>(
        &'a self,
        id: Uuid,
        context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>> {
        Box::pin(async move {
            let tx = self.read().await?;
            let Some(send) = confirm_link_send_in(&tx, &self.key, id, self.clock.now()).await?
            else {
                tx.commit().await?;
                return Ok(AddressedSend::Ended);
            };
            let page = self.page(&tx, send.setup_link_id).await?;
            // The address may have no account, so the mail speaks the asking account's language.
            let language = account_language_in(&tx, send.account_id).await?;
            tx.commit().await?;
            let url = confirm_url(context, &page, send.code.expose())?;
            let action = ConfirmLinkNotice::action(&send.org, url);
            Ok(AddressedSend::Owed {
                action: Some(action),
                fields: Fields::default(),
                names: BTreeMap::from([(send.tenant_id, Value::Text(send.org))]),
                language,
            })
        })
    }

    fn reason(&self) -> Option<Message> {
        Some(message!(messages, "server-confirm-link-reason"))
    }
}

fn confirm_url(context: &RenderContext, page: &str, code: &str) -> Result<Url> {
    let path = page
        .strip_prefix('/')
        .context("confirm link page must be an absolute path")?;
    ensure!(
        !page.contains("//")
            && !path.contains(['?', '#', '\\'])
            && !path.chars().any(char::is_control)
            && !path.split('/').any(|segment| matches!(segment, "." | "..")),
        "invalid confirm link page"
    );
    let mut url = context
        .web_base
        .clone()
        .context("missing web base for confirm link")?;
    url.path_segments_mut()
        .map_err(|()| anyhow::anyhow!("invalid web base for confirm link"))?
        .pop_if_empty()
        .extend(path.split('/'));
    url.query_pairs_mut().append_pair("code", code);
    Ok(url)
}
