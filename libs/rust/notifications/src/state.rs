use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::{LibraryState, LiveBus};
use lorebay_database::Database;
use lorebay_types::{Bases, Clock, Parts, Released};
use tracing::error;
use typed_builder::TypedBuilder;
use url::Url;

use crate::{
    Config, DEFAULT_DIGEST_TIMER, DigestTimer, NotificationHistory, Notifier, RecipientDirectory,
    TypeRegistry, UnsubscribeKeys,
};

/// What the Inbox, notification settings, and unsubscribe routes share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationsState {
    pub bus: Arc<dyn LiveBus>,
    pub clock: Arc<dyn Clock>,
    pub database: Database,
    #[builder(default = DEFAULT_DIGEST_TIMER)]
    pub digest_timer: Duration,
    #[builder(default = NotificationHistory::default())]
    pub history: NotificationHistory,
    pub directory: Arc<dyn RecipientDirectory>,
    pub library: LibraryState,
    pub notifier: Arc<dyn Notifier>,
    pub registry: Arc<TypeRegistry>,
    pub released: Released,
    #[builder(default = None)]
    pub unsubscribe_keys: Option<UnsubscribeKeys>,
    #[builder(default = None)]
    pub web_base: Option<Url>,
}

impl Debug for NotificationsState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationsState")
            .field("digest_timer", &self.digest_timer)
            .field("has_unsubscribe_keys", &self.unsubscribe_keys.is_some())
            .field("has_web_base", &self.web_base.is_some())
            .finish_non_exhaustive()
    }
}

/// Assembles notifications route state from the host's finished startup parts.
pub fn state(parts: &Parts) -> Result<NotificationsState> {
    let config = parts
        .get::<Config>()
        .context("missing notifications Config")?;
    let unsubscribe_keys = match parts.get::<Option<UnsubscribeKeys>>() {
        Some(keys) => keys,
        None => match UnsubscribeKeys::from_config(&config) {
            Ok(keys) => keys,
            Err(error) => {
                error!(
                    %error,
                    "could not load notification unsubscribe keys; category unsubscribes are disabled"
                );
                None
            }
        },
    };
    Ok(NotificationsState::builder()
        .bus(parts.get::<Arc<dyn LiveBus>>().context("missing LiveBus")?)
        .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
        .database(parts.get::<Database>().context("missing Database")?)
        .digest_timer(parts.get::<DigestTimer>().context("missing DigestTimer")?.0)
        .history(
            parts
                .get::<NotificationHistory>()
                .context("missing NotificationHistory")?,
        )
        .directory(
            parts
                .get::<Arc<dyn RecipientDirectory>>()
                .context("missing RecipientDirectory")?,
        )
        .library(
            parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
        )
        .notifier(
            parts
                .get::<Arc<dyn Notifier>>()
                .context("missing Notifier")?,
        )
        .registry(
            parts
                .get::<Arc<TypeRegistry>>()
                .context("missing TypeRegistry")?,
        )
        .released(parts.get::<Released>().context("missing Released")?)
        .unsubscribe_keys(unsubscribe_keys)
        .web_base(Some(parts.get::<Bases>().context("missing Bases")?.web))
        .build())
}
