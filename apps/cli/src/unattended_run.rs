use std::env;
use std::ffi::OsStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_types::Secret;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Host, Url};
use uuid::Uuid;

use crate::agent_shell::{AgentNames, AgentShell, AgentTokenState, Source};
use crate::cli_env::CliEnv;
use crate::commands::api_path;
use crate::constants::{
    CLI_CONNECTION, CLI_LOGIN_REQUIRED, CLI_USAGE, CLIENT_ID_FIELD, CODE, GRANT_TYPE,
    INVALID_GRANT, NAMESPACES, REFRESH_TOKEN, RESOURCE, RUN_CREDENTIAL_ENV, RUN_SERVER_ENV,
    SHORTEST_SECRET,
};
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http, invalid_response, required_text, written_url};

/// The sign-in `LOREBAY_RUN_CREDENTIAL` holds, for a run with no browser; nothing of it is saved.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Run {
    pub grant: Grant,
    pub names: AgentNames,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Grant {
    client_id: String,
    credential: Secret<String>,
    token_endpoint: String,
    resource: String,
}

impl Grant {
    pub(crate) async fn access_token(&self, http: &Http) -> Result<Secret<String>> {
        let form = [
            (RESOURCE, self.resource.as_str()),
            (GRANT_TYPE, REFRESH_TOKEN),
            (CLIENT_ID_FIELD, self.client_id.as_str()),
            (REFRESH_TOKEN, self.credential.expose().as_str()),
        ];
        match http.tokens(&self.token_endpoint, &form).await {
            Ok(tokens) => Ok(tokens.access_token),
            Err(error) if error.is_ended() => Err(error.require_login()),
            Err(error) if error.body()[CODE] == INVALID_GRANT => Err(ended()),
            Err(error) => Err(error),
        }
    }
}

pub(crate) fn ended() -> Failure {
    Failure::local(
        CLI_LOGIN_REQUIRED,
        "The run's sign-in in LOREBAY_RUN_CREDENTIAL has ended. A person adds a new one with lorebay agent add-run.",
    )
}

pub(crate) async fn sign_in(value: &OsStr, env: CliEnv) -> Result<AgentShell> {
    let (client_id, credential) = split_credential(value)?;
    let server = run_server(RUN_CREDENTIAL_ENV)?;
    let discovery = Http::default_for(env)?
        .discover(&server)
        .await
        .map_err(name_server)?;
    let http = Http::for_discovery(env, &discovery)?;
    let grant = Grant::builder()
        .client_id(client_id)
        .credential(credential)
        .token_endpoint(http.metadata(&discovery.bases).await?.token_endpoint)
        .resource(discovery.bases.api.clone())
        .build();
    let token = grant.access_token(&http).await?;
    let namespace = token_namespace(&token)?;
    // A claim that can't be a path segment is the server's fault, not the command's.
    let path =
        api_path(&[NAMESPACES, &namespace, "session-start"]).map_err(|_| invalid_response())?;
    let secrets = (token.expose().as_str(), grant.credential.expose().as_str());
    let start = http
        .get_with_token(&discovery.bases, secrets, &format!("{path}?check=true"))
        .await?;
    run_shell(discovery, grant, token, &start, env)
}

fn run_shell(
    discovery: Discovery,
    grant: Grant,
    token: Secret<String>,
    start: &Value,
    env: CliEnv,
) -> Result<AgentShell> {
    let agent = &start["agent"];
    let id = Uuid::parse_str(required_text(agent, "id")?).map_err(|_| invalid_response())?;
    let names = AgentNames::builder()
        .agent(required_text(agent, "name")?)
        .sponsor_id(required_text(&start["sponsor"], "id")?)
        .sponsor_name(required_text(&start["sponsor"], "name")?)
        .build();
    Ok(AgentShell::builder()
        .id(id)
        .pointer_namespace(required_text(&start["namespace"], "slug")?)
        .pointer_id(required_text(&start["namespace"], "id")?)
        // Absent once the run's space is deleted, so a command then names one.
        .space(start["space"]["id"].as_str().map(str::to_owned))
        .bases(discovery.bases.clone())
        .surfaces(discovery.surfaces.clone())
        .discovery(discovery)
        .source(Source::Run(
            Run::builder().grant(grant).names(names).build(),
        ))
        .env(env)
        .token_state(AgentTokenState::shared(token))
        .build())
}

// A client ID can be a metadata document's address, so only the last `.` ends it.
fn split_credential(value: &OsStr) -> Result<(String, Secret<String>)> {
    value
        .to_str()
        // A pasted space or line break, which the server would only answer as an ended sign-in.
        .filter(|text| !text.contains(|c: char| c.is_whitespace() || c.is_control()))
        .and_then(|text| text.rsplit_once('.'))
        .filter(|(client_id, credential)| !client_id.is_empty() && !credential.is_empty())
        .map(|(client_id, credential)| (client_id.to_owned(), credential.to_owned().into()))
        .ok_or_else(|| {
            Failure::local(
                CLI_USAGE,
                format!("{RUN_CREDENTIAL_ENV} must hold <client_id>.<credential>, as the unattended-run command printed it."),
            )
        })
}

// A secret set here by mistake would leave in a DNS or proxy request, so this runs before any client exists.
pub(crate) fn run_server(beside: &str) -> Result<String> {
    let server = env::var(RUN_SERVER_ENV)
        .ok()
        .filter(|server| !server.trim().is_empty())
        .ok_or_else(|| {
            Failure::local(
                CLI_USAGE,
                format!("Set LOREBAY_SERVER to the server's address, beside {beside}."),
            )
        })?;
    match written_url(&server) {
        Ok(url) if !may_hold_secret(&url) => Ok(server),
        _ => Err(Failure::local(
            CLI_USAGE,
            format!(
                "{RUN_SERVER_ENV} isn't a server's address. Give the server's host name or API base, such as lorebay.example.com: HTTPS, or HTTP on localhost, 127.0.0.0/8 or ::1, with no credentials, query or fragment. Check that no code, credential or token was pasted into it, as a name or path part of {SHORTEST_SECRET} or more characters may be one."
            ),
        )),
    }
}

// A code, a credential and an access token each end in their secret, so it ends the host name or a path part.
fn may_hold_secret(url: &Url) -> bool {
    let host = match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            name.split('.').any(str::is_empty)
                || name
                    .rsplit('.')
                    .next()
                    .is_some_and(|last| last.len() >= SHORTEST_SECRET)
        }
        _ => false,
    };
    host || url.path().split(['/', '.']).any(|part| {
        part.len() >= SHORTEST_SECRET
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

// Never echoes the address or its host: a value that passes for an address may still be a secret.
fn name_server(error: Failure) -> Failure {
    if error.body()[CODE] != CLI_CONNECTION {
        return error;
    }
    Failure::local(
        CLI_CONNECTION,
        format!(
            "Could not reach a Lorebay server at the address in {RUN_SERVER_ENV}, or verify its certificate."
        ),
    )
}

// The server signed it a moment ago; the CLI reads the claim only to address its first call.
fn token_namespace(token: &Secret<String>) -> Result<String> {
    token
        .expose()
        .split('.')
        .nth(1)
        .and_then(|payload| URL_SAFE_NO_PAD.decode(payload).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|claims| claims["tenant_id"].as_str().map(str::to_owned))
        .ok_or_else(invalid_response)
}
