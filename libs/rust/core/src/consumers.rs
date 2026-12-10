use std::sync::Arc;

use crate::{ChangeConsumer, Config};

pub fn consumers(_config: &Config) -> Vec<Arc<dyn ChangeConsumer>> {
    // TODO(#589): return the previews consumer.
    Vec::new()
}
