use std::time::Duration;

use lorebay_types::Secret;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::signal::ctrl_c;
use tokio::time::{Instant, sleep, timeout_at};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::constants::{CLI_CANCELLED, CODE};
use crate::credentials::CliSignIn;
use crate::device::show_code;
use crate::error::{Failure, Result};
use crate::http::{Http, api_url, decode, decode_body, invalid_response, on_bases};
use crate::login::open_browser;
use crate::output;

const STEPS_PATH: &str = "/v1/me/cli-steps";
const FRESH_SIGN_IN_REQUIRED: &str = "session.fresh_sign_in_required";
const MAX_STEP_SECONDS: u64 = 600;

pub(crate) fn take_challenge(error: &mut Failure) -> Option<Secret<String>> {
    let Failure::Server { body, .. } = error else {
        return None;
    };
    if body[CODE] != FRESH_SIGN_IN_REQUIRED {
        return None;
    }
    let challenge = body.as_object_mut()?.remove("challenge")?;
    if body["status"] != StatusCode::FORBIDDEN.as_u16() {
        return None;
    }
    match challenge {
        Value::String(text) if !text.is_empty() => Some(text.into()),
        _ => None,
    }
}

pub(crate) async fn confirm(
    http: &Http,
    sign_in: &CliSignIn,
    challenge: &Secret<String>,
) -> Result<()> {
    let started = Instant::now();
    let response = http
        .client
        .post(api_url(&sign_in.bases, STEPS_PATH)?)
        .bearer_auth(sign_in.access_token.expose())
        .json(&json!({ "challenge": challenge.expose() }))
        .send()
        .await
        .map_err(Failure::connection)?;
    let step: Step = serde_json::from_value(
        decode(
            response,
            &[sign_in.access_token.expose(), challenge.expose()],
        )
        .await?,
    )
    .map_err(|_| invalid_response())?;
    let deadline = started
        .checked_add(Duration::from_secs(step.expires_in))
        .ok_or_else(invalid_response)?;
    if step.interval == 0
        || !(1..=MAX_STEP_SECONDS).contains(&step.expires_in)
        || step.user_code.expose().is_empty()
    {
        return Err(invalid_response());
    }
    on_bases(&sign_in.bases, &step.verification_uri)?;
    on_bases(&sign_in.bases, step.verification_uri_complete.expose())?;
    let url = Url::parse(&step.verification_uri).map_err(|_| invalid_response())?;
    let host = url.host_str().ok_or_else(invalid_response)?;
    output::hint(&format!("Opening the sign-in page for {host}…"))?;
    show_code(
        &step.verification_uri,
        step.verification_uri_complete.expose(),
        step.user_code.expose(),
    )?;
    open_browser(step.verification_uri_complete.expose().clone());
    tokio::select! {
        result = timeout_at(deadline, poll(http, sign_in, &step)) =>
            result.map_err(|_| not_confirmed())?,
        _ = ctrl_c() => Err(Failure::local(CLI_CANCELLED, "Confirmation cancelled.")),
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Step {
    id: Uuid,
    user_code: Secret<String>,
    verification_uri: String,
    verification_uri_complete: Secret<String>,
    interval: u64,
    expires_in: u64,
}

async fn poll(http: &Http, sign_in: &CliSignIn, step: &Step) -> Result<()> {
    let url = api_url(&sign_in.bases, &format!("{STEPS_PATH}/{}", step.id))?;
    let interval = Duration::from_secs(step.interval);
    loop {
        sleep(interval).await;
        let response = http
            .client
            .get(url.clone())
            .bearer_auth(sign_in.access_token.expose())
            .send()
            .await;
        let Ok(response) = response else { continue };
        let status = response.status();
        if status.is_server_error() {
            continue;
        }
        let Ok(bytes) = response.bytes().await else {
            continue;
        };
        let body = serde_json::from_slice(&bytes).map_err(|_| invalid_response())?;
        let answer = decode_body(
            status,
            body,
            &[sign_in.access_token.expose(), step.user_code.expose()],
        )?;
        match answer["state"].as_str() {
            Some("waiting") => {}
            Some("confirmed") => return Ok(()),
            Some("declined" | "lapsed") => return Err(not_confirmed()),
            _ => return Err(invalid_response()),
        }
    }
}

fn not_confirmed() -> Failure {
    Failure::local(
        "cli.not_confirmed",
        "Not confirmed in the browser, so nothing was done.",
    )
}
