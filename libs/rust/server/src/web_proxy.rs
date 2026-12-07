use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::{Result, bail};
use axum::body::{Body, Bytes};
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::{
    CONNECTION, CONTENT_LENGTH, HOST, HeaderName, HeaderValue, TRANSFER_ENCODING,
};
use axum::http::{HeaderMap, Method, Uri, Version};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Error, Router};
use http_body::{Body as HttpBody, Frame, SizeHint};
use hyper_rustls::{HttpsConnectorBuilder, MaybeHttpsStream};
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use lorebay_http::{BODY_IDLE_LIMIT, ProblemResponse, ROUTE_TIMEOUT, server_internal};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until};
use tower::BoxError;
use tower::timeout::Timeout;
use tower::util::BoxCloneSyncService;
use url::{Position, Url};

use crate::ServerConfig;

#[derive(Clone, Debug)]
pub(crate) struct WebProxy {
    client: Client<WebConnector, Body>,
    upstream: Uri,
    authority: HeaderValue,
}

type WebConnector = BoxCloneSyncService<Uri, MaybeHttpsStream<TokioIo<TcpStream>>, BoxError>;

impl WebProxy {
    pub fn new(config: &ServerConfig) -> Result<Option<Self>> {
        let Some(upstream) = config.web_process_origin()? else {
            return Ok(None);
        };
        let connector = HttpsConnectorBuilder::new()
            .try_with_platform_verifier()?
            .https_or_http()
            .enable_http1()
            .build();
        Ok(Some(Self {
            client: Client::builder(TokioExecutor::new())
                .pool_timer(TokioTimer::new())
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(8)
                .build(BoxCloneSyncService::new(Timeout::new(
                    connector,
                    ROUTE_TIMEOUT,
                ))),
            upstream: upstream.origin().ascii_serialization().parse::<Uri>()?,
            authority: Url::parse(&config.public_url)?[Position::BeforeHost..Position::AfterPort]
                .parse()?,
        }))
    }

    async fn forward(&self, request: Request) -> Result<Response> {
        let (mut parts, body) = request.into_parts();
        let mut endpoint = self.upstream.clone().into_parts();
        endpoint.path_and_query = parts.uri.path_and_query().cloned();
        strip_headers(&mut parts.headers);
        parts.headers.insert(HOST, self.authority.clone());
        let (progress, deadline) = watch::channel(Instant::now() + BODY_IDLE_LIMIT);
        let body = Body::new(Upload {
            inner: body,
            progress,
        });
        if !body.is_end_stream()
            && body.size_hint().exact().is_none()
            && !parts.headers.contains_key(CONTENT_LENGTH)
        {
            parts
                .headers
                .insert(TRANSFER_ENCODING, HeaderValue::from_static("chunked"));
        }
        parts.uri = Uri::from_parts(endpoint)?;
        parts.version = Version::HTTP_11;
        let sending = self.client.request(Request::from_parts(parts, body));
        tokio::pin!(sending);
        let upstream = tokio::select! {
            response = &mut sending => response?,
            _ = upload_timeout(deadline) => bail!("web upstream upload or headers stalled"),
        };
        let (mut parts, body) = upstream.into_parts();
        strip_headers(&mut parts.headers);
        Ok(Response::from_parts(parts, Body::new(body)))
    }
}

pub(crate) fn public_web(router: Router, proxy: Option<WebProxy>) -> Router {
    match proxy {
        Some(proxy) => router.layer(from_fn_with_state(proxy, dispatch)),
        None => router,
    }
}

async fn dispatch(State(proxy): State<WebProxy>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let native_branch = ["/api", "/mcp"].iter().any(|prefix| {
        path == *prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|tail| tail.starts_with('/'))
    });
    if request.extensions().get::<MatchedPath>().is_some()
        || native_branch
        || request.method() == Method::CONNECT
        || request.uri().scheme().is_some()
        || request.uri().authority().is_some()
        || !path.starts_with('/')
        || !request
            .uri()
            .path_and_query()
            .is_some_and(|target| target.as_str().starts_with('/'))
    {
        return next.run(request).await;
    }
    match proxy.forward(request).await {
        Ok(response) => response,
        Err(_) => ProblemResponse::from(server_internal()).into_response(),
    }
}

fn strip_headers(headers: &mut HeaderMap) {
    let names: Vec<_> = headers
        .get_all(CONNECTION)
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .filter_map(|name| HeaderName::from_bytes(name.trim_ascii()).ok())
        .chain(
            headers
                .keys()
                .filter(|name| name.as_str().starts_with("x-forwarded-"))
                .cloned(),
        )
        .collect();
    for name in names {
        headers.remove(name);
    }
    for name in [
        CONNECTION.as_str(),
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "forwarded",
        "x-real-ip",
        "lorebay-client-address",
    ] {
        headers.remove(name);
    }
}

struct Upload {
    inner: Body,
    progress: watch::Sender<Instant>,
}

impl HttpBody for Upload {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        let this = self.get_mut();
        let frame = Pin::new(&mut this.inner).poll_frame(cx);
        if frame.is_ready() {
            this.progress.send_replace(Instant::now() + BODY_IDLE_LIMIT);
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

async fn upload_timeout(mut deadline: watch::Receiver<Instant>) {
    loop {
        let expires = *deadline.borrow_and_update();
        tokio::select! {
            _ = sleep_until(expires) => return,
            changed = deadline.changed() => if changed.is_err() { sleep(ROUTE_TIMEOUT).await; return; },
        }
    }
}
