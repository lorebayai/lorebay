use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Local};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::signal::ctrl_c;
use tokio::time::sleep;
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing::{Space, qualified_space, resolve_sign_in};
use crate::args::OutputMode;
use crate::constants::{CLI_CANCELLED, CLI_USAGE, CODE, NAMESPACES, NOT_FOUND_GENERIC};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, poll_interval};
use crate::links::{self, Given, Link};
use crate::output::{self, Outcome};
use crate::writes::WriteKey;

use super::agent_files::{file_error, stream_download};
use super::api_path;
use super::records::{Target, address_parts, canonical_address, link_space, read_short, target};

pub(super) async fn run(
    store: &Store,
    space: Option<&str>,
    destination: &Path,
    mode: OutputMode,
) -> Result<Outcome> {
    let parent = destination_parent(destination)?;
    tokio::select! {
        result = export(store, space, destination, parent, mode) => result,
        _ = ctrl_c() => Err(Failure::local(CLI_CANCELLED, "Export command cancelled.")),
    }
}

const GROUP: &str = "export";
const EXPORTS: &str = "exports";
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(2);

async fn export(
    store: &Store,
    space: Option<&str>,
    destination: &Path,
    parent: &Path,
    mode: OutputMode,
) -> Result<Outcome> {
    let (session, scope, query) = match space {
        Some(input) => {
            let space = resolve_space(store, input).await?;
            let query = scope_query("space", &space.slug);
            (space.session, json!({"space": space.slug}), query)
        }
        None => (
            resolve_sign_in(store, GROUP).await?,
            json!({"org": true}),
            scope_query("org", "true"),
        ),
    };
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, EXPORTS])?;
    let http = Http::for_session(&session)?;
    let record = read_or_start(&http, &session, &path, &query, &scope).await?;
    let id = record["id"].as_str().ok_or_else(invalid_response)?;
    let item = format!(
        "{path}/{}",
        Uuid::parse_str(id).map_err(|_| invalid_response())?
    );
    let ready = wait_until_ready(&http, &session, &item, record, mode).await?;
    let size = ready["size"].as_u64().ok_or_else(invalid_response)?;
    let saved = saved_sentence(destination, size, &ready)?;
    let response = http.content(&session, &format!("{item}/content")).await?;
    let temporary = stream_download(response, parent, Some(size)).await?;
    temporary.persist_noclobber(destination).map_err(|error| {
        if error.error.kind() == ErrorKind::AlreadyExists {
            already_exists(destination)
        } else {
            file_error(error.error)
        }
    })?;
    Ok(Outcome::sentence(ready, saved))
}

async fn resolve_space(store: &Store, input: &str) -> Result<Space> {
    if input.starts_with("localhost/") && qualified_space(input).is_ok() {
        return Space::resolve(store, input, GROUP).await;
    }
    let Given::Link { raw, url } = links::given(input)? else {
        return Space::resolve(store, input, GROUP).await;
    };
    let (api, link) = links::on_server(store, raw, &url, None)?;
    let (store, address) = match link {
        Link::Address(address) => (store.clone(), address),
        Link::Short(short) if short.kind == "s" => {
            let (store, link) = read_short(store, &short, "space", &api).await?;
            let address = canonical_address(&store, &link, &api)?;
            (store, address)
        }
        Link::Short(_) => return Err(Failure::not_found()),
    };
    let parts: Vec<_> = address.segments.iter().map(String::as_str).collect();
    let (namespace, slug, rest) = address_parts(&parts)?;
    if !matches!(target(rest)?, Target::Space) {
        return Err(Failure::not_found());
    }
    link_space(&store, namespace, slug, &api, GROUP).await
}

fn scope_query(key: &str, value: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair(key, value)
        .finish()
}

async fn read_or_start(
    http: &Http,
    session: &Session,
    path: &str,
    query: &str,
    scope: &Value,
) -> Result<Value> {
    match http
        .authorized(session, Method::GET, &format!("{path}?{query}"), None)
        .await
    {
        // A failed or voided export can never be saved, so the command starts another.
        Ok(record) if matches!(record["state"].as_str(), Some("failed" | "voided")) => {}
        Err(Failure::Server { body, .. }) if body[CODE] == NOT_FOUND_GENERIC => {}
        result => return result,
    }
    let write = WriteKey::builder()
        .sign_in(session.sign_in.id)
        .key(Uuid::now_v7())
        .build();
    http.authorized_write(session, (Method::POST, path), scope, &write)
        .await
}

async fn wait_until_ready(
    http: &Http,
    session: &Session,
    item: &str,
    mut record: Value,
    mode: OutputMode,
) -> Result<Value> {
    let mut previous = None;
    loop {
        match record["state"].as_str() {
            Some("ready") => return Ok(record),
            Some("running") => (),
            Some("voided") => {
                let sentence = if record["scope"] == "space" && record["space"].is_null() {
                    "This export was voided because its space was deleted.".to_owned()
                } else {
                    let name = record["name"].as_str().ok_or_else(invalid_response)?;
                    format!(
                        "Content was removed from {name} since this export was made. Run lorebay export again for a fresh one."
                    )
                };
                return Err(Failure::local("export.voided", sentence));
            }
            Some("failed") => {
                let name = record["name"].as_str().ok_or_else(invalid_response)?;
                return Err(Failure::local(
                    "export.failed",
                    format!(
                        "The export of {name} could not be made. Run lorebay export again to start a new one."
                    ),
                ));
            }
            _ => return Err(invalid_response()),
        }
        if matches!(mode, OutputMode::Human) {
            let progress = &record["progress"];
            let done = u128::from(progress["done"].as_u64().ok_or_else(invalid_response)?);
            let total = u128::from(progress["total"].as_u64().ok_or_else(invalid_response)?);
            let percent = (done * 100).checked_div(total).unwrap_or(0);
            if previous != Some(percent) {
                let name = record["name"].as_str().ok_or_else(invalid_response)?;
                output::hint(&format!("Exporting {name} · {percent}%…"))?;
                previous = Some(percent);
            }
        }
        let delay = poll_interval(&record, DEFAULT_POLL_INTERVAL);
        sleep(delay).await;
        record = http.authorized(session, Method::GET, item, None).await?;
    }
}

fn destination_parent(destination: &Path) -> Result<&Path> {
    match fs::symlink_metadata(destination) {
        Ok(_) => return Err(already_exists(destination)),
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => return Err(file_error(error)),
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if destination.file_name().is_none() || !parent.is_dir() {
        return Err(Failure::local(
            CLI_USAGE,
            "--to must name a file in an existing directory.",
        ));
    }
    Ok(parent)
}

fn already_exists(destination: &Path) -> Failure {
    Failure::local(
        CLI_USAGE,
        format!("{} already exists.", destination.display()),
    )
}

fn saved_sentence(destination: &Path, size: u64, ready: &Value) -> Result<String> {
    let file = destination
        .file_name()
        .ok_or_else(invalid_response)?
        .to_string_lossy();
    let (amount, unit) = match size {
        1_000_000.. => (size / 1_000_000, "MB"),
        1_000.. => (size / 1_000, "KB"),
        _ => (size, "B"),
    };
    let expires = ready["expires_at"].as_str().ok_or_else(invalid_response)?;
    let expires = DateTime::parse_from_rfc3339(expires)
        .map_err(|_| invalid_response())?
        .with_timezone(&Local);
    Ok(format!(
        "Saved {file} · {amount} {unit} · ready until {}",
        expires.format("%b %-d")
    ))
}
