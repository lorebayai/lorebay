use std::sync::Arc;

use lorebay_renderer::PreviewKind;

use crate::{ChangeConsumer, Config, previews_consumer};

/// Hosts pass the same renderer kinds used by their preview reads.
pub fn consumers(_config: &Config, renderer: &[PreviewKind]) -> Vec<Arc<dyn ChangeConsumer>> {
    vec![previews_consumer(renderer.to_vec())]
}
