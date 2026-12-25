use std::collections::HashMap;
use std::pin::pin;

use anyhow::{Context, Result, bail};
use bollard::container::LogOutput;
use bollard::errors::Error as DockerError;
use bollard::models::{ContainerCreateBody, HostConfig};
use bollard::query_parameters::{
    AttachContainerOptionsBuilder, CreateContainerOptionsBuilder, LogsOptionsBuilder,
    RemoveContainerOptionsBuilder,
};
use bollard::{API_DEFAULT_VERSION, Docker};
use bytes::BytesMut;
use futures_util::{Stream, StreamExt, TryStreamExt};
use lorebay_config::Checks;
use lorebay_renderer::{
    Facts, FileKind, PreviewKind, PreviewRenderer, RenderRequest, RenderStream, RendererClient,
    RenditionKind, SIDECAR_KINDS, SandboxConfig, SandboxRuntime, SidecarConfig, read_pack,
    serve_sidecar,
};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, TE};
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;
use wiremock::matchers::{header, method, path, path_regex};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

pub const RENDERER_IMAGE: &str = "lorebay-renderer:test";
pub const PROBE_IMAGE: &str = "lorebay-renderer-probe:test";
pub const RENDERS_PATH: &str = "/v1/renders";
pub const TEST_CONCURRENCY: usize = 4;

pub struct TestSidecar {
    pub base: Url,
    stopped: watch::Sender<bool>,
    server: JoinHandle<Result<()>>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Target {
    pub route: &'static str,
    pub kind: PreviewKind,
    pub file_kind: FileKind,
    pub rendition_kind: RenditionKind,
}

/// A fixture script left running in the renderer image until `remove`.
pub struct RunningFixture {
    docker: Docker,
    id: String,
}

impl TestSidecar {
    pub async fn start(image: &str, max_concurrent: usize) -> Result<Self> {
        Self::with_sandbox(Self::sandbox(image, max_concurrent).await?).await
    }

    /// Sandboxes on the local engine, under `runsc` where it has one.
    pub async fn sandbox(image: &str, max_concurrent: usize) -> Result<SandboxConfig> {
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
            .max_concurrent(i64::try_from(max_concurrent)?)
            .build();
        Ok(sandbox)
    }

    pub async fn with_sandbox(sandbox: SandboxConfig) -> Result<Self> {
        Self::configured(SidecarConfig::builder().sandbox(sandbox).build()).await
    }

    /// Checks `config` as the binary does, then serves it on a free port.
    pub async fn configured(config: SidecarConfig) -> Result<Self> {
        let mut checks = Checks::new(Vec::new());
        let settings = config.check(&mut checks.root());
        checks.finish()?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let base = Url::parse(&format!("http://{address}"))?;
        let (stopped, shutdown) = watch::channel(false);
        let server = tokio::spawn(serve_sidecar(settings, listener, shutdown));
        Ok(Self {
            base,
            stopped,
            server,
        })
    }

    pub fn client(&self) -> Result<RendererClient> {
        Ok(RendererClient::new(
            self.base.clone(),
            SIDECAR_KINDS.to_vec(),
        )?)
    }

    pub async fn stop(self) -> Result<()> {
        self.stopped.send_replace(true);
        self.server.await?
    }
}

impl RunningFixture {
    pub async fn start(network: &str, script: &str) -> Result<Self> {
        let docker = docker_engine()?;
        let id = create_fixture(&docker, network, script).await?;
        let fixture = Self { docker, id };
        if let Err(error) = fixture.docker.start_container(&fixture.id, None).await {
            fixture.remove().await?;
            return Err(error.into());
        }
        Ok(fixture)
    }

    /// The fixture's IP address on `network`.
    pub async fn address(&self, network: &str) -> Result<String> {
        self.docker
            .inspect_container(&self.id, None)
            .await?
            .network_settings
            .and_then(|settings| settings.networks)
            .and_then(|mut networks| networks.remove(network))
            .and_then(|endpoint| endpoint.ip_address)
            .filter(|address| !address.is_empty())
            .with_context(|| format!("the fixture has an address on {network}"))
    }

    /// What the script has written so far: its stdout, then its stderr.
    pub async fn output(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let options = LogsOptionsBuilder::new().stdout(true).stderr(true).build();
        split_output(self.docker.logs(&self.id, Some(options))).await
    }

    pub async fn remove(self) -> Result<()> {
        remove_fixture(&self.docker, &self.id).await
    }
}

pub fn docker_engine() -> Result<Docker> {
    Ok(Docker::connect_with_unix(
        DOCKER_HOST,
        DOCKER_TIMEOUT_SECS,
        API_DEFAULT_VERSION,
    )?)
}

/// Runs `script` in the renderer image with `input` on stdin and no network, and returns its stdout.
pub async fn image_output(script: &str, input: &[u8]) -> Result<Vec<u8>> {
    image_output_on("none", script, input).await
}

pub async fn image_output_on(network: &str, script: &str, input: &[u8]) -> Result<Vec<u8>> {
    let docker = docker_engine()?;
    let id = create_fixture(&docker, network, script).await?;
    let finished = run_fixture(&docker, &id, input).await;
    remove_fixture(&docker, &id).await?;
    let (code, stdout, stderr) = finished?;
    if code != 0 {
        bail!(
            "the fixture script exited with {code}: {}",
            String::from_utf8_lossy(&stderr)
        );
    }
    Ok(stdout)
}

/// Serves `bytes` at `route` for the source grant, so a scenario never needs the grant itself.
pub async fn serve_source(source: &MockServer, route: &str, bytes: Vec<u8>) {
    mount_source_for(
        source,
        route,
        SOURCE_GRANT,
        ResponseTemplate::new(200).set_body_bytes(bytes),
    )
    .await;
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
            "text_sha256": request.text_sha256,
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
    let target = Target::builder()
        .route(SOURCE_PATH)
        .kind(PreviewKind::Pdf)
        .file_kind(FileKind::Pdf)
        .rendition_kind(rendition_kind)
        .build();
    render_request(source, target, size, bound)
}

pub fn render_request(
    source: &MockServer,
    target: Target,
    size: usize,
    bound: u64,
) -> Result<RenderRequest> {
    let url = Url::parse(&source.uri())?.join(target.route)?;
    Ok(RenderRequest::builder()
        .attempt_id(Uuid::now_v7())
        .kind(target.kind)
        .file_kind(target.file_kind)
        .size(u64::try_from(size)?)
        .rendition_kind(target.rendition_kind)
        .bound(bound)
        .source(url)
        .grant(SOURCE_GRANT.to_owned())
        .build())
}

pub fn pack_part(pack: &[u8], name: &str) -> Result<(String, Vec<u8>)> {
    let part = read_pack(pack)?
        .into_iter()
        .find(|part| part.name == name)
        .with_context(|| format!("the pack holds a part named {name}"))?;
    Ok((part.media_type, part.bytes.to_vec()))
}

pub async fn render_target(
    client: &RendererClient,
    source: &MockServer,
    target: Target,
    size: usize,
) -> Result<(BytesMut, Facts)> {
    let request = render_request(source, target, size, target.rendition_kind.bound_limit())?;
    collect_render(client.render(&request).await?).await
}

pub async fn collect_render(render: RenderStream) -> Result<(BytesMut, Facts)> {
    let bytes = render.bytes.try_collect().await?;
    let facts = render.facts.await?;
    Ok((bytes, facts))
}

const DOCKER_HOST: &str = "unix:///var/run/docker.sock";
const DOCKER_TIMEOUT_SECS: u64 = 120;
const FIXTURE_NAME_PREFIX: &str = "lorebay-renderer-fixture-";
const SOURCE_GRANT: &str = "grant-1";
const SOURCE_PATH: &str = "/render-sources/pdf";

async fn create_fixture(docker: &Docker, network: &str, script: &str) -> Result<String> {
    let name = format!("{FIXTURE_NAME_PREFIX}{}", Uuid::now_v7());
    let options = CreateContainerOptionsBuilder::new().name(&name).build();
    let created = docker
        .create_container(Some(options), fixture_spec(network, script))
        .await?;
    Ok(created.id)
}

async fn remove_fixture(docker: &Docker, id: &str) -> Result<()> {
    let options = RemoveContainerOptionsBuilder::new()
        .force(true)
        .v(true)
        .build();
    Ok(docker.remove_container(id, Some(options)).await?)
}

fn fixture_spec(network: &str, script: &str) -> ContainerCreateBody {
    ContainerCreateBody {
        image: Some(RENDERER_IMAGE.into()),
        entrypoint: Some(vec!["/bin/sh".into(), "-c".into()]),
        cmd: Some(vec![script.into()]),
        user: Some("65532:65532".into()),
        env: Some(vec!["HOME=/scratch".into(), "TMPDIR=/scratch".into()]),
        working_dir: Some("/scratch".into()),
        open_stdin: Some(true),
        stdin_once: Some(true),
        attach_stdin: Some(true),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        tty: Some(false),
        host_config: Some(HostConfig {
            network_mode: Some(network.into()),
            readonly_rootfs: Some(true),
            tmpfs: Some(HashMap::from([(
                "/scratch".into(),
                "rw,nosuid,nodev,size=2g,mode=1777".into(),
            )])),
            ..HostConfig::default()
        }),
        ..ContainerCreateBody::default()
    }
}

async fn run_fixture(docker: &Docker, id: &str, input: &[u8]) -> Result<(i64, Vec<u8>, Vec<u8>)> {
    let options = AttachContainerOptionsBuilder::new()
        .stdin(true)
        .stdout(true)
        .stderr(true)
        .stream(true)
        .build();
    let mut attached = docker.attach_container(id, Some(options)).await?;
    docker.start_container(id, None).await?;
    attached.input.write_all(input).await?;
    attached.input.shutdown().await?;
    let (stdout, stderr) = split_output(attached.output).await?;
    let mut wait = pin!(docker.wait_container(id, None));
    let code = match wait.next().await {
        Some(Ok(response)) => response.status_code,
        Some(Err(DockerError::DockerContainerWaitError { code, .. })) => code,
        Some(Err(error)) => return Err(error.into()),
        None => bail!("Docker ended the wait with no exit code"),
    };
    Ok((code, stdout, stderr))
}

async fn split_output(
    output: impl Stream<Item = Result<LogOutput, DockerError>>,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut output = pin!(output);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    while let Some(item) = output.next().await {
        match item? {
            LogOutput::StdOut { message } => stdout.extend_from_slice(&message),
            LogOutput::StdErr { message } => stderr.extend_from_slice(&message),
            LogOutput::Console { .. } | LogOutput::StdIn { .. } => {}
        }
    }
    Ok((stdout, stderr))
}
