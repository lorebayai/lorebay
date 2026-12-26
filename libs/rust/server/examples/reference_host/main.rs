use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use axum::extract::FromRef;
use clap::Parser;
use lorebay_auth::{AccountInbound, AuthState, default_sign_up_policy};
use lorebay_config::SectionSources;
use lorebay_messages::HostCatalogs;
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_telemetry::{ServiceInfo, init};
use typed_builder::TypedBuilder;

use policy::{RefCallerPolicy, RefSignUp};
use routes::{FakeHostedStore, ref_routes};

mod kinds;
mod org_deletion;
mod policy;
mod routes;
mod words;

const CONFIG_ENV_PREFIX: &str = "LOREBAY_REF";
const CATALOGS: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&kinds::messages::MESSAGES],
};

#[derive(Clone, Debug, Parser, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Args {
    #[command(subcommand)]
    command: Option<ServerCommand>,
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true)]
    dotenv: Option<PathBuf>,
}

fn main() -> Result<()> {
    if let Some(result) = lorebay_core::run_image_child() {
        return result;
    }
    run_host()
}

#[tokio::main]
async fn run_host() -> Result<()> {
    let args = Args::parse();
    let environment: BTreeMap<_, _> = env::vars()
        .filter(|(key, _)| {
            key.to_ascii_uppercase()
                .starts_with(&format!("{CONFIG_ENV_PREFIX}__"))
        })
        .collect();
    let config = ServerConfig::load(
        &SectionSources::builder()
            .env_prefix(CONFIG_ENV_PREFIX)
            .json_file(args.config)
            .dotenv_file(args.dotenv)
            .environment(environment)
            .build(),
    )?;
    ensure!(
        !config.org.bootstrap,
        "reference_host requires org.bootstrap = false"
    );
    let provider_url = config
        .identity
        .issuers
        .first()
        .context("reference_host requires identity.issuers[0]")?
        .issuer
        .clone();
    let store = Arc::new(FakeHostedStore::new(provider_url));
    let command = args.command.unwrap_or_default();
    let _telemetry = if matches!(command, ServerCommand::Serve) {
        Some(init(
            &ServiceInfo::builder()
                .name("reference_host")
                .version(env!("CARGO_PKG_VERSION"))
                .environment("development")
                .build(),
            &config.telemetry,
        )?)
    } else {
        None
    };
    let startup_store = store.clone();
    let sign_up = RefSignUp(default_sign_up_policy(&config.identity));
    Server::builder(config)
        .command(command)
        .mcp_server_name("reference_host")
        .server_words(words::words())
        .catalogs(CATALOGS)
        .request_kinds(vec![Arc::new(kinds::VendorCheck)])
        .widget_kinds(kinds::widgets())
        .account_store(store.clone())
        .initialize(move |state| {
            startup_store.bind(AccountInbound::new(AuthState::from_ref(state)))
        })
        .caller_policy(Arc::new(RefCallerPolicy))
        .sign_up_policy(Arc::new(sign_up))
        .openapi(routes::openapi())
        .routes(vec![ref_routes(store)])
        .run()
        .await
}
