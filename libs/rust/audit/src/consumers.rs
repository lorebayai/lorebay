use std::sync::Arc;

use lorebay_core::ChangeConsumer;

pub fn consumers() -> Vec<Arc<dyn ChangeConsumer>> {
    // TODO(#354): return the audit consumer, gated by the Entitlements answer for audit.
    Vec::new()
}
