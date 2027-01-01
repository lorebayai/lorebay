use std::fmt;
use std::sync::{Arc, OnceLock};

use opentelemetry::trace::TraceContextExt;
use tracing::dispatcher::WeakDispatch;
use tracing::{Dispatch, Event, Subscriber};
use tracing_opentelemetry::get_otel_context;
use tracing_subscriber::fmt::format::{Format, FormatEvent, FormatFields, Json, Writer};
use tracing_subscriber::fmt::{self as subscriber_fmt, FmtContext};
use tracing_subscriber::layer::Layer;
use tracing_subscriber::registry::LookupSpan;

pub(crate) struct DispatchCapture(pub(crate) Arc<OnceLock<WeakDispatch>>);

impl<S: Subscriber> Layer<S> for DispatchCapture {
    fn on_register_dispatch(&self, subscriber: &Dispatch) {
        let _ = self.0.set(subscriber.downgrade());
    }
}

pub(crate) struct TraceIdJsonFormat {
    inner: Format<Json>,
    dispatch: Arc<OnceLock<WeakDispatch>>,
}

impl TraceIdJsonFormat {
    pub(crate) fn new(dispatch: Arc<OnceLock<WeakDispatch>>) -> Self {
        Self {
            inner: subscriber_fmt::format().json(),
            dispatch,
        }
    }
}

impl<S, N> FormatEvent<S, N> for TraceIdJsonFormat
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        // Call `get_otel_context` before any span `Extensions` borrow is taken, and via the
        // captured `WeakDispatch` because `dispatcher::get_default` returns `Dispatch::none()`
        // inside event dispatch.
        let ids = ctx.parent_span().map(|span| span.id()).and_then(|id| {
            let dispatch = self.dispatch.get()?.upgrade()?;
            let cx = get_otel_context(&id, &dispatch)?;
            let span = cx.span();
            let sc = span.span_context();
            (sc.is_valid() && sc.is_sampled())
                .then(|| (sc.trace_id().to_string(), sc.span_id().to_string()))
        });
        let Some((trace_id, span_id)) = ids else {
            return self.inner.format_event(ctx, writer, event);
        };
        let mut line = String::new();
        self.inner
            .format_event(ctx, Writer::new(&mut line), event)?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let Some(prefix) = trimmed.strip_suffix('}') else {
            return writer.write_str(&line);
        };
        writer.write_str(prefix)?;
        if !prefix.ends_with('{') {
            writer.write_char(',')?;
        }
        writeln!(writer, r#""trace_id":"{trace_id}","span_id":"{span_id}"}}"#)
    }
}
