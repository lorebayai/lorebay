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
use crate::hub::Link;

mod mailbox;
mod wire;

/// Scope hints a page can queue before refetching.
pub const QUEUE_LIMIT: usize = 100;
pub const RESYNC_EVERY: Duration = Duration::from_secs(5);
pub const RECHECK_AFTER: Duration = Duration::from_secs(1);
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);
pub const SWITCHER_LIMIT: usize = 100;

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
    /// At most the first `SWITCHER_LIMIT` spaces, in the page's order.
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
}

impl LiveStream {
    /// Sends a flat event per scope, a keep-alive every 15 seconds while idle, and one final end.
    pub fn into_sse(mut self) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
        // Pull one event at a time so a terminal or access frame can preempt unsent hints.
        let events = stream::poll_fn(move |cx| {
            self.poll_frame(cx, 1)
                .map(|frame| frame.and_then(wire::event).map(Ok))
        });
        Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE).text("keep-alive"))
    }

    pub(crate) fn new(link: Link) -> Self {
        Self { link: Some(link) }
    }

    fn poll_frame(&mut self, cx: &Context<'_>, limit: usize) -> Poll<Option<Frame>> {
        let Some(link) = &self.link else {
            return Poll::Ready(None);
        };
        let next = link.mailbox.poll_frame(cx, limit, link.end_reason());
        if matches!(next, Poll::Ready(Some(Frame::End { .. }))) {
            self.link.take();
        }
        next
    }
}

impl Stream for LiveStream {
    type Item = Frame;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.poll_frame(cx, QUEUE_LIMIT)
    }
}

pub(crate) const ACCESS_KIND: &str = "access";
