use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::AgentSignInTimers;
use lorebay_core::{LibraryState, LiveBus};
use lorebay_database::{Database, RetentionRule};
use lorebay_jobs::{Job, RetentionJob};
use lorebay_messages::Catalogs;
use lorebay_notifications::{
    DeliverySettings, DigestSections, EmailSettings, Notifier, RecipientDirectory, TypeRegistry,
    UnsubscribeKeys, jobs as build_notification_jobs,
};
use lorebay_types::{Bases, Clock, Parts, Released, Surface};

use crate::digest_sections::ServerDigestSections;
use crate::preview_grants::PreviewGrantRetentionJob;

const CREDENTIAL_CLEANUP_INTERVAL: Duration = Duration::from_secs(300);

pub(crate) fn oss_jobs(parts: &Parts, clock: Arc<dyn Clock>) -> Result<Vec<Arc<dyn Job>>> {
    let agent_timers = parts
        .get::<AgentSignInTimers>()
        .context("missing AgentSignInTimers")?;
    let identity = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth Settings")?;
    Ok([
        lorebay_core::jobs(),
        vec![
            Arc::new(
                RetentionJob::new(oss_retention_rules(agent_timers.retention), clock.clone())
                    .with_precise_rules(lorebay_core::retention_rules()),
            ),
            Arc::new(PreviewGrantRetentionJob::new(clock)),
        ],
        lorebay_auth::jobs(CREDENTIAL_CLEANUP_INTERVAL, identity.oauth_client_unused),
    ]
    .concat())
}

pub(crate) fn notification_jobs(
    parts: &Parts,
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
    let emails = parts
        .get::<EmailSettings>()
        .context("missing EmailSettings")?;
    let unsubscribe_keys = parts
        .get::<Option<UnsubscribeKeys>>()
        .context("missing parsed UnsubscribeKeys")?;
    let catalogs = parts.get::<Arc<Catalogs>>().context("missing Catalogs")?;
    let settings = DeliverySettings::builder()
        .notifier(notifier)
        .directory(directory.clone())
        .sections(Arc::new(ServerDigestSections::new(
            database,
            library,
            bases.web.clone(),
            emails.quote.text,
        )) as Arc<dyn DigestSections>)
        .catalogs(catalogs)
        .released(Arc::new(move |surface| released.contains(surface))
            as Arc<dyn Fn(Surface) -> bool + Send + Sync>)
        .web_base(Some(bases.web))
        .unsubscribe_keys(unsubscribe_keys)
        .clock(clock)
        .emails(emails)
        .build();
    Ok(build_notification_jobs(registry, settings, bus.clone()))
}

fn oss_retention_rules(sign_in_retention: Duration) -> Vec<RetentionRule> {
    [
        lorebay_http::retention_rules(),
        lorebay_auth::retention_rules(sign_in_retention),
        lorebay_notifications::retention_rules(),
        lorebay_audit::retention_rules(),
        lorebay_storage::retention_rules(),
    ]
    .concat()
}
