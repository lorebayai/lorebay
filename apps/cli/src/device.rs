use std::env;
use std::io;
use std::time::Duration;

use lorebay_types::Secret;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::signal::ctrl_c;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};

use crate::cli_env::CliEnv;
use crate::commands::api_path;
use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, CLI_SIGN_IN_SURFACE, CLI_USAGE, CLIENT_ID_FIELD, CODE,
    DEFAULT_DEVICE_NAME, DETAIL, DEVICE_CODE, DEVICE_NAME_FIELD, EXIT_CODE, FAILURE_EXIT,
    FEATURE_UNSUPPORTED, GRANT_TYPE, NAMESPACES, OAUTH_SURFACE, RESOURCE,
};
use crate::credentials::{Bases, CliSignIn, Store, now};
use crate::error::{Failure, Result};
use crate::http::{
    CLIENT_ID, Discovery, Http, Metadata, Tokens, decode, decode_body, invalid_response,
    login_address, on_bases, required_text, retry_after, sign_in_from_tokens, tokens_from_value,
};
use crate::links::authority;
use crate::login::open_browser;
use crate::output::{self, AfterOutput, Outcome};

pub(crate) async fn login(
    store: &Store,
    server: Option<String>,
    no_browser: bool,
) -> Result<Outcome> {
    let end_limit = end_sign_in_limit()?;
    let address = match server {
        Some(server) => server,
        None => last_or_asked_server(store)?,
    };
    let (http, discovery) = discover_login(store, &address).await?;
    let limits = discovery.resolved_limits();
    let Discovery {
        bases,
        surfaces,
        commands,
        limits: raw_limits,
        ..
    } = discovery;
    let metadata = http.metadata(&bases).await?;
    let device_name = current_device_name(limits.device_name_max_chars);
    let started = Instant::now();
    let request = start(&http, &metadata, device_name.as_deref()).await?;
    on_bases(&bases, &request.verification_uri)?;
    on_bases(&bases, request.verification_uri_complete.expose())?;
    let complete = complete_with_namespace(
        request.verification_uri_complete.expose(),
        store.namespace.as_deref(),
    )?;
    let deadline = started
        .checked_add(Duration::from_secs(request.expires_in))
        .ok_or_else(invalid_request)?;
    show_code(
        &request.verification_uri,
        &complete,
        request.user_code.expose(),
    )?;
    if !no_browser {
        open_browser(complete);
    }
    let tokens = tokio::select! {
        result = timeout_at(deadline, poll(&http, &metadata, &request, &bases)) =>
            result.map_err(|_| expired(&bases.web))??,
        _ = ctrl_c() => {
            let detail = if cancel(&http, &metadata, &request, end_limit).await {
                "Sign-in cancelled."
            } else {
                "Stopped waiting for sign-in. The server didn't confirm cancellation. Don't confirm the link in your browser."
            };
            return Err(Failure::local(CLI_CANCELLED, detail));
        }
    };
    let mut sign_in = sign_in_from_tokens(bases, surfaces, metadata.token_endpoint, tokens)?;
    sign_in.commands = commands;
    sign_in.device = Some(device_name.unwrap_or_else(|| DEFAULT_DEVICE_NAME.to_owned()));
    sign_in.limits = raw_limits;
    sign_in.limits_fetched_at = Some(now());
    save_named(store, &http, sign_in, (end_limit, limits.request_timeout)).await
}

/// Reads the namespace and the signed-in person's record in it, which a server without
/// profiles still serves.
pub(crate) async fn read_named(
    namespace: &str,
    get: impl AsyncFn(String) -> Result<Value>,
) -> Result<(Value, Value)> {
    let record = get(api_path(&[NAMESPACES, namespace])?).await?;
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("person_id", required_text(&record, "person_id")?)
        .finish();
    let path = api_path(&[NAMESPACES, namespace, "people"])?;
    let mut people = get(format!("{path}?{query}")).await?;
    let person = people["items"][0].take();
    Ok((record, person))
}

pub(crate) fn current_device_name(max_chars: usize) -> Option<String> {
    device_name_from_host(whoami::hostname().ok().as_deref(), max_chars)
}

async fn discover_login(store: &Store, address: &str) -> Result<(Http, Discovery)> {
    let discovery = Http::default_for(store.env)?.discover(address).await?;
    if [CLI_SIGN_IN_SURFACE, OAUTH_SURFACE]
        .iter()
        .any(|required| !discovery.surfaces.iter().any(|surface| surface == required))
    {
        return Err(Failure::local(
            FEATURE_UNSUPPORTED,
            "This Lorebay server doesn't support `login`.",
        ));
    }
    let http = Http::for_discovery(store.env, &discovery)?;
    Ok((http, discovery))
}

pub(crate) fn show_code(uri: &str, complete: &str, code: &str) -> Result<()> {
    output::hint(&format!("Open this address to sign in: {uri}"))?;
    output::hint(&format!("Enter this code: {code}"))?;
    output::hint(&format!("Or open this link: {complete}"))?;
    output::hint(&format!(
        "Code {code}. Confirm in your browser only if it shows this code."
    ))
}

const ACCESS_DENIED: &str = "access_denied";
const AUTHORIZATION_PENDING: &str = "authorization_pending";
const EXPIRED_TOKEN: &str = "expired_token";
const DEFAULT_END_SIGN_IN_SECONDS: u64 = 5;
const MAX_END_SIGN_IN_SECONDS: u64 = 60;
const DEFAULT_INTERVAL_SECONDS: u64 = 5;
const END_SIGN_IN_TIMEOUT_ENV: &str = "LOREBAY_END_SIGN_IN_TIMEOUT_SECONDS";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const SLOW_DOWN: &str = "slow_down";
const SLOW_DOWN_INCREMENT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceRequest {
    device_code: Secret<String>,
    user_code: Secret<String>,
    verification_uri: String,
    verification_uri_complete: Secret<String>,
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

async fn cancel(
    http: &Http,
    metadata: &Metadata,
    request: &DeviceRequest,
    limit: Duration,
) -> bool {
    let Some(endpoint) = metadata.device_authorization_endpoint.as_ref() else {
        return false;
    };
    let form = [
        (CLIENT_ID_FIELD, CLIENT_ID),
        (DEVICE_CODE, request.device_code.expose().as_str()),
    ];
    matches!(
        timeout(limit, http.client.delete(endpoint).form(&form).send()).await,
        Ok(Ok(response)) if response.status().is_success()
    )
}

async fn start(http: &Http, metadata: &Metadata, name: Option<&str>) -> Result<DeviceRequest> {
    let endpoint = metadata
        .device_authorization_endpoint
        .as_ref()
        .ok_or_else(|| {
            Failure::local(CLI_CONNECTION, "The server does not offer device sign-in.")
        })?;
    let mut form = vec![(CLIENT_ID_FIELD, CLIENT_ID)];
    if let Some(name) = name {
        form.push((DEVICE_NAME_FIELD, name));
    }
    let response = http
        .client
        .post(endpoint)
        .form(&form)
        .send()
        .await
        .map_err(Failure::connection)?;
    let request: DeviceRequest =
        serde_json::from_value(decode(response, &[]).await?).map_err(|_| invalid_request())?;
    if request.device_code.expose().is_empty()
        || request.user_code.expose().is_empty()
        || request.expires_in == 0
        || request.interval == 0
    {
        return Err(invalid_request());
    }
    Ok(request)
}

fn device_name_from_host(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return None;
    }
    let bounded: String = trimmed.chars().take(max_chars).collect();
    let result = bounded.trim_end();
    (!result.is_empty()).then(|| result.to_owned())
}

async fn poll(
    http: &Http,
    metadata: &Metadata,
    request: &DeviceRequest,
    bases: &Bases,
) -> Result<Tokens> {
    let mut interval = Duration::from_secs(request.interval);
    let mut delay = interval;
    loop {
        sleep(delay.min(Duration::from_secs(request.expires_in))).await;
        let response = http
            .client
            .post(&metadata.token_endpoint)
            .form(&[
                (RESOURCE, bases.api.as_str()),
                (GRANT_TYPE, DEVICE_GRANT),
                (CLIENT_ID_FIELD, CLIENT_ID),
                (DEVICE_CODE, request.device_code.expose().as_str()),
            ])
            .send()
            .await;
        let Ok(response) = response else {
            delay = delay.saturating_mul(2);
            continue;
        };
        let status = response.status();
        if status.is_server_error() {
            delay = delay.saturating_mul(2);
            continue;
        }
        let retry_after = retry_after(&response).unwrap_or_default();
        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(_) => {
                delay = delay.saturating_mul(2);
                continue;
            }
        };
        if status == StatusCode::TOO_MANY_REQUESTS {
            delay = interval.max(retry_after);
            continue;
        }
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_request())?;
        match decode_body(
            status,
            body,
            &[request.device_code.expose(), request.user_code.expose()],
        ) {
            Ok(body) => return tokens_from_value(body),
            Err(error) => match error.body()[CODE].as_str() {
                Some(AUTHORIZATION_PENDING) => {}
                Some(SLOW_DOWN) => interval = interval.saturating_add(SLOW_DOWN_INCREMENT),
                Some(ACCESS_DENIED) => {
                    return Err(Failure::server(json!({
                        (CODE): ACCESS_DENIED, (EXIT_CODE): FAILURE_EXIT, (DETAIL): "Sign-in was declined."
                    })));
                }
                Some(EXPIRED_TOKEN) => return Err(expired(&bases.web)),
                _ => return Err(error),
            },
        }
        delay = interval;
    }
}

fn last_or_asked_server(store: &Store) -> Result<String> {
    if let Some(server) = store.last_server()? {
        return Ok(server);
    }
    output::hint("Server address:")?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let address = answer.trim();
    if address.is_empty() {
        return Err(Failure::local(
            CLI_USAGE,
            "No server given. Run lorebay login --server <address>.",
        ));
    }
    Ok(address.to_owned())
}

/// Saves only once the server has named the person and the namespace.
async fn save_named(
    store: &Store,
    http: &Http,
    sign_in: CliSignIn,
    (end_limit, request_timeout): (Duration, Duration),
) -> Result<Outcome> {
    let unsaved = sign_in.clone();
    match name_and_save(store, http, sign_in).await {
        Ok((mut outcome, replaced)) => {
            let ending = Ending::builder()
                .replaced(replaced)
                .limit(end_limit)
                .env(store.env)
                .request_timeout(request_timeout);
            outcome.ending = Some(AfterOutput::EndSignIns(ending.build()));
            Ok(outcome)
        }
        Err(error) => {
            let device = unsaved.device.clone().unwrap_or_default();
            let left = if http.end_dropped(unsaved, end_limit).await {
                format!("The new CLI sign-in {device} was ended again")
            } else {
                format!("Sign out the new CLI sign-in {device} in Settings, under Tokens")
            };
            Err(error.context(&format!("{left}; this device's sign-ins are unchanged.")))
        }
    }
}

async fn name_and_save(
    store: &Store,
    http: &Http,
    mut sign_in: CliSignIn,
) -> Result<(Outcome, Vec<CliSignIn>)> {
    let (record, person) = read_named(&sign_in.namespace_id, async |path: String| {
        http.get_unsaved(&sign_in, &path).await
    })
    .await?;
    sign_in.person_id = Some(required_text(&record, "person_id")?.to_owned());
    let person = required_text(&person, "name")?;
    let namespace = required_text(&record, "name")?;
    let web = Url::parse(&sign_in.bases.web).map_err(|_| invalid_response())?;
    let host = authority(&web);
    let device = sign_in.device.clone().unwrap_or_default();
    let detail = format!("Signed in to {host} as {person} in {namespace} · CLI sign-in {device}");
    let body = json!({
        "server": host, "person": person, "namespace": namespace, "device": device,
        (DETAIL): detail,
    });
    let _lock = store.lock().await?;
    let replaced = store.save(sign_in)?;
    Ok((Outcome::sentence(body, detail), replaced))
}

/// How long signing in waits for the server to end the sign-in it replaced.
fn end_sign_in_limit() -> Result<Duration> {
    let Some(value) = env::var_os(END_SIGN_IN_TIMEOUT_ENV) else {
        return Ok(Duration::from_secs(DEFAULT_END_SIGN_IN_SECONDS));
    };
    let seconds = value.to_str().and_then(|text| text.parse().ok());
    let allowed = 1..=MAX_END_SIGN_IN_SECONDS;
    let seconds = seconds.filter(|seconds| allowed.contains(seconds)).ok_or_else(|| {
        let detail = format!(
            "{END_SIGN_IN_TIMEOUT_ENV} must be whole seconds from 1 to {MAX_END_SIGN_IN_SECONDS}."
        );
        Failure::local(CLI_USAGE, detail)
    })?;
    Ok(Duration::from_secs(seconds))
}

/// The sign-ins a new one replaced, ended after its result is printed so nobody waits to see it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Ending {
    replaced: Vec<CliSignIn>,
    limit: Duration,
    env: CliEnv,
    request_timeout: Duration,
}

impl Ending {
    pub(crate) async fn run(self) -> Result<()> {
        let http = Http::with_timeout(self.env, self.request_timeout)?;
        let mut all_ended = true;
        for earlier in self.replaced {
            all_ended &= http.end_dropped(earlier, self.limit).await;
        }
        if !all_ended {
            output::hint(
                "The earlier sign-in on this device couldn't be ended. Sign it out in Settings, under Tokens.",
            )?;
        }
        Ok(())
    }
}

fn complete_with_namespace(complete: &str, namespace: Option<&str>) -> Result<String> {
    let Some(namespace) = namespace.filter(|value| !value.is_empty()) else {
        return Ok(complete.to_owned());
    };
    let mut url = Url::parse(complete).map_err(|_| invalid_request())?;
    url.query_pairs_mut().append_pair("namespace", namespace);
    Ok(url.into())
}

fn default_interval() -> u64 {
    DEFAULT_INTERVAL_SECONDS
}

fn expired(server: &str) -> Failure {
    let address =
        Url::parse(server).map_or_else(|_| "<server>".to_owned(), |url| login_address(&url));
    Failure::server(
        json!({(CODE): EXPIRED_TOKEN, (EXIT_CODE): FAILURE_EXIT, (DETAIL): format!("Device sign-in expired; run `lorebay login --server {address}` again.")}),
    )
}

fn invalid_request() -> Failure {
    Failure::local(
        CLI_CONNECTION,
        "The server returned an invalid device sign-in response.",
    )
}
