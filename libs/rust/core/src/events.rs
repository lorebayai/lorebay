use anyhow::Result;
use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;

/// Reacts to the events each write records.
pub trait ChangeConsumer: Send + Sync {
    /// Runs after the write commits, once per event, from this consumer's own position.
    fn after_commit<'a>(&'a self, event: &'a Event) -> BoxFuture<'a, Result<()>>;

    /// Runs inside the write's transaction; an error fails the write.
    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>>;

    /// Names the consumer and its position; unique across every consumer a server registers.
    fn name(&self) -> &str;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Event {
    pub tenant_id: String,
    pub kind: String,
}
