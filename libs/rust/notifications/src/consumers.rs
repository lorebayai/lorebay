use std::sync::Arc;

use lorebay_core::ChangeConsumer;

use crate::Config;

pub fn consumers(_config: &Config) -> Vec<Arc<dyn ChangeConsumer>> {
    // TODO(#345): return the notification pipeline consumer.
    Vec::new()
}
