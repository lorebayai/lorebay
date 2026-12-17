use std::sync::Arc;

use lorebay_core::{ChangeConsumer, Entitlements, LiveBus};
use lorebay_types::Clock;

use crate::ServerConfig;

pub(crate) fn oss_consumers(
    config: &ServerConfig,
    bus: &Arc<dyn LiveBus>,
    entitlements: &Arc<dyn Entitlements>,
    clock: &Arc<dyn Clock>,
) -> Vec<Arc<dyn ChangeConsumer>> {
    let audit_kinds = [
        lorebay_core::event_kinds(),
        lorebay_auth::event_kinds(),
        lorebay_audit::event_kinds(),
    ]
    .into_iter()
    .flat_map(|kinds| kinds.into_iter())
    .collect();
    [
        lorebay_core::consumers(&config.core),
        lorebay_live::consumers(
            bus.clone(),
            [lorebay_core::event_kinds(), lorebay_auth::event_kinds()]
                .into_iter()
                .flatten()
                .collect(),
        ),
        lorebay_notifications::consumers(&config.notifications),
        vec![lorebay_notifications::digest_defaults_consumer(
            clock.clone(),
            config.timers.digest,
        )],
        lorebay_audit::consumers(entitlements.clone(), bus.clone(), audit_kinds),
    ]
    .concat()
}
