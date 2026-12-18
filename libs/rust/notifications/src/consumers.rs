use std::sync::Arc;

use lorebay_core::ChangeConsumer;

use crate::{Instance, NotificationConsumer, PipelineSettings, TypeRegistry};

/// Builds one log consumer per active or building generation instance.
pub fn consumers(
    registry: &Arc<TypeRegistry>,
    settings: &PipelineSettings,
    instances: &[Instance],
) -> Vec<Arc<dyn ChangeConsumer>> {
    instances
        .iter()
        .cloned()
        .map(|instance| {
            Arc::new(NotificationConsumer::for_instance(
                registry.clone(),
                settings.clone(),
                instance,
            )) as Arc<dyn ChangeConsumer>
        })
        .collect()
}
