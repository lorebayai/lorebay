use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{ChangeConsumer, Entitlements, event_kinds};
use sea_orm::DatabaseExecutor;
use uuid::Uuid;

use crate::{AuditConsumer, AuditGate};

/// The audit consumer for Core's kinds, recording where the server's Entitlements keep an audit log.
pub fn consumers(entitlements: Arc<dyn Entitlements>) -> Vec<Arc<dyn ChangeConsumer>> {
    let gate = Arc::new(EntitlementsGate(entitlements));
    vec![Arc::new(AuditConsumer::new(gate, event_kinds()))]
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
