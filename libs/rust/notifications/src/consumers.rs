use std::sync::Arc;

use lorebay_core::ChangeConsumer;

use crate::Config;

pub fn consumers(_config: &Config) -> Vec<Arc<dyn ChangeConsumer>> {
    // TODO(#355): return the notifications consumer built with the server's registry.
    Vec::new()
}
