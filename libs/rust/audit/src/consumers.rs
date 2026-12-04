use std::sync::Arc;

use lorebay_core::ChangeConsumer;

use crate::Config;

pub fn consumers(_config: &Config) -> Vec<Arc<dyn ChangeConsumer>> {
    // TODO(#354): return the audit consumer when the server key audit turns it on.
    Vec::new()
}
