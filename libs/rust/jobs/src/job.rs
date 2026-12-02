use anyhow::Result;
use futures_util::future::BoxFuture;
use sea_orm::DatabaseConnection;
use typed_builder::TypedBuilder;

/// Work a server runs in the background, once at a time across processes under its key's lease.
pub trait Job: Send + Sync {
    /// Names the job and its lease; unique across every job a server registers.
    fn key(&self) -> &str;

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JobContext {
    pub database: DatabaseConnection,
}
