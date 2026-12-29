use std::fs;
use std::future::{pending, ready};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Extension;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_config::{SectionSources, SectionsError};
use lorebay_http::{ClientIp, ListenerKind, ProblemResponse, VALIDATION_FAILED, internal_only};
use lorebay_jobs::{Job, JobContext, LeaseBackend, ProcessRole, RunMode};
use lorebay_live::LiveBusBackend;
use lorebay_problem::{PreviewItem, Problem};
use lorebay_server::{
    AllowlistAction, AppState, HostRoute, Listener, Server, ServerBuilder, ServerCommand,
    ServerConfig, ServerError, ServerListeners,
};
use lorebay_types::{Secret, Surface};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::instrument::WithSubscriber;
use url::Url;

use crate::helpers::{Fixture, ListenerAddresses, TEST_HASH_KEY, public_listener, verbatim};
use crate::{CONNECT_RETRY_DELAY, REQUEST_TIMEOUT, STARTUP_TIMEOUT};

#[tokio::test]
async fn serve_uses_bound_listeners_and_stops_on_shutdown() {
    let fixture = Fixture::new().await;
    let mut config = fixture.config.clone();
    config.data_directory = fixture.directory.path().join("not-created");
    assert_listener_refusals(&config).await;
    let early = Server::builder(config.clone()).serve(bound_listeners().await, ready(()));
    timeout(STARTUP_TIMEOUT, early).await.unwrap().unwrap();
    assert!(!config.data_directory.exists());

    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    config.listen_address = occupied.local_addr().unwrap();
    let listeners = bound_listeners().await;
    let addresses = [
        listeners.public.as_ref().unwrap(),
        &listeners.internal,
        listeners.render.as_ref().unwrap(),
    ]
    .map(|listener| listener.local_addr().unwrap());
    let job = Arc::new(ShutdownJob::default());
    let (shutdown, stopping) = oneshot::channel();
    let serving = tokio::spawn(
        Server::builder(config)
            .command(ServerCommand::Allowlist {
                action: AllowlistAction::Add {
                    address: "ignored@example.com".into(),
                },
            })
            .jobs(vec![job.clone()])
            .serve(listeners, async { stopping.await.unwrap() }),
    );
    timeout(STARTUP_TIMEOUT, job.started.notified())
        .await
        .unwrap();
    let statuses = [
        "HTTP/1.1 200 OK",
        "HTTP/1.1 200 OK",
        "HTTP/1.1 404 Not Found",
    ];
    for (address, status) in addresses.into_iter().zip(statuses) {
        let response = request(address, "GET", "/readyz", "").await;
        assert!(response.starts_with(status));
    }
    shutdown.send(()).unwrap();
    let served = timeout(STARTUP_TIMEOUT, serving).await.unwrap().unwrap();
    served.unwrap();
    assert!(job.stopped.notified().now_or_never().is_some());
    for address in addresses {
        assert!(TcpStream::connect(address).await.is_err());
    }
    fixture.close().await;
}

async fn assert_listener_refusals(config: &ServerConfig) {
    for (role, missing, listener) in [
        (ProcessRole::Serve, true, "public"),
        (ProcessRole::Work, true, "render"),
        (ProcessRole::Serve, false, "render"),
        (ProcessRole::Work, false, "public"),
    ] {
        let mut config = config.clone();
        config.roles = vec![role];
        config.database_url = Some(Secret::from("postgres://127.0.0.1:1/lorebay".to_owned()));
        config.jobs.leases = LeaseBackend::Postgres;
        config.live.bus = LiveBusBackend::Postgres;
        let mut listeners = bound_listeners().await;
        if missing {
            listeners.public = None;
            listeners.render = None;
        }
        let data = config.data_directory.clone();
        let refused = Server::builder(config).serve(listeners, pending());
        let error = timeout(STARTUP_TIMEOUT, refused)
            .await
            .unwrap()
            .unwrap_err();
        assert!(matches!(
            (error.downcast_ref::<ServerError>(), missing),
            (Some(ServerError::MissingListener { .. }), true)
                | (Some(ServerError::UnexpectedListener { .. }), false)
        ));
        assert!(error.to_string().contains(listener));
        assert!(!data.exists());
    }
    let mut config = config.clone();
    config.previews.renderer_url = Some(Url::parse("http://127.0.0.1:1").unwrap());
    let mut listeners = bound_listeners().await;
    listeners.render = Some(TcpListener::bind("0.0.0.0:0").await.unwrap());
    let data = config.data_directory.clone();
    let refused = Server::builder(config).serve(listeners, pending());
    let error = timeout(STARTUP_TIMEOUT, refused)
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        error.to_string().contains("previews.render_source_url"),
        "{error}"
    );
    assert!(!data.exists());
}

async fn bound_listeners() -> ServerListeners {
    ServerListeners::builder()
        .public(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .internal(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .render(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .build()
}

#[derive(Default)]
struct ShutdownJob {
    started: Notify,
    stopped: Notify,
}

impl Job for ShutdownJob {
    fn key(&self) -> &str {
        "host.shutdown"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            self.started.notify_one();
            context.stopped().await;
            self.stopped.notify_one();
            Ok(())
        })
    }
}

#[tokio::test]
async fn missing_listener_address_refuses_startup_naming_it() {
    let mut fixture = Fixture::new().await;
    let data = fixture.directory.path().join("not-created");
    fixture.config.data_directory = data.clone();
    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = occupied.local_addr().unwrap();
    for (roles, key) in [
        (json!(["serve"]), "internal_listen_address"),
        (json!(["work"]), "render_listen_address"),
        (json!(["work"]), "internal_listen_address"),
        (json!(["serve", "work"]), "render_listen_address"),
    ] {
        let mut settings = json!({
            "roles": roles, "listen_address": address,
            "internal_listen_address": address, "render_listen_address": address,
        });
        if fixture.postgres.is_some() {
            settings["jobs"]["leases"] = json!("postgres");
            settings["live"]["bus"] = json!("postgres");
        } else if roles.as_array().unwrap().len() == 1 {
            continue;
        }
        settings.as_object_mut().unwrap().remove(key);
        assert_missing_listener(&fixture, &data, settings, key).await;
    }
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    configure(&mut fixture.config);
    let config = ServerConfig::load(&configuration_sources(
        &fixture,
        json!({
            "roles": ["serve"], "listen_address": fixture.config.listen_address,
            "internal_listen_address": fixture.config.internal_listen_address,
            "jobs": {"leases": "postgres"},
            "live": {"bus": "postgres"},
        }),
    ))
    .unwrap();
    let builder = Server::builder(config.clone());
    let (serving, (public, internal, _)) = serve(builder).await;
    for address in [public.unwrap(), internal] {
        assert!(
            request(address, "GET", "/readyz", "")
                .await
                .starts_with("HTTP/1.1 200 OK")
        );
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_missing_listener(fixture: &Fixture, data: &Path, settings: Value, key: &str) {
    let config = ServerConfig::load(&configuration_sources(fixture, settings)).unwrap();
    let error = timeout(
        STARTUP_TIMEOUT,
        Server::builder(config).command(ServerCommand::Serve).run(),
    )
    .await
    .expect("missing address must refuse startup promptly")
    .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<SectionsError>(),
            Some(SectionsError::Problems(problems)) if problems.iter().any(|p| p.key() == key)
        ),
        "{error}"
    );
    assert!(!data.exists(), "startup must refuse before opening stores");
}

pub(super) fn configuration_sources(fixture: &Fixture, mut settings: Value) -> SectionSources {
    settings["identity"]["hash_key"] = json!(TEST_HASH_KEY);
    settings["database_url"] = json!(fixture.config.database_url.as_ref().unwrap().expose());
    settings["data_directory"] = json!(fixture.config.data_directory);
    let path = fixture.directory.path().join("config.json");
    fs::write(&path, settings.to_string()).unwrap();
    SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(path))
        .build()
}

pub(super) fn configure(config: &mut ServerConfig) {
    config.listen_address = "127.0.0.1:0".parse().unwrap();
    config.internal_listen_address = Some(config.listen_address);
    config.render_listen_address = Some(config.listen_address);
}

pub(super) async fn serve(
    builder: ServerBuilder,
) -> (JoinHandle<anyhow::Result<()>>, ListenerAddresses) {
    let (dispatch, listening) = public_listener();
    let serving = tokio::spawn(
        builder
            .command(ServerCommand::Serve)
            .run()
            .with_subscriber(dispatch),
    );
    let addresses = timeout(STARTUP_TIMEOUT, listening).await.unwrap().unwrap();
    (serving, addresses)
}

pub(super) async fn request(address: SocketAddr, method: &str, path: &str, body: &str) -> String {
    request_headers(address, method, path, body, "").await
}

pub(super) async fn request_headers(
    address: SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    headers: &str,
) -> String {
    timeout(REQUEST_TIMEOUT, async {
        let mut connection = loop {
            if let Ok(connection) = TcpStream::connect(address).await {
                break connection;
            }
            sleep(CONNECT_RETRY_DELAY).await;
        };
        connection.write_all(format!(
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len(),
        ).as_bytes()).await.unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).await.unwrap();
        response
    }).await.unwrap()
}

#[tokio::test]
async fn internal_route_is_unreachable_on_the_public_listener() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let private = internal_only(Router::new().route("/private", get(|| async { "private" })));
    let mut routes: Vec<_> = [(Listener::Internal, "/help"), (Listener::Public, "/docs")]
        .into_iter()
        .map(|(listener, path)| {
            let plain = Router::new().route("/plain", get(|| async { "plain" }));
            let router = match listener {
                Listener::Internal => plain,
                Listener::Public => plain.merge(private.clone()),
            };
            HostRoute::builder()
                .listener(listener)
                .path(path)
                .surface((listener == Listener::Internal).then_some(Surface("web_api")))
                .router(router)
                .build()
        })
        .collect();
    routes.push(
        HostRoute::builder()
            .listener(Listener::Internal)
            .path("/settings")
            .router(private)
            .build(),
    );
    let config = fixture.config.clone();
    let builder = Server::builder(config.clone()).routes(routes);
    let (serving, (public, internal, _)) = serve(builder).await;
    for (address, path, status) in [
        (internal, "/settings/private", "200 OK"),
        (public.unwrap(), "/settings/private", "404 Not Found"),
        (internal, "/help/plain", "200 OK"),
        (public.unwrap(), "/docs/plain", "200 OK"),
        (internal, "/docs/plain", "404 Not Found"),
        (public.unwrap(), "/help/plain", "404 Not Found"),
        (public.unwrap(), "/docs/private", "404 Not Found"),
        (internal, "/docs/private", "404 Not Found"),
    ] {
        let response = request(address, "GET", path, "").await;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{response}"
        );
    }
    assert_discovery_listeners(public.unwrap(), internal).await;
    let response = request(public.unwrap(), "POST", "/help/plain", "bad body").await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    let response = request(public.unwrap(), "POST", "/docs/private", "bad body").await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    assert!(response.contains("not_found.generic"), "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_discovery_listeners(public: SocketAddr, internal: SocketAddr) {
    let internal_discovery = request(internal, "GET", "/v1/discovery", "").await;
    let public_discovery = request(public, "GET", "/api/v1/discovery", "").await;
    for response in [&internal_discovery, &public_discovery] {
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(
            response.contains("content-type: application/json"),
            "{response}"
        );
    }
    assert_eq!(
        internal_discovery.split_once("\r\n\r\n").unwrap().1,
        public_discovery.split_once("\r\n\r\n").unwrap().1
    );
}

#[tokio::test]
async fn client_address_header_is_trusted_on_the_internal_listener_alone() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.http.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
    let routes = [
        (Listener::Public, "/v1/ref/public"),
        (Listener::Internal, "/v1/ref/internal"),
    ]
    .into_iter()
    .map(|(listener, path)| {
        HostRoute::builder()
            .listener(listener)
            .path(path)
            .router(reference_host_router())
            .build()
    })
    .collect();
    let builder = Server::builder(fixture.config.clone()).routes(routes);
    let (serving, (public, internal, _)) = serve(builder).await;
    assert_confirmation_preview(public.unwrap(), internal).await;
    let response = request(public.unwrap(), "GET", "/v1/ref/public/address", "").await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");
    assert!(
        response.contains("\"code\":\"not_found.generic\""),
        "{response}"
    );
    for (address, path, expected) in [
        (
            public.unwrap(),
            "/api/v1/ref/public/address",
            "Public 192.0.2.2",
        ),
        (internal, "/v1/ref/internal/address", "Internal 192.0.2.1"),
        (internal, "/v1/ref/public/address", "Internal 192.0.2.1"),
    ] {
        let response = request_headers(address, "GET", path, "", "Cookie: session=ignored\r\nLorebay-Client-Address: 192.0.2.1\r\nX-Forwarded-For: 192.0.2.2\r\n").await;
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.ends_with(expected), "{response}");
    }
    let mut statuses = Vec::new();
    for (address, path) in [
        (internal, "/v1/sign-in"),
        (internal, "/api/v1/sign-in"),
        (public.unwrap(), "/api/v1/ref/internal/address"),
    ] {
        let response = request(address, "GET", path, "").await;
        statuses.push(response.lines().next().unwrap().to_owned());
    }
    assert_eq!(
        statuses,
        [
            "HTTP/1.1 405 Method Not Allowed",
            "HTTP/1.1 404 Not Found",
            "HTTP/1.1 404 Not Found",
        ]
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

fn reference_host_router() -> Router<AppState> {
    Router::new()
        .route("/address", get(client_address))
        .route("/preview", post(confirmation_preview))
}

async fn confirmation_preview() -> ProblemResponse {
    Problem::builder()
        .code(VALIDATION_FAILED)
        .detail(verbatim("Confirm this change."))
        .preview(Some(vec![
            PreviewItem::Line(verbatim("Access ends now.")),
            PreviewItem::Record([("target".into(), json!("T-1"))].into()),
        ]))
        .build()
        .into()
}

async fn assert_confirmation_preview(public: SocketAddr, internal: SocketAddr) {
    let response = request(internal, "POST", "/v1/ref/internal/preview", "{}").await;
    assert!(response.starts_with("HTTP/1.1 422 "), "{response}");
    let document: Value = serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(document["code"], "validation.failed");
    assert_eq!(document["exit_code"], 2);
    assert_eq!(
        document["preview"],
        json!(["Access ends now.", {"target": "T-1"}]),
        "a registered host route carries the ordered preview through the shared response"
    );
    for (address, path) in [
        (internal, "/openapi.json"),
        (public, "/api/v1/openapi.json"),
    ] {
        let response = request(address, "GET", path, "").await;
        let document: Value =
            serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(
            document["components"]["schemas"]["ProblemDocument"]["properties"]["preview"]["type"],
            "array",
            "clients discover the preview member in each listener's problem schema"
        );
    }
}

async fn client_address(
    ClientIp(ip): ClientIp,
    Extension(kind): Extension<ListenerKind>,
    headers: HeaderMap,
) -> String {
    for header in ["cookie", "lorebay-client-address", "x-forwarded-for"] {
        assert!(!headers.contains_key(header));
    }
    format!("{kind:?} {ip}")
}
