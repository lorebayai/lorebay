use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_core::{
    ChangeConsumer, Entitlements, LiveBus, MEMBER_FORMER_OWNER_RETURNED, REQUEST_ANSWER_NOT_SENT,
    REQUEST_HELD, REQUEST_HOLD_TAKEN_BACK,
};
use lorebay_notifications::{
    EmailSettings, Instance, NotificationHistory, Notifier, PipelineSettings, RecipientDirectory,
    TypeRegistry, consumers as build_notification_consumers, digest_defaults_consumer,
};
use lorebay_renderer::PreviewKind;
use lorebay_types::{Clock, Parts, Released, Surface};

/// The host's declared part of the notifications handler version.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NotificationHandlerVersion(pub(crate) i32);

pub(crate) fn oss_consumers(
    parts: &Parts,
    bus: &Arc<dyn LiveBus>,
    entitlements: &Arc<dyn Entitlements>,
    clock: &Arc<dyn Clock>,
    renderer: &[PreviewKind],
) -> Result<Vec<Arc<dyn ChangeConsumer>>> {
    let emails = parts
        .get::<EmailSettings>()
        .context("missing EmailSettings")?;
    let live = parts
        .get::<lorebay_live::Settings>()
        .context("missing live Settings")?;
    let settings = parts
        .get::<lorebay_core::Settings>()
        .context("missing Core Settings")?;
    let audit_kinds = [
        lorebay_core::event_kinds(),
        lorebay_auth::event_kinds(),
        lorebay_audit::event_kinds(),
    ]
    .into_iter()
    .flat_map(|kinds| kinds.into_iter())
    // A held decision records nothing until it settles.
    .filter(|(kind, _)| {
        ![
            MEMBER_FORMER_OWNER_RETURNED.name,
            REQUEST_ANSWER_NOT_SENT.name,
            REQUEST_HELD.name,
            REQUEST_HOLD_TAKEN_BACK.name,
        ]
        .contains(&kind.as_str())
    })
    .collect();
    Ok([
        lorebay_core::consumers(renderer, settings.files.largest_preview),
        vec![lorebay_core::change_index_consumer(
            bus.clone(),
            [lorebay_auth::event_kinds(), lorebay_audit::event_kinds()],
            settings.spaces.changes_grouped_within,
        )],
        lorebay_live::consumers(
            bus.clone(),
            [lorebay_core::event_kinds(), lorebay_auth::event_kinds()]
                .into_iter()
                .flatten()
                .collect(),
            live.reload_after,
        ),
        vec![digest_defaults_consumer(clock.clone(), emails)],
        lorebay_audit::consumers(entitlements.clone(), bus.clone(), audit_kinds),
    ]
    .concat())
}

pub(crate) fn notification_consumers(
    parts: &Parts,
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
    let host_handler_version = parts
        .get::<NotificationHandlerVersion>()
        .context("missing NotificationHandlerVersion")?
        .0;
    let settings = PipelineSettings::builder()
        .directory(directory.clone())
        .bus(bus.clone())
        .released(Arc::new(move |surface| released.contains(surface))
            as Arc<dyn Fn(Surface) -> bool + Send + Sync>)
        .host_handler_version(host_handler_version)
        .notifier(notifier.capabilities())
        .clock(clock)
        .history(
            parts
                .get::<NotificationHistory>()
                .context("missing NotificationHistory")?,
        )
        .emails(
            parts
                .get::<EmailSettings>()
                .context("missing EmailSettings")?,
        )
        .build();
    Ok(build_notification_consumers(
        &registry, &settings, instances,
    ))
}
