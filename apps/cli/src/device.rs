use std::time::Duration;

use lorebay_types::Secret;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::signal::ctrl_c;
use tokio::time::{Instant, sleep, timeout_at};
use typed_builder::TypedBuilder;
use url::Url;

use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, CLI_SIGN_IN_SURFACE, CLIENT_ID_FIELD, CODE, DEFAULT_DEVICE_NAME,
    DETAIL, DEVICE_CODE, DEVICE_NAME_FIELD, EXIT_CODE, FAILURE_EXIT, FEATURE_UNSUPPORTED,
    GRANT_TYPE, OAUTH_SURFACE, RESOURCE,
};
use crate::credentials::{Bases, Store};
use crate::error::{Failure, Result};
use crate::http::{
    CLIENT_ID, Discovery, Http, Metadata, Tokens, decode, decode_body, login_address, on_bases,
    retry_after, sign_in_from_tokens, tokens_from_value,
};
use crate::login::open_browser;
use crate::output;

pub(crate) async fn login(store: &Store, address: &str, no_browser: bool) -> Result<()> {
    let http = Http::new()?;
    let Discovery {
        bases, surfaces, ..
    } = http.discover(address).await?;
    if [CLI_SIGN_IN_SURFACE, OAUTH_SURFACE]
        .iter()
        .any(|required| !surfaces.iter().any(|surface| surface == required))
    {
        return Err(Failure::local(
            FEATURE_UNSUPPORTED,
            "This Lorebay server doesn't support `login`.",
        ));
    }
    let metadata = http.metadata(&bases).await?;
    let device_name = current_device_name();
    let started = Instant::now();
    let request = start(&http, &metadata, device_name.as_deref()).await?;
    on_bases(&bases, &request.verification_uri)?;
    on_bases(&bases, request.verification_uri_complete.expose())?;
    let deadline = started
        .checked_add(Duration::from_secs(request.expires_in))
        .ok_or_else(invalid_request)?;
    show_code(
        &request.verification_uri,
        request.verification_uri_complete.expose(),
        request.user_code.expose(),
    )?;
    if !no_browser {
        open_browser(request.verification_uri_complete.expose().clone());
    }
    let tokens = tokio::select! {
        result = timeout_at(deadline, poll(&http, &metadata, &request, &bases)) =>
            result.map_err(|_| expired(&bases.web))??,
        _ = ctrl_c() => return Err(Failure::local(CLI_CANCELLED, "Sign-in cancelled.")),
    };
    let mut sign_in = sign_in_from_tokens(bases, surfaces, metadata.token_endpoint, tokens)?;
    sign_in.device = Some(device_name.unwrap_or_else(|| DEFAULT_DEVICE_NAME.to_owned()));
    let _lock = store.lock().await?;
    store.save(sign_in)
}

pub(crate) fn current_device_name() -> Option<String> {
    device_name_from_host(whoami::hostname().ok().as_deref())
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
const DEFAULT_INTERVAL_SECONDS: u64 = 5;
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const DEVICE_NAME_MAX_CHARS: usize = 100;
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

fn device_name_from_host(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return None;
    }
    let bounded: String = trimmed.chars().take(DEVICE_NAME_MAX_CHARS).collect();
    Some(bounded.trim_end().to_owned())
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
