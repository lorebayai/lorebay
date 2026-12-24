use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::{LibraryState, LiveBus};
use lorebay_database::{Database, RetentionRule};
use lorebay_jobs::{Job, RetentionJob};
use lorebay_notifications::{
    DeliverySettings, DigestSections, Notifier, RecipientDirectory, TypeRegistry, UnsubscribeKeys,
    jobs as build_notification_jobs,
};
use lorebay_types::{Bases, Clock, Parts, Released, Surface};

use crate::ServerConfig;
use crate::digest_sections::ServerDigestSections;
use crate::previews;

const CREDENTIAL_CLEANUP_INTERVAL: Duration = Duration::from_secs(300);

pub(crate) fn oss_jobs(config: &ServerConfig, clock: Arc<dyn Clock>) -> Vec<Arc<dyn Job>> {
    [
        lorebay_core::jobs(),
        vec![Arc::new(
            RetentionJob::new(oss_retention_rules(config), clock)
                .with_precise_rules(lorebay_core::retention_rules(&config.core)),
        )],
        lorebay_auth::jobs(
            CREDENTIAL_CLEANUP_INTERVAL,
            config.timers.oauth_client_unused,
        ),
    ]
    .concat()
}

pub(crate) fn notification_jobs(
    parts: &Parts,
    config: &ServerConfig,
    bus: &Arc<dyn LiveBus>,
    directory: &Arc<dyn RecipientDirectory>,
) -> Result<Vec<Arc<dyn Job>>> {
    let database = parts.get::<Database>().context("missing Database")?;
    let library = parts
        .get::<LibraryState>()
        .context("missing LibraryState")?;
    let registry = parts
        .get::<Arc<TypeRegistry>>()
        .context("missing TypeRegistry")?;
    let notifier = parts
        .get::<Arc<dyn Notifier>>()
        .context("missing Notifier")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let bases = parts.get::<Bases>().context("missing Bases")?;
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let unsubscribe_keys = parts
        .get::<Option<UnsubscribeKeys>>()
        .context("missing parsed UnsubscribeKeys")?;
    let settings = DeliverySettings::builder()
        .notifier(notifier)
        .directory(directory.clone())
        .sections(Arc::new(ServerDigestSections::new(
            database,
            library,
            bases.web.clone(),
        )) as Arc<dyn DigestSections>)
        .released(Arc::new(move |surface| released.contains(surface))
            as Arc<dyn Fn(Surface) -> bool + Send + Sync>)
        .web_base(Some(bases.web))
        .unsubscribe_keys(unsubscribe_keys)
        .clock(clock)
        .build();
    Ok(build_notification_jobs(
        registry,
        settings,
        bus.clone(),
        config.timers.digest,
    ))
}

fn oss_retention_rules(config: &ServerConfig) -> Vec<RetentionRule> {
    [
        lorebay_http::retention_rules(&config.http),
        lorebay_auth::retention_rules(&config.identity, config.timers.sign_in_retention),
        lorebay_notifications::retention_rules(&config.notifications),
        lorebay_audit::retention_rules(),
        lorebay_storage::retention_rules(&config.storage),
        previews::retention_rules(),
    ]
    .concat()
}
