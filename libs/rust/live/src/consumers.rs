use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use lorebay_core::{ChangeConsumer, LiveBus};

use crate::LiveHintConsumer;

pub fn consumers(
    bus: Arc<dyn LiveBus>,
    kinds: BTreeMap<String, Vec<i16>>,
    reload_after: Duration,
) -> Vec<Arc<dyn ChangeConsumer>> {
    vec![Arc::new(LiveHintConsumer::new(bus, kinds, reload_after))]
}
