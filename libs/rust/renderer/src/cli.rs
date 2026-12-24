use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lorebay_config::{Checks, SectionSources, SectionsError, load_sections};
use lorebay_telemetry::{Config as TelemetryConfig, ServiceInfo, init};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use typed_builder::TypedBuilder;

use crate::{SidecarConfig, convert, serve_sidecar};

/// Runs the renderer sidecar or its sandbox converter.
#[expect(
    clippy::print_stderr,
    reason = "startup errors can precede logging initialization"
)]
pub fn run_cli() -> ExitCode {
    match Args::parse().command {
        Some(Command::Convert) => convert(),
        None | Some(Command::Serve) => match serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error:#}");
                ExitCode::FAILURE
            }
        },
    }
}

#[derive(Clone, Debug, Parser, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[command(version, about = "Run the Lorebay renderer")]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Debug, Subcommand)]
enum Command {
    /// Read a job and its source from stdin and write the rendition to stdout.
    Convert,
    /// Serve render requests over HTTP.
    Serve,
}

const CONFIG_ENV_PREFIX: &str = "LOREBAY_RENDERER";
const CONFIG_ENV_SEPARATOR: &str = "__";

#[tokio::main]
async fn serve() -> Result<()> {
    let dotenv = PathBuf::from(".env");
    let sources = SectionSources::builder()
        .env_prefix(CONFIG_ENV_PREFIX)
        .dotenv_file(dotenv.exists().then_some(dotenv))
        .environment(configuration_environment()?)
        .build();
    let loaded = load_sections::<SidecarConfig>(&sources)?;
    Checks::new(loaded.unknown).finish()?;
    let config = loaded.settings;
    config.check()?;
    let _telemetry = init(
        &ServiceInfo::builder()
            .name(env!("CARGO_PKG_NAME"))
            .version(env!("CARGO_PKG_VERSION"))
            .environment("production")
            .build(),
        &TelemetryConfig::default(),
    )?;

    let mut interrupt = signal(SignalKind::interrupt()).context("could not register SIGINT")?;
    let mut terminate = signal(SignalKind::terminate()).context("could not register SIGTERM")?;
    let (stopped, shutdown) = watch::channel(false);
    let listener = TcpListener::bind(config.listen_address)
        .await
        .context("could not bind listen_address")?;
    let stopper = tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {},
            _ = terminate.recv() => {},
        }
        stopped.send_replace(true);
    });
    let served = serve_sidecar(config, listener, shutdown).await;
    stopper.abort();
    served
}

fn configuration_environment() -> Result<BTreeMap<String, String>, SectionsError> {
    env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.to_string_lossy().into_owned();
            let suffix = key.strip_prefix(CONFIG_ENV_PREFIX)?;
            if !suffix.starts_with(CONFIG_ENV_SEPARATOR) {
                return None;
            }
            Some(
                value
                    .into_string()
                    .map(|value| (key.clone(), value))
                    .map_err(|_| SectionsError::Invalid {
                        key,
                        reason: "value must be valid UTF-8".into(),
                    }),
            )
        })
        .collect()
}
