use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

use crate::Config;

/// Fans change hints out to every process's streams.
pub trait LiveBus: Send + Sync {
    fn capabilities(&self) -> LiveBusCapabilities;

    fn publish(&self, hint: Hint) -> BoxFuture<'_, Result<()>>;

    /// Yields every hint published from now on, by any process.
    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, Hint>>>;
}

/// Says that something changed, with no content.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Hint {
    pub tenant_id: String,
    pub account_id: Option<String>,
    pub topic: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveBusCapabilities {
    /// Whether hints reach every process.
    pub multi_replica: bool,
}

// TODO(#345): replace with the in-process bus.
pub struct RefusingBus;

impl LiveBus for RefusingBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
    }

    fn publish(&self, _hint: Hint) -> BoxFuture<'_, Result<()>> {
        refuse()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, Hint>>> {
        refuse()
    }
}

pub fn default_live_bus(_config: &Config) -> Arc<dyn LiveBus> {
    Arc::new(RefusingBus)
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("live bus").into())).boxed()
}
