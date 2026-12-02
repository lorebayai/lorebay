use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

use crate::Config;

/// Delivers a rendered notification on a channel.
pub trait Notifier: Send + Sync {
    fn capabilities(&self) -> NotifierCapabilities;

    fn channels(&self) -> Vec<Channel>;

    fn deliver<'a>(&'a self, rendered: &'a RenderedNotification) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Email,
    Webhook,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotifierCapabilities {
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RenderedNotification {
    pub channel: Channel,
    pub recipient: String,
    pub subject: String,
    pub body: String,
}

/// Offers no channel: people read every notification in the Inbox.
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: Vec::new(),
        }
    }

    fn channels(&self) -> Vec<Channel> {
        Vec::new()
    }

    fn deliver<'a>(&'a self, _rendered: &'a RenderedNotification) -> BoxFuture<'a, Result<()>> {
        ready(Err(Unsupported("notifier").into())).boxed()
    }
}

pub fn default_notifier(_config: &Config) -> Arc<dyn Notifier> {
    Arc::new(NoNotifier)
}
