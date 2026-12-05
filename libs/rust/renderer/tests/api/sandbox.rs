use std::collections::HashMap;
use std::pin::pin;
use std::str::from_utf8;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use bollard::Docker;
use bollard::errors::Error as DockerError;
use bollard::query_parameters::{EventsOptions, EventsOptionsBuilder};
use futures_util::TryStreamExt;
use lorebay_renderer::{Facts, PreviewRenderer, RenderRequest, RenditionKind};
use reqwest::header::{AUTHORIZATION, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::helpers::{
    PROBE_IMAGE, TEST_CONCURRENCY, TestSidecar, assert_unrenderable, collect_render, docker_engine,
    mount_source_for, pdf_request, post_render, read_problem,
};

#[tokio::test]
async fn sandbox_reaches_no_network() -> Result<()> {
    assert_sandbox_isolation().await?;
    assert_sandbox_deadline().await
}

async fn assert_sandbox_isolation() -> Result<()> {
    let app = TestSidecar::start(PROBE_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    mount_source_for(
        &source,
        ISOLATION_PATH,
        ISOLATION_GRANT,
        ResponseTemplate::new(200).set_body_bytes(ISOLATION_PROBE),
    )
    .await;
    let mut request = pdf_request(
        &source,
        ISOLATION_PROBE.len(),
        RenditionKind::Still,
        PROBE_BOUND,
    )?;
    request.source = request.source.join(ISOLATION_PATH)?;
    request.grant = ISOLATION_GRANT.to_owned().into();

    let (report, facts) = collect_render(client.render(&request).await?).await?;
    let fetched = source
        .received_requests()
        .await
        .context("the probe source records its fetch")?;
    assert_eq!(
        fetched.len(),
        1,
        "the converter reads the version from one fetch"
    );
    assert_eq!(
        fetched[0]
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok()),
        Some("Bearer sandbox-isolation-grant"),
        "the source authorizes the sidecar's fetch"
    );
    assert_isolation_report(from_utf8(&report)?)?;
    assert_eq!(
        facts,
        Facts::default(),
        "the probe ends with its empty facts"
    );
    let oversized = deadline_job(&source, "/past-memory", PAST_MEMORY_PROBE).await?;
    let http = Client::builder().timeout(OUTER_TIMEOUT).build()?;
    let response = post_render(&http, &app.base, &oversized).await?;
    assert_unrenderable(response, "failed").await?;
    app.stop().await
}

#[expect(
    clippy::print_stderr,
    reason = "Opt-in test output records the observed HTTP deadline."
)]
async fn assert_sandbox_deadline() -> Result<()> {
    let docker = docker_engine()?;
    let app = TestSidecar::start(PROBE_IMAGE, 1).await?;
    let source = MockServer::start().await;
    let stuck = deadline_job(&source, "/stuck", "sleep 120").await?;
    let next = deadline_job(&source, "/next", "printf admitted").await?;
    let http = Client::builder().timeout(OUTER_TIMEOUT).build()?;
    let began = Instant::now();
    let response = async {
        let response = post_render(&http, &app.base, &stuck).await?;
        let elapsed = began.elapsed();
        assert!(
            (DEADLINE..DEADLINE_LIMIT).contains(&elapsed),
            "the sidecar enforces its original request deadline"
        );
        assert_unrenderable(response, "failed").await?;
        eprintln!("deadline refusal arrived after {elapsed:.3?}");
        Ok(())
    };
    let removed = async {
        timeout(
            OUTER_TIMEOUT,
            observe_forced_removal(&docker, stuck.attempt_id),
        )
        .await
        .context("the attempt-labelled sandbox is removed within the caller's timeout")?
    };
    tokio::try_join!(response, removed)?;

    // Docker can report removal before the sidecar receives its delete response.
    timeout_at(
        began + OUTER_TIMEOUT,
        assert_slot_reopens(&http, &app, &next),
    )
    .await
    .context("removal returns the capacity slot within the caller's timeout")??;
    app.stop().await
}

async fn assert_slot_reopens(http: &Client, app: &TestSidecar, next: &RenderRequest) -> Result<()> {
    loop {
        let response = post_render(http, &app.base, next).await?;
        match response.status() {
            StatusCode::OK => {
                assert_eq!(
                    response.text().await?,
                    "admitted",
                    "the next applicant runs its converter"
                );
                return Ok(());
            }
            StatusCode::SERVICE_UNAVAILABLE => {
                assert_eq!(
                    response
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|value| value.to_str().ok()),
                    Some("1"),
                    "capacity refusals ask callers to retry after one second"
                );
                read_problem(
                    response,
                    StatusCode::SERVICE_UNAVAILABLE,
                    "render.busy",
                    "Every sandbox is busy. Try again in a second.",
                )
                .await?;
                sleep(Duration::from_secs(1)).await;
            }
            status => bail!("the next render answered {status} after the sandbox was removed"),
        }
    }
}

async fn deadline_job(source: &MockServer, route: &str, script: &str) -> Result<RenderRequest> {
    let mut request = pdf_request(source, script.len(), RenditionKind::Still, PROBE_BOUND)?;
    request.source = request.source.join(route)?;
    Mock::given(method("GET"))
        .and(path(route))
        .and(header(AUTHORIZATION.as_str(), "Bearer grant-1"))
        .respond_with(ResponseTemplate::new(200).set_body_string(script))
        .expect(1)
        .mount(source)
        .await;
    Ok(request)
}

fn attempt_events(attempt: Uuid) -> Result<EventsOptions> {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .to_string();
    let filters = HashMap::from([
        ("label", vec![format!("lorebay.renderer.sandbox={attempt}")]),
        ("type", vec!["container".to_owned()]),
        (
            "event",
            ["start", "die", "destroy"].map(str::to_owned).to_vec(),
        ),
    ]);
    Ok(EventsOptionsBuilder::new()
        .since(&since)
        .filters(&filters)
        .build())
}

async fn observe_forced_removal(docker: &Docker, attempt: Uuid) -> Result<()> {
    let mut events = pin!(docker.events(Some(attempt_events(attempt)?)));
    let start = events.try_next().await?.context("the sandbox started")?;
    assert_eq!(
        start.action.as_deref(),
        Some("start"),
        "the timeout applies to a running sandbox"
    );
    let id = start
        .actor
        .and_then(|actor| actor.id)
        .context("Docker identifies the running sandbox")?;
    let died = events
        .try_next()
        .await?
        .context("the running sandbox exited")?;
    assert_eq!(
        died.action.as_deref(),
        Some("die"),
        "Docker sees the sandbox end before removal"
    );
    let attributes = died
        .actor
        .and_then(|actor| actor.attributes)
        .context("Docker reports the sandbox exit code")?;
    assert_eq!(
        attributes.get("exitCode").map(String::as_str),
        Some("137"),
        "the deadline forces the probe to exit while it is still running"
    );
    let destroyed = events
        .try_next()
        .await?
        .context("the terminated sandbox was destroyed")?;
    assert_eq!(
        destroyed.action.as_deref(),
        Some("destroy"),
        "Docker observes container removal"
    );
    assert!(
        matches!(
            docker.inspect_container(&id, None).await,
            Err(DockerError::DockerResponseServerError {
                status_code: 404,
                ..
            })
        ),
        "the removed attempt is absent from the Engine"
    );
    Ok(())
}

fn assert_isolation_report(report: &str) -> Result<()> {
    let checks: HashMap<_, _> = report
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    assert_eq!(
        checks.get("interfaces"),
        Some(&"lo"),
        "loopback is the only interface"
    );
    assert_eq!(
        checks.get("network"),
        Some(&"none"),
        "the sandbox cannot fetch an external page"
    );
    assert_eq!(
        checks.get("envelope"),
        Some(&"clean"),
        "the job omits the grant and source address"
    );
    assert_eq!(
        checks.get("process"),
        Some(&"clean"),
        "process arguments and environment omit the grant and source address"
    );
    assert_eq!(
        checks.get("scratch"),
        Some(&"writable"),
        "a write to scratch can be read back"
    );
    assert_eq!(
        checks.get("root_mount"),
        Some(&"read_only"),
        "the live root mount is read-only"
    );
    assert_eq!(
        checks.get("root_write"),
        Some(&"denied"),
        "a write outside scratch fails"
    );
    assert_resource_report(&checks)
}

#[expect(
    clippy::print_stderr,
    reason = "Opt-in test output records the observed resource limits."
)]
fn assert_resource_report(checks: &HashMap<&str, &str>) -> Result<()> {
    let scratch: u64 = checks
        .get("fill")
        .context("the probe reports filled scratch")?
        .parse()?;
    assert!(
        (SCRATCH_BYTES - SCRATCH_SLACK..=SCRATCH_BYTES).contains(&scratch),
        "scratch holds at most two GiB apart from probe files"
    );
    let working: u64 = checks
        .get("working")
        .context("the probe reports its working allocation")?
        .parse()?;
    assert_eq!(
        working, WORKING_BYTES,
        "the converter keeps working memory when scratch is full"
    );
    let spin = checks
        .get("spin")
        .context("the probe reports CPU and wall time")?;
    let elapsed = spin
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<Vec<f64>, _>>()?;
    let [ticks, start, end] = elapsed.as_slice() else {
        bail!("the CPU probe reports ticks and two uptime readings");
    };
    let cpu_seconds = ticks / TICKS_PER_SECOND;
    let wall_seconds = end - start;
    assert!(
        wall_seconds > 0.0 && cpu_seconds <= CPU_LIMIT * wall_seconds,
        "CPU time stays within the sandbox quota with scheduling slack"
    );
    eprintln!(
        "sandbox filled {scratch} scratch bytes and used {working} working bytes; CPU {cpu_seconds:.2} s over {wall_seconds:.2} s"
    );
    Ok(())
}

const CPU_LIMIT: f64 = 2.5;
const DEADLINE: Duration = Duration::from_secs(50);
const DEADLINE_LIMIT: Duration = Duration::from_secs(55);
const OUTER_TIMEOUT: Duration = Duration::from_secs(70);
const PAST_MEMORY_PROBE: &str = r#"
dd if=/dev/zero of=/scratch/fill bs=1M 2>/dev/null
dd if=/dev/zero of=/dev/null bs=2560M count=1 iflag=fullblock
"#;
const PROBE_BOUND: u64 = 1024;
const SCRATCH_BYTES: u64 = 2 << 30;
const SCRATCH_SLACK: u64 = 8 << 20;
const TICKS_PER_SECOND: f64 = 100.0;
const WORKING_BYTES: u64 = 1 << 30;
const ISOLATION_PATH: &str = "/render-sources/sandbox-isolation-source";
const ISOLATION_GRANT: &str = "sandbox-isolation-grant";
const ISOLATION_PROBE: &[u8] = br#"
set -eu
interfaces=$(awk -F: 'NR > 2 {gsub(/[[:space:]]/, "", $1); print $1}' /proc/net/dev)
printf 'interfaces %s\n' "$interfaces"
if wget -T 3 -q -O /dev/null http://example.com; then
    echo 'network reached'
else
    echo 'network none'
fi

probe_marker='sandbox-isolation-'
if printf '%s' "$JOB_ENVELOPE" | grep -Eq '"file_kind":"pdf"' &&
   ! printf '%s' "$JOB_ENVELOPE" | grep -Eq "${probe_marker}(grant|source)|\"(grant|source)\""; then
    echo 'envelope clean'
fi
parent_args=$(tr '\000' '\n' </proc/1/cmdline)
parent_env=$(tr '\000' '\n' </proc/1/environ)
script_args=$(tr '\000' '\n' </proc/$$/cmdline)
if ! { printf '%s\n' "$parent_args" "$parent_env" "$script_args"; env; } |
     grep -Eq "${probe_marker}(grant|source)"; then
    echo 'process clean'
fi

printf 'scratch round-trip' > /scratch/writing
if [ "$(cat /scratch/writing)" = 'scratch round-trip' ]; then
    echo 'scratch writable'
fi
if awk '$2 == "/" && $4 ~ /(^|,)ro(,|$)/ {found=1} END {exit !found}' /proc/mounts; then
    echo 'root_mount read_only'
fi
if ! (printf 'outside scratch' > /tmp/renderer-write-probe) 2>/dev/null; then
    echo 'root_write denied'
fi
dd if=/dev/zero of=/scratch/fill bs=1M 2>/dev/null || true
fill=$(wc -c < /scratch/fill)
working=$(dd if=/dev/zero of=/dev/null bs=1024M count=1 iflag=fullblock 2>&1 | sed -n 's/^\([0-9]*\) bytes.*/\1/p')
rm /scratch/fill
printf 'fill %s\nworking %s\n' "$fill" "$working"

set -- $(cut -d' ' -f16,17 /proc/$$/stat); before=$(($1 + $2))
start=$(cut -d' ' -f1 /proc/uptime)
for worker in 1 2 3 4; do timeout 3 sh -c 'while :; do :; done' & done
wait
end=$(cut -d' ' -f1 /proc/uptime)
set -- $(cut -d' ' -f16,17 /proc/$$/stat)
printf 'spin %s %s %s\n' "$(($1 + $2 - before))" "$start" "$end"
"#;
