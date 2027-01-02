use std::io::{self, Read, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lorebay_config::{SectionSources, process_environment};
use lorebay_daemon::{check, hash_password, run};
use lorebay_http::readiness;
use lorebay_server::{ServerCommand, ServerConfig};
use lorebay_telemetry::{ServiceInfo, init};
use lorebay_types::Secret;
use tokio::runtime::Builder;
use typed_builder::TypedBuilder;

const CONFIG_ENV_PREFIX: &str = "LOREBAY";
// Debug builds' deepest writes nearly fill Tokio's 2 MiB default; the extra is only reserved.
const WORKER_STACK_BYTES: usize = 4 * 1024 * 1024;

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
    /// Check the configuration without binding ports or opening the database.
    Check,
    /// Read a password from standard input and print its Argon2id hash.
    HashPassword,
    /// Check the configured server's HTTP readiness without starting it.
    Readiness,
    #[command(flatten)]
    Server(ServerCommand),
}

fn main() -> Result<()> {
    if let Some(result) = lorebay_core::run_image_child() {
        return result;
    }
    run_host()
}

fn run_host() -> Result<()> {
    Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(WORKER_STACK_BYTES)
        .build()?
        .block_on(serve_host())
}

async fn serve_host() -> Result<()> {
    let args = Args::parse();
    if let Some(Command::HashPassword) = args.command {
        return print_password_hash();
    }
    let config = ServerConfig::load(
        &SectionSources::builder()
            .env_prefix(CONFIG_ENV_PREFIX)
            .json_file(args.config)
            .dotenv_file(args.dotenv)
            .environment(process_environment(CONFIG_ENV_PREFIX)?)
            .build(),
    )?;
    if let Some(Command::Check) = args.command {
        check(config).await?;
        return writeln!(io::stdout().lock(), "Configuration is valid")
            .context("could not write check result");
    }
    if let Some(Command::Readiness) = args.command {
        let address = config
            .internal_listen_address
            .context("missing internal_listen_address")?;
        return readiness(address, config.readiness_timeout()).await;
    }
    let command = match args.command {
        Some(Command::Server(command)) => command,
        _ => ServerCommand::default(),
    };
    let _telemetry = if matches!(command, ServerCommand::Serve) {
        Some(init(
            &ServiceInfo::builder()
                .name("lorebayd")
                .version(env!("CARGO_PKG_VERSION"))
                .build(),
            &config.telemetry,
        )?)
    } else {
        None
    };
    run(config, command).await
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
