use std::collections::BTreeMap;
use std::env;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lorebay_config::{SectionSources, SectionsError};
use lorebay_daemon::{embedded_pages, hash_password, run};
use lorebay_http::readiness;
use lorebay_server::{ServerCommand, ServerConfig};
use lorebay_telemetry::{ServiceInfo, init};
use lorebay_types::Secret;
use typed_builder::TypedBuilder;

const CONFIG_ENV_PREFIX: &str = "LOREBAY";
const DEPLOYMENT_ENVIRONMENT: &str = "production";

#[derive(Clone, Debug, Parser, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[command(name = "lorebayd", version, about = "Run the Lorebay server")]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    /// JSON configuration file.
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Env file loaded before process environment overrides.
    #[arg(long, global = true)]
    dotenv: Option<PathBuf>,
}

#[derive(Clone, Debug, Subcommand)]
enum Command {
    /// Read a password from standard input and print its Argon2id hash.
    HashPassword,
    /// Check the configured server's HTTP readiness without starting it.
    Readiness,
    #[command(flatten)]
    Server(ServerCommand),
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(Command::HashPassword) = args.command {
        return print_password_hash();
    }
    let config = ServerConfig::load(
        &SectionSources::builder()
            .env_prefix(CONFIG_ENV_PREFIX)
            .json_file(args.config)
            .dotenv_file(args.dotenv)
            .environment(configuration_environment()?)
            .build(),
    )?;
    if let Some(Command::Readiness) = args.command {
        let address = config
            .internal_listen_address
            .context("missing internal_listen_address")?;
        return readiness(address).await;
    }
    let pages = embedded_pages(&config)?;
    let command = match args.command {
        Some(Command::Server(command)) => command,
        _ => ServerCommand::default(),
    };
    let _telemetry = if matches!(command, ServerCommand::Allowlist { .. }) {
        None
    } else {
        Some(init(
            &ServiceInfo::builder()
                .name("lorebayd")
                .version(env!("CARGO_PKG_VERSION"))
                .environment(DEPLOYMENT_ENVIRONMENT)
                .build(),
            &config.telemetry,
        )?)
    };
    run(config, command, pages).await
}

fn configuration_environment() -> Result<BTreeMap<String, String>, SectionsError> {
    env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.to_string_lossy().into_owned();
            if !key
                .to_ascii_uppercase()
                .starts_with(&format!("{CONFIG_ENV_PREFIX}__"))
            {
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

fn print_password_hash() -> Result<()> {
    let mut password = String::new();
    io::stdin()
        .read_to_string(&mut password)
        .context("could not read password from standard input")?;
    if password.ends_with('\n') {
        password.pop();
        if password.ends_with('\r') {
            password.pop();
        }
    }
    let password = Secret::from(password);
    writeln!(
        io::stdout().lock(),
        "{}",
        hash_password(password.expose())?.expose()
    )
    .context("could not write password hash")
}
