use std::ffi::OsStr;
use std::sync::{Arc, Mutex};

use lorebay_types::Secret;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::cli_env::CliEnv;
use crate::commands::api_path;
use crate::constants::CLI_USAGE;
use crate::credentials::{Credential, SavedState, Session, SignIn};
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http};
use crate::unattended_run::run_server;

pub(crate) const TOKEN_ENV: &str = "LOREBAY_TOKEN";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalToken {
    pub secret: Secret<String>,
    pub discovery: Discovery,
    #[builder(default = Arc::new(Mutex::new(SavedState::default())))]
    pub state: Arc<Mutex<SavedState>>,
}

pub(crate) async fn sign_in(value: &OsStr, env: CliEnv) -> Result<SignIn> {
    let (namespace, secret) = split(value)?;
    let server = run_server(TOKEN_ENV)?;
    let discovery = Http::default_for(env)?.discover(&server).await?;
    let id = Uuid::parse_str(&namespace).map_err(|_| invalid())?;
    Ok(SignIn::builder()
        .id(id)
        .namespace(namespace.clone())
        .slug(namespace)
        .surfaces(discovery.surfaces.clone())
        .bases(discovery.bases.clone())
        .credential(Credential::Token(
            PersonalToken::builder()
                .secret(secret)
                .discovery(discovery)
                .build(),
        ))
        .build())
}

fn split(value: &OsStr) -> Result<(String, Secret<String>)> {
    let value = value
        .to_str()
        .filter(|value| !value.contains(|c: char| c.is_whitespace() || c.is_control()))
        .ok_or_else(invalid)?;
    let (namespace, random) = value
        .strip_prefix("lbt_")
        .and_then(|v| v.split_once('.'))
        .ok_or_else(invalid)?;
    Uuid::parse_str(namespace).map_err(|_| invalid())?;
    if random.is_empty() {
        return Err(invalid());
    }
    Ok((namespace.to_owned(), Secret::from(value.to_owned())))
}

fn invalid() -> Failure {
    Failure::local(
        CLI_USAGE,
        "LOREBAY_TOKEN must hold the token's secret, as lorebay token create printed it.",
    )
}

pub(crate) async fn check_namespace(session: &Session, namespace: &str) -> Result<()> {
    let path = api_path(&["namespaces", namespace])?;
    Http::for_session(session)?
        .authorized(session, reqwest::Method::GET, &path, None)
        .await?;
    Ok(())
}
