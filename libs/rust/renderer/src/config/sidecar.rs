use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::ops::{RangeFrom, RangeInclusive};
use std::time::Duration;

use lorebay_config::{DurationText, Group, SizeText, format_size};
use lorebay_telemetry::Config as TelemetryConfig;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::{LimitSettings, LimitsConfig, OutputConfig, OutputSettings};

/// The renderer sidecar's configuration, as written; `check` builds its settings.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct SidecarConfig {
    /// Defaults to `0.0.0.0:8080`.
    #[builder(default = DEFAULT_LISTEN_ADDRESS)]
    pub listen_address: SocketAddr,
    #[builder(default = SandboxConfig::default())]
    pub sandbox: SandboxConfig,
    #[builder(default = LimitsConfig::default())]
    pub limits: LimitsConfig,
    #[builder(default = OutputConfig::default())]
    pub output: OutputConfig,
    #[builder(default = TelemetryConfig::default())]
    pub telemetry: TelemetryConfig,
}

/// The sidecar's `sandbox` section, as written.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct SandboxConfig {
    #[builder(default = SandboxRuntime::Runsc)]
    pub runtime: SandboxRuntime,
    /// Set only by a local stack or a CI runner with no `runsc`.
    #[builder(default = false)]
    pub compose_stack: bool,
    /// The image each sandbox runs as `lorebay-renderer convert`.
    #[builder(default = DEFAULT_IMAGE.to_owned())]
    pub image: String,
    /// A Docker Engine API address, `unix://<path>` or `http://<host>:<port>`.
    #[builder(default = DEFAULT_DOCKER_HOST.to_owned())]
    pub docker_host: String,
    /// Sandboxes one replica runs at once, 1 to 100; 4 by default. A job past them receives `render.busy`.
    #[builder(default = None)]
    pub max_concurrent: Option<i64>,
    /// Each sandbox's memory, its scratch space included, `1GiB` to `64GiB`; `4GiB` by default.
    #[builder(default = None)]
    pub memory: Option<SizeText>,
    /// Each sandbox's CPUs, 1 to 64; 2 by default.
    #[builder(default = None)]
    pub cpus: Option<i64>,
    /// Each sandbox's processes and threads, 64 to 4,096; 512 by default.
    #[builder(default = None)]
    pub processes: Option<i64>,
    /// Each sandbox's scratch space, `256MiB` or more and below `memory`; half of `memory` by default.
    #[builder(default = None)]
    pub scratch: Option<SizeText>,
    /// How long a Docker check at start, or a removal at shutdown, may take, `1s` to `60s`; `5s` by default.
    #[builder(default = None)]
    pub docker_timeout: Option<DurationText>,
    /// How long after a failed removal the next one starts, `100ms` to `60s`; `1s` by default.
    #[builder(default = None)]
    pub docker_retry: Option<DurationText>,
    /// How often orphaned sandboxes are removed, `1s` to `1h`; `30s` by default.
    #[builder(default = None)]
    pub sweep_every: Option<DurationText>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SandboxRuntime {
    Runc,
    #[default]
    Runsc,
}

/// The sidecar's checked settings, which only [`SidecarConfig::check`] builds.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(builder_method(vis = "pub(crate)"), field_defaults(setter(into)))]
pub struct SidecarSettings {
    pub(crate) listen_address: SocketAddr,
    pub(crate) sandbox: SandboxSettings,
    pub(crate) limits: LimitSettings,
    pub(crate) output: OutputSettings,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SandboxSettings {
    pub(crate) runtime: SandboxRuntime,
    pub(crate) image: String,
    pub(crate) docker_host: String,
    #[builder(default = 4_usize)]
    pub(crate) max_concurrent: usize,
    #[builder(default = 4_u64 << 30)]
    pub(crate) memory: u64,
    #[builder(default = 2_u32)]
    pub(crate) cpus: u32,
    #[builder(default = 512_i64)]
    pub(crate) processes: i64,
    #[builder(default = 2_u64 << 30)]
    pub(crate) scratch: u64,
    #[builder(default = Duration::from_secs(5))]
    pub(crate) docker_timeout: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub(crate) docker_retry: Duration,
    #[builder(default = Duration::from_secs(30))]
    pub(crate) sweep_every: Duration,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl SidecarConfig {
    /// Checks every number and the sandbox's runtime through `group`; the settings hold only once `Checks::finish`
    /// succeeds.
    pub fn check(&self, group: &mut Group<'_>) -> SidecarSettings {
        self.telemetry.check(&mut group.group("telemetry"));
        SidecarSettings::builder()
            .listen_address(self.listen_address)
            .sandbox(self.sandbox.check(&mut group.group("sandbox")))
            .limits(self.limits.check(&mut group.group("limits")))
            .output(self.output.check(&mut group.group("output")))
            .build()
    }
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl SandboxConfig {
    fn check(&self, group: &mut Group<'_>) -> SandboxSettings {
        let mut settings = SandboxSettings::builder()
            .runtime(self.runtime)
            .image(self.image.clone())
            .docker_host(self.docker_host.clone())
            .build();
        if self.runtime == SandboxRuntime::Runc && !self.compose_stack {
            group.refuse(
                "runtime",
                "runsc, or runc with sandbox.compose_stack set to true",
            );
            settings.runtime = SandboxRuntime::Runsc;
        }
        self.check_resources(group, &mut settings);
        self.check_engine(group, &mut settings);
        settings
    }

    fn check_resources(&self, group: &mut Group<'_>, settings: &mut SandboxSettings) {
        settings.max_concurrent = group
            .count(
                "max_concurrent",
                self.max_concurrent,
                settings.max_concurrent,
                MAX_CONCURRENT_RANGE,
            )
            .value;
        let memory = group.size(
            "memory",
            self.memory.as_ref(),
            settings.memory,
            MEMORY_RANGE,
        );
        settings.memory = memory.value;
        settings.cpus = group
            .count("cpus", self.cpus, settings.cpus, CPUS_RANGE)
            .value;
        settings.processes = group
            .count(
                "processes",
                self.processes,
                settings.processes,
                PROCESSES_RANGE,
            )
            .value;
        let scratch = group.size(
            "scratch",
            self.scratch.as_ref(),
            settings.memory / 2,
            SCRATCH_RANGE,
        );
        // The memory cgroup charges the scratch tmpfs, so a full one has to leave the converter room.
        if scratch.value >= settings.memory {
            let limit = format!("less than {}", format_size(settings.memory));
            group.refuse_number(&scratch, limit, &[&memory]);
        }
        settings.scratch = scratch.value;
    }

    fn check_engine(&self, group: &mut Group<'_>, settings: &mut SandboxSettings) {
        settings.docker_timeout = group
            .duration(
                "docker_timeout",
                self.docker_timeout.as_ref(),
                settings.docker_timeout,
                DOCKER_TIMEOUT_RANGE,
            )
            .value;
        settings.docker_retry = group
            .duration(
                "docker_retry",
                self.docker_retry.as_ref(),
                settings.docker_retry,
                DOCKER_RETRY_RANGE,
            )
            .value;
        settings.sweep_every = group
            .duration(
                "sweep_every",
                self.sweep_every.as_ref(),
                settings.sweep_every,
                SWEEP_EVERY_RANGE,
            )
            .value;
    }
}

impl SandboxRuntime {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Runc => "runc",
            Self::Runsc => "runsc",
        }
    }
}

const DEFAULT_DOCKER_HOST: &str = "unix:///var/run/docker.sock";
const DEFAULT_IMAGE: &str = "lorebay-renderer:latest";
const DEFAULT_LISTEN_ADDRESS: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 8080));
const MAX_CONCURRENT_RANGE: RangeInclusive<usize> = 1..=100;
const MEMORY_RANGE: RangeInclusive<u64> = 1 << 30..=64 << 30;
const CPUS_RANGE: RangeInclusive<u32> = 1..=64;
const PROCESSES_RANGE: RangeInclusive<i64> = 64..=4_096;
const SCRATCH_RANGE: RangeFrom<u64> = 256 << 20..;
const DOCKER_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(60);
const DOCKER_RETRY_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(60);
const SWEEP_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3_600);
