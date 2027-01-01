use std::collections::BTreeSet;
use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::Result;
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use futures_util::Stream;
use futures_util::future::BoxFuture;
use futures_util::stream;
use lorebay_core::Scope;
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(crate) use self::mailbox::{Mailbox, PresencePermission, Queue};
use crate::Settings;
use crate::hub::Link;
use crate::metrics::{LiveMetrics, StreamGuard};

mod mailbox;
mod wire;

/// Answers, in order, whether the stream's person may still read each scope.
/// A failed check or an answer of the wrong length withholds updates until a fresh check succeeds.
pub trait ScopeCheck: Send + Sync {
    fn check<'a>(&'a self, scopes: &'a [Scope]) -> BoxFuture<'a, Result<Vec<bool>>>;
}

/// Whether a page participates in live-view presence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StreamPresence {
    #[default]
    Announced,
    Withheld,
}

/// The scopes a stream carries, fixed when it opens.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StreamScopes {
    /// The account revision read before this stream opens.
    #[builder(default = 0)]
    pub initial_display_revision: i64,
    /// How long ago the page's read can have begun; the stream first sends what it missed since.
    #[builder(default = None)]
    pub read_age: Option<Duration>,
    #[builder(default = StreamPresence::Announced)]
    pub presence: StreamPresence,
    pub account_id: Uuid,
    #[builder(default = None)]
    pub tenant_id: Option<Uuid>,
    #[builder(default = None)]
    pub space_id: Option<Uuid>,
    #[builder(default = None)]
    pub live_view: Option<LiveViewScope>,
    /// At most the first `live.advanced.spaces_followed` spaces, in the page's order.
    #[builder(default = Vec::new())]
    pub switcher: Vec<Uuid>,
}

/// The view's object and the person who holds it open.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveViewScope {
    pub object_id: Uuid,
    pub person_id: Uuid,
}

/// What a stream sends a page: scope names and places, never IDs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Frame {
    Access { scope: PageScope },
    End { reason: EndReason },
    Hints(Vec<(PageScope, BTreeSet<String>)>),
    Resync(Option<Vec<PageScope>>),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PageScope {
    LiveView,
    Person,
    Space,
    Switcher { place: usize },
    Tenant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndReason {
    ScopeLost,
    Shutdown,
    TokenExpired,
}

/// A page's live stream, bounded and rechecked.
pub struct LiveStream {
    link: Option<Link>,
    guard: Option<StreamGuard>,
    keep_alive: Duration,
    queued_changes: usize,
}

impl LiveStream {
    /// Sends a flat event per scope, a keep-alive while idle, and one final end.
    pub fn into_sse(mut self) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
        let keep_alive = KeepAlive::new()
            .interval(self.keep_alive)
            .text("keep-alive");
        // Pull one event at a time so a terminal or access frame can preempt unsent hints.
        let events = stream::poll_fn(move |cx| {
            self.poll_frame(cx, 1)
                .map(|frame| frame.and_then(wire::event).map(Ok))
        });
        Sse::new(events).keep_alive(keep_alive)
    }

    pub(crate) fn new(link: Link, settings: &Settings, metrics: &LiveMetrics) -> Self {
        Self {
            link: Some(link),
            guard: Some(StreamGuard::new(metrics.clone())),
            keep_alive: settings.keep_alive,
            queued_changes: settings.queued_changes,
        }
    }

    fn poll_frame(&mut self, cx: &Context<'_>, limit: usize) -> Poll<Option<Frame>> {
        let Some(link) = &self.link else {
            return Poll::Ready(None);
        };
        let next = link.mailbox.poll_frame(cx, limit, link.end_reason());
        if let Poll::Ready(Some(Frame::End { reason })) = &next {
            self.link.take();
            if let Some(guard) = self.guard.take() {
                guard.close(*reason);
            }
        }
        next
    }
}

impl Stream for LiveStream {
    type Item = Frame;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let limit = self.queued_changes;
        self.poll_frame(cx, limit)
    }
}

pub(crate) const ACCESS_KIND: &str = "access";
