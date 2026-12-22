use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_core::{ChangeConsumer, Entitlements, LiveBus, REQUEST_HELD, REQUEST_HOLD_TAKEN_BACK};
use lorebay_notifications::{
    Instance, Notifier, PipelineSettings, RecipientDirectory, TypeRegistry,
    consumers as build_notification_consumers, digest_defaults_consumer,
};
use lorebay_renderer::PreviewKind;
use lorebay_types::{Clock, Parts, Released, Surface};

use crate::ServerConfig;

pub(crate) fn oss_consumers(
    config: &ServerConfig,
    bus: &Arc<dyn LiveBus>,
    entitlements: &Arc<dyn Entitlements>,
    clock: &Arc<dyn Clock>,
    renderer: &[PreviewKind],
) -> Vec<Arc<dyn ChangeConsumer>> {
    let audit_kinds = [
        lorebay_core::event_kinds(),
        lorebay_auth::event_kinds(),
        lorebay_audit::event_kinds(),
    ]
    .into_iter()
    .flat_map(|kinds| kinds.into_iter())
    // A held decision records nothing until it settles.
    .filter(|(kind, _)| kind != REQUEST_HELD.name && kind != REQUEST_HOLD_TAKEN_BACK.name)
    .collect();
    [
        lorebay_core::consumers(&config.core, renderer),
        vec![lorebay_core::change_index_consumer(
            bus.clone(),
            [lorebay_auth::event_kinds(), lorebay_audit::event_kinds()],
        )],
        lorebay_live::consumers(
            bus.clone(),
            [lorebay_core::event_kinds(), lorebay_auth::event_kinds()]
                .into_iter()
                .flatten()
                .collect(),
        ),
        vec![digest_defaults_consumer(
            clock.clone(),
            config.timers.digest,
        )],
        lorebay_audit::consumers(entitlements.clone(), bus.clone(), audit_kinds),
    ]
    .concat()
}

pub(crate) fn notification_consumers(
    parts: &Parts,
    config: &ServerConfig,
    bus: &Arc<dyn LiveBus>,
    directory: &Arc<dyn RecipientDirectory>,
    instances: &[Instance],
) -> Result<Vec<Arc<dyn ChangeConsumer>>> {
    let registry = parts
        .get::<Arc<TypeRegistry>>()
        .context("missing TypeRegistry")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let notifier = parts
        .get::<Arc<dyn Notifier>>()
        .context("missing Notifier")?;
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let settings = PipelineSettings::builder()
        .directory(directory.clone())
        .bus(bus.clone())
        .released(Arc::new(move |surface| released.contains(surface))
            as Arc<dyn Fn(Surface) -> bool + Send + Sync>)
        .notifier(notifier.capabilities())
        .clock(clock)
        .digest_timer(config.timers.digest)
        .build();
    Ok(build_notification_consumers(
        &registry, &settings, instances,
    ))
}
