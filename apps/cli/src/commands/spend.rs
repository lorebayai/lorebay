use crate::args::SpendOptions;
use crate::constants::CLI_CREDENTIALS;
use crate::credentials::Session;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::writes::WriteKey;
use chrono::DateTime;
use reqwest::Method;
use serde_json::{Value, json};

pub(super) fn report(options: SpendOptions) -> Option<Value> {
    if options.spend_period.is_none()
        && options.spend_period_amount.is_none()
        && options.spend_unsplit.is_none()
        && options.spend_amount.is_none()
        && options.spend_unit.is_none()
        && options.spend_basis.is_none()
        && options.spend_as_of.is_none()
    {
        return None;
    }
    let mut report = json!({});
    if let Some(as_of) = options.spend_as_of {
        report["as_of"] = json!(as_of);
    }
    for (field, value) in [
        ("amount", options.spend_amount.map(|n| json!(n))),
        ("period", options.spend_period.map(|n| json!(n))),
        (
            "period_amount",
            options.spend_period_amount.map(|n| json!(n)),
        ),
        ("unsplit", options.spend_unsplit.map(|n| json!(n))),
        ("unit", options.spend_unit.map(Value::String)),
        ("basis", options.spend_basis.map(Value::String)),
    ] {
        if let Some(value) = value {
            report[field] = value;
        }
    }
    Some(report)
}

pub(super) async fn send(
    session: &Session,
    target: (Method, &str),
    mut request: Value,
    digest: Option<&str>,
) -> Result<Value> {
    let write = WriteKey::begin(&session.store, &session.sign_in, digest).await?;
    let report = if request.get("spend").is_some() {
        request.get_mut("spend").and_then(Value::as_object_mut)
    } else if request.get("amount").is_some() || request.get("period").is_some() {
        request.as_object_mut()
    } else {
        None
    };
    if let Some(report) = report
        && !report.contains_key("as_of")
    {
        let (seconds, nanos) = write
            .key
            .get_timestamp()
            .ok_or_else(|| {
                Failure::local(CLI_CREDENTIALS, "The pending write has no report time.")
            })?
            .to_unix();
        let at = i64::try_from(seconds)
            .ok()
            .and_then(|seconds| DateTime::from_timestamp(seconds, nanos))
            .ok_or_else(|| {
                Failure::local(
                    CLI_CREDENTIALS,
                    "The pending write has an invalid report time.",
                )
            })?;
        report.insert("as_of".into(), json!(at.to_rfc3339()));
    }
    let result = Http::new()?
        .authorized_keyed(session, target, Some(&request), &write)
        .await;
    write
        .finish(
            &session.store,
            result.as_ref().err().map_or(0, Failure::exit_code),
        )
        .await?;
    result
}
