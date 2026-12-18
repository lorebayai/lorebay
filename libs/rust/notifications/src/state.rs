use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::LibraryState;
use lorebay_database::Database;
use lorebay_types::{Clock, Parts, Released};
use tracing::error;
use typed_builder::TypedBuilder;

use crate::{Config, DEFAULT_DIGEST_TIMER, DigestTimer, Notifier, TypeRegistry, UnsubscribeKeys};

/// What the Inbox, notification settings, and unsubscribe routes share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationsState {
    pub clock: Arc<dyn Clock>,
    pub database: Database,
    #[builder(default = DEFAULT_DIGEST_TIMER)]
    pub digest_timer: Duration,
    pub library: LibraryState,
    pub notifier: Arc<dyn Notifier>,
    pub registry: Arc<TypeRegistry>,
    pub released: Released,
    #[builder(default = None)]
    pub unsubscribe_keys: Option<UnsubscribeKeys>,
}

impl Debug for NotificationsState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationsState")
            .field("digest_timer", &self.digest_timer)
            .field("has_unsubscribe_keys", &self.unsubscribe_keys.is_some())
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
        .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
        .database(parts.get::<Database>().context("missing Database")?)
        .digest_timer(parts.get::<DigestTimer>().context("missing DigestTimer")?.0)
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
        .build())
}
