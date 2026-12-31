use reqwest::Method;
use serde_json::{Value, json};
use url::Url;

use crate::addressing::resolve_sign_in;
use crate::args::Page;
use crate::commands::pages::{Listing, api_path, read_page};
use crate::constants::{
    CLI_USAGE, DEFAULT_DEVICE_NAME, DETAIL, NAMESPACES, NOT_FOUND_GENERIC, OUTCOME,
};
use crate::credentials::{Session, Store};
use crate::device::current_device_name;
use crate::error::{Failure, Result};
use crate::http::{self, Http, invalid_response};
use crate::links::authority;
use crate::output::Outcome;

pub(super) async fn current_device(store: &Store) -> Result<Outcome> {
    let Some(signed_out) = http::logout(store).await? else {
        return Ok(Outcome::completion("Signed out."));
    };
    let host = Url::parse(&signed_out.bases.web)
        .ok()
        .filter(Url::has_host)
        .map_or_else(|| "the server".to_owned(), |url| authority(&url));
    let device = signed_out
        .device
        .or_else(|| current_device_name(signed_out.device_name_max_chars));
    let device = device.as_deref().unwrap_or(DEFAULT_DEVICE_NAME);
    let mut detail = format!("Signed out of {host}. CLI sign-in {device} ended.");
    if let Some(slug) = signed_out.current {
        detail.push(' ');
        detail.push_str(&http::now_current(&slug));
    }
    Ok(Outcome::sentence(json!({(DETAIL): detail}), detail))
}

/// Ends every other CLI sign-in with this device name, leaving this device's saved state alone.
pub(crate) async fn other_device(store: &Store, device: &str) -> Result<Outcome> {
    if device.trim().is_empty() {
        return Err(Failure::local(CLI_USAGE, "Name the device to sign out."));
    }
    let session = resolve_sign_in(store, "logout").await?;
    let (namespace, slug) = (&session.sign_in.namespace, &session.sign_in.slug);
    let sign_ins = cli_sign_ins(&session, namespace).await?;
    let (current, others): (Vec<_>, Vec<_>) =
        sign_ins.iter().partition(|item| item["current"] == true);
    let matched: Vec<_> = others
        .iter()
        .filter(|item| item["device"] == device)
        .collect();
    if matched.is_empty() {
        if current.iter().any(|item| item["device"] == device) {
            return Err(Failure::local(
                CLI_USAGE,
                format!("This device is {device}. Run lorebay logout to sign it out."),
            ));
        }
        return Err(Failure::local(
            NOT_FOUND_GENERIC,
            no_match(device, slug, &others),
        ));
    }
    let http = Http::for_session(&session)?;
    let mut ended = Vec::new();
    for sign_in in matched {
        let id = sign_in["id"].as_str().ok_or_else(invalid_response)?;
        let path = api_path(&[NAMESPACES, namespace, "cli-sign-ins", id])?;
        // The ID is the input, so a rerun never sends one sign-in's pending key for another.
        let mut record = http
            .authorized_input(&session, (Method::DELETE, &path), None, Some(id))
            .await?;
        if let Some(record) = record.as_object_mut() {
            record.remove(OUTCOME);
        }
        ended.push(record);
    }
    let sentence = match ended.len() {
        1 => format!("CLI sign-in {device} ended in {slug}."),
        count => format!("{count} CLI sign-ins named {device} ended in {slug}."),
    };
    Ok(Outcome::sentence(
        json!({(OUTCOME): "done", "cli_sign_ins": ended}),
        sentence,
    ))
}

async fn cli_sign_ins(session: &Session, namespace: &str) -> Result<Vec<Value>> {
    let listing = Listing::builder()
        .path(api_path(&[NAMESPACES, namespace, "tokens"])?)
        .command(String::new())
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let mut page = Page { after: None };
    let mut sign_ins = Vec::new();
    loop {
        let body = read_page(session, &page, &listing).await?;
        let items = body["items"].as_array().ok_or_else(invalid_response)?;
        sign_ins.extend(
            items
                .iter()
                .filter(|item| item["kind"] == "cli_sign_in")
                .cloned(),
        );
        page.after = body["next_cursor"].as_str().map(str::to_owned);
        if page.after.is_none() {
            return Ok(sign_ins);
        }
    }
}

fn no_match(device: &str, namespace: &str, others: &[&Value]) -> String {
    let mut names = Vec::new();
    for name in others.iter().filter_map(|item| item["device"].as_str()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return format!("You have no other CLI sign-in in {namespace}.");
    }
    format!(
        "No other CLI sign-in named {device} in {namespace}. Yours there: {}.",
        names.join(", ")
    )
}
