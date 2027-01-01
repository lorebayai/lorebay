use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{self, Duration};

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
use lorebay_http::{
    Config, HttpLimits, HttpRoute, ProblemResponse, REQUEST_ID_HEADER, RequestId,
    public_client_address, server_internal,
};
use lorebay_types::Bases;
use opentelemetry::global;
use opentelemetry::metrics::{Counter, Histogram};
use rustls::crypto::aws_lc_rs;
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until};
use tower::BoxError;
use tower::timeout::Timeout;
use tower::util::BoxCloneSyncService;
use url::Position;

use crate::ServerConfig;
use crate::bases::contains;
use crate::capacity::ServerLimits;

#[derive(Clone, Debug)]
pub(crate) struct WebProxy {
    client: Client<WebConnector, Body>,
    upstream: Uri,
    authority: HeaderValue,
    web_path: String,
    native_paths: Vec<String>,
    http: Config,
    limits: HttpLimits,
    duration: Histogram<f64>,
    errors: Counter<u64>,
}

type WebConnector = BoxCloneSyncService<Uri, MaybeHttpsStream<TokioIo<TcpStream>>, BoxError>;

impl WebProxy {
    pub fn new(
        config: &ServerConfig,
        bases: &Bases,
        (limits, server): (HttpLimits, ServerLimits),
    ) -> Result<Option<Self>> {
        let Some(upstream) = config.web_process_origin()? else {
            return Ok(None);
        };
        let connector = HttpsConnectorBuilder::new()
            .with_provider_and_platform_verifier(aws_lc_rs::default_provider())?
            .https_or_http()
            .enable_http1()
            .build();
        let meter = global::meter("lorebay-server");
        Ok(Some(Self {
            client: Client::builder(TokioExecutor::new())
                .pool_timer(TokioTimer::new())
                .pool_idle_timeout(server.proxy_idle)
                .pool_max_idle_per_host(server.proxy_connections)
                .build(BoxCloneSyncService::new(Timeout::new(
                    connector,
                    limits.request_timeout,
                ))),
            upstream: upstream.origin().ascii_serialization().parse::<Uri>()?,
            authority: bases.web[Position::BeforeHost..Position::AfterPort].parse()?,
            web_path: bases.web.path().trim_end_matches('/').to_owned(),
            native_paths: [&bases.api, &bases.mcp]
                .into_iter()
                .filter(|base| base.origin() == bases.web.origin())
                .map(|base| base.path().trim_end_matches('/').to_owned())
                .chain(["/.well-known/oauth-protected-resource".to_owned()])
                .chain(
                    bases
                        .previews
                        .is_none()
                        .then(|| format!("{}/previews", bases.web.path().trim_end_matches('/'))),
                )
                .collect(),
            http: config.http.clone(),
            limits,
            duration: meter
                .f64_histogram("lorebay.web_proxy.duration")
                .with_unit("s")
                .build(),
            errors: meter.u64_counter("lorebay.web_proxy.errors").build(),
        }))
    }

    async fn forward(&self, request: Request) -> Result<Response> {
        let (mut parts, body) = request.into_parts();
        let mut endpoint = self.upstream.clone().into_parts();
        endpoint.path_and_query = parts.uri.path_and_query().cloned();
        let client = parts.extensions.get::<SocketAddr>().map(|peer| {
            public_client_address(&parts.headers, peer.ip(), &self.http.trusted_proxies)
        });
        let request_id = parts.extensions.get::<RequestId>().cloned();
        strip_headers(&mut parts.headers);
        if let Some(client) = client {
            parts
                .headers
                .insert("x-forwarded-for", client.to_string().parse()?);
        }
        if let Some(request_id) = request_id {
            parts
                .headers
                .insert(REQUEST_ID_HEADER, request_id.as_header_value().clone());
        }
        parts.headers.insert(HOST, self.authority.clone());
        let idle = self.limits.body_idle;
        let (progress, deadline) = watch::channel(Instant::now() + idle);
        let body = Body::new(Upload {
            inner: body,
            progress,
            idle,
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
            _ = upload_timeout(deadline, self.limits.request_timeout) => {
                bail!("web upstream upload or headers stalled")
            }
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
    let native_branch = proxy
        .native_paths
        .iter()
        .any(|prefix| contains(prefix, path));
    if request.extensions().get::<MatchedPath>().is_some()
        || native_branch
        || !contains(&proxy.web_path, path)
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
    let started = time::Instant::now();
    let http_request_id = request
        .extensions()
        .get::<RequestId>()
        .map(|id| id.as_str().to_owned());
    let mut response = match proxy.forward(request).await {
        Ok(response) => response,
        Err(error) => {
            proxy.errors.add(1, &[]);
            tracing::error!(
                http_request_id = http_request_id.as_deref(),
                error = format_args!("{error:#}"),
                "web process request failed"
            );
            ProblemResponse::from(server_internal()).into_response()
        }
    };
    proxy.duration.record(started.elapsed().as_secs_f64(), &[]);
    response.extensions_mut().insert(HttpRoute::WEB);
    response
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
        REQUEST_ID_HEADER,
        "lorebay-client-address",
    ] {
        headers.remove(name);
    }
}

struct Upload {
    inner: Body,
    progress: watch::Sender<Instant>,
    idle: Duration,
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
            this.progress.send_replace(Instant::now() + this.idle);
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

async fn upload_timeout(mut deadline: watch::Receiver<Instant>, after_upload: Duration) {
    loop {
        let expires = *deadline.borrow_and_update();
        tokio::select! {
            _ = sleep_until(expires) => return,
            changed = deadline.changed() => if changed.is_err() { sleep(after_upload).await; return; },
        }
    }
}
