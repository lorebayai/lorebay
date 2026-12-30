use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_audit::AuditRetention;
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
use crate::preview_grants::{GrantTimes, PreviewGrantRetentionJob};
use crate::trim_job::TrimJob;

pub(crate) fn oss_jobs(parts: &Parts, clock: Arc<dyn Clock>) -> Result<Vec<Arc<dyn Job>>> {
    let identity = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth Settings")?;
    let core = parts
        .get::<lorebay_core::Settings>()
        .context("missing core Settings")?;
    let audit = parts
        .get::<AuditRetention>()
        .context("missing AuditRetention")?;
    let grant_times = parts.get::<GrantTimes>().context("missing GrantTimes")?;
    Ok([
        lorebay_core::jobs(),
        vec![
            Arc::new(TrimJob) as Arc<dyn Job>,
            Arc::new(
                RetentionJob::new(oss_retention_rules(&identity, audit), clock.clone())
                    .with_precise_rules(lorebay_core::retention_rules(&core)),
            ),
            Arc::new(PreviewGrantRetentionJob::new(
                clock,
                identity.browser_idle,
                grant_times.kept,
            )),
        ],
        lorebay_auth::jobs(&identity),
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
    let identity = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth Settings")?;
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
            (emails.quote.text, emails.digest_lines),
        )) as Arc<dyn DigestSections>)
        .catalogs(catalogs)
        .released(Arc::new(move |surface| released.contains(surface))
            as Arc<dyn Fn(Surface) -> bool + Send + Sync>)
        .web_base(Some(bases.web))
        .unsubscribe_keys(unsubscribe_keys)
        .clock(clock)
        .emails(emails)
        .build();
    Ok(build_notification_jobs(
        registry,
        settings,
        bus.clone(),
        identity.previous_email_clean_up_batch,
    ))
}

fn oss_retention_rules(
    identity: &lorebay_auth::Settings,
    audit: AuditRetention,
) -> Vec<RetentionRule> {
    [
        lorebay_http::retention_rules(),
        lorebay_auth::retention_rules(identity),
        lorebay_notifications::retention_rules(),
        lorebay_audit::retention_rules(audit),
        lorebay_storage::retention_rules(),
    ]
    .concat()
}
