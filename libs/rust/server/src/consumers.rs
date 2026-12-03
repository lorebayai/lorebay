use std::sync::Arc;

use lorebay_core::ChangeConsumer;

use crate::ServerConfig;

pub(crate) fn oss_consumers(config: &ServerConfig) -> Vec<Arc<dyn ChangeConsumer>> {
    [
        lorebay_core::consumers(&config.core),
        lorebay_live::consumers(&config.live),
        lorebay_notifications::consumers(&config.notifications),
        lorebay_audit::consumers(&config.audit),
    ]
    .concat()
}
