use std::sync::Arc;

use lorebay_renderer::PreviewKind;

use crate::{ChangeConsumer, previews_consumer};

/// Hosts pass the renderer kinds and the `files.largest_preview` their preview reads use.
pub fn consumers(renderer: &[PreviewKind], largest_preview: u64) -> Vec<Arc<dyn ChangeConsumer>> {
    vec![previews_consumer(renderer.to_vec(), largest_preview)]
}
