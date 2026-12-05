use anyhow::Result;
use bollard::{API_DEFAULT_VERSION, Docker};
use bytes::BytesMut;
use futures_util::TryStreamExt;
use lorebay_renderer::{
    Facts, FileKind, PreviewKind, RenderRequest, RenderStream, RendererClient, RenditionKind,
    SandboxConfig, SandboxRuntime, SidecarConfig, serve_sidecar,
};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, TE};
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use url::Url;
use uuid::Uuid;
use wiremock::matchers::{header, method, path, path_regex};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

pub const PDF_IMAGE: &str = "lorebay-renderer:test";
pub const PROBE_IMAGE: &str = "lorebay-renderer-probe:test";
pub const RENDERS_PATH: &str = "/v1/renders";
pub const TEST_CONCURRENCY: usize = 4;

pub struct TestSidecar {
    pub base: Url,
    stopped: watch::Sender<bool>,
    server: JoinHandle<Result<()>>,
}

impl TestSidecar {
    pub async fn start(image: &str, max_concurrent: usize) -> Result<Self> {
        let docker = docker_engine()?;
        let has_runsc = docker
            .info()
            .await?
            .runtimes
            .is_some_and(|runtimes| runtimes.contains_key("runsc"));
        let runtime = if has_runsc {
            SandboxRuntime::Runsc
        } else {
            SandboxRuntime::Runc
        };
        let sandbox = SandboxConfig::builder()
            .runtime(runtime)
            .compose_stack(!has_runsc)
            .image(image)
            .docker_host(DOCKER_HOST)
            .max_concurrent(max_concurrent)
            .build();
        Self::with_sandbox(sandbox).await
    }

    pub async fn with_sandbox(sandbox: SandboxConfig) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let base = Url::parse(&format!("http://{address}"))?;
        let config = SidecarConfig::builder()
            .listen_address(address)
            .sandbox(sandbox)
            .build();
        let (stopped, shutdown) = watch::channel(false);
        let server = tokio::spawn(serve_sidecar(config, listener, shutdown));
        Ok(Self {
            base,
            stopped,
            server,
        })
    }

    pub fn client(&self) -> Result<RendererClient> {
        Ok(RendererClient::new(
            self.base.clone(),
            vec![PreviewKind::Pdf],
        )?)
    }

    pub async fn stop(self) -> Result<()> {
        self.stopped.send_replace(true);
        self.server.await?
    }
}

pub fn docker_engine() -> Result<Docker> {
    Ok(Docker::connect_with_unix(
        DOCKER_HOST,
        DOCKER_TIMEOUT_SECS,
        API_DEFAULT_VERSION,
    )?)
}

pub async fn mount_engine_ready(engine: &MockServer) {
    for (route, body) in [
        ("/_ping$", "OK"),
        ("/images/.+/json$", "{}"),
        ("/containers/json$", "[]"),
    ] {
        Mock::given(method("GET"))
            .and(path_regex(route))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
            .mount(engine)
            .await;
    }
}

pub async fn post_render(http: &Client, base: &Url, request: &RenderRequest) -> Result<Response> {
    Ok(http
        .post(base.join(RENDERS_PATH)?)
        .header(TE, "trailers")
        .json(&json!({
            "attempt_id": request.attempt_id,
            "kind": request.kind,
            "file_kind": request.file_kind,
            "size": request.size,
            "rendition_kind": request.rendition_kind,
            "bound": request.bound,
            "hidden_runs": request.hidden_runs,
            "extension": request.extension,
            "source": request.source.as_str(),
            "grant": request.grant.expose(),
        }))
        .send()
        .await?)
}

pub async fn assert_source_failed(response: Response) -> Result<()> {
    let problem = read_problem(
        response,
        StatusCode::BAD_GATEWAY,
        "render.source_failed",
        "The render source didn't give the version's bytes.",
    )
    .await?;
    assert_eq!(
        problem["title"], "Render source failed",
        "the detail supplements the short title"
    );
    Ok(())
}

pub async fn assert_unrenderable(response: Response, reason: &str) -> Result<()> {
    let problem = read_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "render.unrenderable",
        "This file can't be rendered.",
    )
    .await?;
    assert_eq!(
        problem["reason"], reason,
        "callers distinguish conversion and password refusals"
    );
    Ok(())
}

pub async fn read_problem(
    response: Response,
    status: StatusCode,
    code: &str,
    detail: &str,
) -> Result<Value> {
    assert_eq!(
        response.status(),
        status,
        "the status identifies the refusal class"
    );
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/problem+json"),
        "refusals serve HTTP problem documents"
    );
    let problem: Value = response.json().await?;
    assert_eq!(
        problem["code"], code,
        "callers can branch on the problem code"
    );
    assert_eq!(
        problem["detail"], detail,
        "the problem carries its documented sentence"
    );
    Ok(problem)
}

pub async fn mount_source(source: &MockServer, authorized: impl Respond + 'static) {
    mount_source_for(source, SOURCE_PATH, SOURCE_GRANT, authorized).await;
}

pub async fn mount_source_for(
    source: &MockServer,
    route: &str,
    grant: &str,
    authorized: impl Respond + 'static,
) {
    Mock::given(method("GET"))
        .and(path(route))
        .and(header(
            AUTHORIZATION.as_str(),
            format!("Bearer {grant}").as_str(),
        ))
        .respond_with(authorized)
        .with_priority(1)
        .mount(source)
        .await;
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(403))
        .mount(source)
        .await;
}

pub fn pdf_request(
    source: &MockServer,
    size: usize,
    rendition_kind: RenditionKind,
    bound: u64,
) -> Result<RenderRequest> {
    let url = Url::parse(&source.uri())?.join(SOURCE_PATH)?;
    Ok(RenderRequest::builder()
        .attempt_id(Uuid::now_v7())
        .kind(PreviewKind::Pdf)
        .file_kind(FileKind::Pdf)
        .size(u64::try_from(size)?)
        .rendition_kind(rendition_kind)
        .bound(bound)
        .source(url)
        .grant(SOURCE_GRANT.to_owned())
        .build())
}

pub async fn collect_render(render: RenderStream) -> Result<(BytesMut, Facts)> {
    let bytes = render.bytes.try_collect().await?;
    let facts = render.facts.await?;
    Ok((bytes, facts))
}

const DOCKER_HOST: &str = "unix:///var/run/docker.sock";
const DOCKER_TIMEOUT_SECS: u64 = 120;
const SOURCE_GRANT: &str = "grant-1";
const SOURCE_PATH: &str = "/render-sources/pdf";
