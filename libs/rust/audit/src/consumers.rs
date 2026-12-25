use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{ChangeConsumer, Entitlements, LiveBus};
use sea_orm::DatabaseExecutor;
use uuid::Uuid;

use crate::{AuditConsumer, AuditGate, AuditRetention};

/// The audit consumer for the Host's supplied kinds, gated by its Entitlements.
pub fn consumers(
    entitlements: Arc<dyn Entitlements>,
    bus: Arc<dyn LiveBus>,
    (kinds, kept): (BTreeMap<String, Vec<i16>>, AuditRetention),
) -> Vec<Arc<dyn ChangeConsumer>> {
    let gate = Arc::new(EntitlementsGate(entitlements));
    vec![Arc::new(
        AuditConsumer::new(gate, kinds, kept).with_bus(bus),
    )]
}

struct EntitlementsGate(Arc<dyn Entitlements>);

impl AuditGate for EntitlementsGate {
    fn records<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        self.0.audit_enabled(connection, tenant_id, at)
    }
}
