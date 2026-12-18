use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::LiveBus;
use lorebay_database::RetentionRule;
use lorebay_jobs::Job;
use lorebay_notifications::{
    DeliverySettings, DigestSections, NoDigestSections, Notifier, RecipientDirectory, TypeRegistry,
    UnsubscribeKeys, jobs as build_notification_jobs,
};
use lorebay_types::{Bases, Clock, Parts, Released, Surface};
use tracing::error;

use crate::ServerConfig;
use crate::previews;

pub(crate) fn oss_jobs(config: &ServerConfig, clock: Arc<dyn Clock>) -> Vec<Arc<dyn Job>> {
    [
        lorebay_core::jobs(),
        lorebay_jobs::jobs(oss_retention_rules(config), clock),
        lorebay_auth::jobs(
            Duration::from_secs(config.credential_cleanup_interval_seconds),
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
    let registry = parts
        .get::<Arc<TypeRegistry>>()
        .context("missing TypeRegistry")?;
    let notifier = parts
        .get::<Arc<dyn Notifier>>()
        .context("missing Notifier")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let bases = parts.get::<Bases>().context("missing Bases")?;
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let unsubscribe_keys = match UnsubscribeKeys::from_config(&config.notifications) {
        Ok(keys) => keys,
        Err(err) => {
            error!(error = %err, "could not load notification unsubscribe keys; category unsubscribes are disabled");
            None
        }
    };
    let settings = DeliverySettings::builder()
        .notifier(notifier)
        .directory(directory.clone())
        // TODO(#447): wire Core's DigestSections reader once #447 implements it.
        .sections(Arc::new(NoDigestSections) as Arc<dyn DigestSections>)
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
        lorebay_core::retention_rules(&config.core),
        lorebay_auth::retention_rules(&config.identity, config.timers.sign_in_retention),
        lorebay_notifications::retention_rules(&config.notifications),
        lorebay_audit::retention_rules(),
        lorebay_storage::retention_rules(&config.storage),
        previews::retention_rules(&config.previews),
    ]
    .concat()
}
