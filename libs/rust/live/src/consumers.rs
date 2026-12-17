use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{ChangeConsumer, LiveBus};

use crate::LiveHintConsumer;

pub fn consumers(
    bus: Arc<dyn LiveBus>,
    kinds: BTreeMap<String, Vec<i16>>,
) -> Vec<Arc<dyn ChangeConsumer>> {
    vec![Arc::new(LiveHintConsumer::new(bus, kinds))]
}
