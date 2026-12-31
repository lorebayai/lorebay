use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::{signal::ctrl_c, time::sleep};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::OutputMode;
use crate::constants::{CLI_CANCELLED, FILE_GROUP, VALIDATION_FAILED};
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::Outcome;
use crate::writes::{WriteKey, bound_elsewhere};

pub(super) async fn run(
    store: &Store,
    input: Option<&str>,
    reason: String,
    confirm: (OutputMode, bool),
) -> Result<Outcome> {
    tokio::select! {
        result = trim(store, input, reason, confirm) => result,
        _ = ctrl_c() => Err(Failure::local(CLI_CANCELLED, "Trim command cancelled.")),
    }
}

// The trim command's progress-read cadence is part of its client contract.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

async fn trim(
    store: &Store,
    input: Option<&str>,
    reason: String,
    confirm: (OutputMode, bool),
) -> Result<Outcome> {
    let space = Space::required(store, input.or_else(|| store.agent_space()), FILE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    if store.agent.is_some() {
        let path = format!("{}?superseded=true", space.path(&["files", "versions"])?);
        let response = http
            .authorized(
                &space.session,
                Method::DELETE,
                &path,
                Some(&json!({"reason":reason})),
            )
            .await?;
        return Ok(Outcome::sentence(response, "Trim approval requested."));
    }
    let target = match WriteKey::saved_target(store, &space.session.sign_in).await? {
        Some(target) => target,
        None => match preview_target(&http, &space, &reason, confirm).await? {
            TrimTarget::Empty(outcome) => return Ok(outcome),
            TrimTarget::Ready(target) => target,
        },
    };
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let bound = write.bind_target(store, target.clone()).await?;
    if bound.id != target.id || bound.path != target.path {
        return Err(bound_elsewhere());
    }
    let result = async {
        let path = target.path.as_deref().ok_or_else(invalid_response)?;
        let name = target.label.as_deref().ok_or_else(invalid_response)?;
        let body = json!({"plan":target.id, "reason":reason, "confirm":true});
        let mut run = http
            .authorized_write(&space.session, (Method::DELETE, path), &body, &write)
            .await?;
        while run["state"] == "running" {
            sleep(POLL_INTERVAL).await;
            run = http
                .authorized_without_key(&space.session, Method::DELETE, path, Some(&body))
                .await?;
        }
        finish(run, name)
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

enum TrimTarget {
    Empty(Outcome),
    Ready(WriteTarget),
}

async fn preview_target(
    http: &Http,
    space: &Space,
    reason: &str,
    confirm: (OutputMode, bool),
) -> Result<TrimTarget> {
    let detail = http
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    let space_id = detail["id"].as_str().ok_or_else(invalid_response)?;
    let name = detail["name"].as_str().ok_or_else(invalid_response)?;
    let pinned = super::knowledge_health::space_by_ids(http, space, space_id).await?;
    let path = format!("{}?superseded=true", pinned.path(&["files", "versions"])?);
    let body = json!({"reason":reason});
    let preview = match http
        .authorized_without_key(&space.session, Method::DELETE, &path, Some(&body))
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"][0]["plan"].is_string() =>
        {
            body["preview"][0].clone()
        }
        Err(error) => return Err(error),
        Ok(_) => return Err(invalid_response()),
    };
    let versions = preview["versions"].as_u64().ok_or_else(invalid_response)?;
    if versions == 0 {
        return Ok(TrimTarget::Empty(Outcome::sentence(
            preview,
            format!(
                "Nothing to trim in {name}: a check, a result or a pin holds every older version."
            ),
        )));
    }
    let line = plan_line(&preview, name, versions)?;
    super::space_members::confirm_list(
        json!([line]),
        confirm,
        "",
        ("Trim older versions in", name),
    )?;
    let plan = preview["plan"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    Ok(TrimTarget::Ready(
        WriteTarget::builder()
            .id(plan)
            .path(Some(path))
            .label(Some(name.to_owned()))
            .build(),
    ))
}

fn finish(run: Value, name: &str) -> Result<Outcome> {
    let deleted = older_versions(
        run["versions_deleted"]
            .as_u64()
            .ok_or_else(invalid_response)?,
    );
    let bytes = size(run["bytes_deleted"].as_u64().ok_or_else(invalid_response)?);
    if run["state"] == "stopped" {
        let detail = format!(
            "The trim of {name} stopped after deleting {deleted}, freeing {bytes}. Run it again to go on."
        );
        return Err(Failure::server(
            json!({"code":run["stop_code"], "detail":detail, "exit_code":1, "trim":run}),
        ));
    }
    if run["state"] != "done" {
        return Err(invalid_response());
    }
    let kept = run["versions_kept"].as_u64().ok_or_else(invalid_response)?;
    let mut line = format!("Deleted {deleted} in {name}, freeing {bytes}.");
    if kept > 0 {
        line.push_str(&format!(
            " Kept {} that a check, a result or a pin holds since.",
            count(kept)
        ));
    }
    Ok(Outcome::sentence(run, line))
}

fn older_versions(value: u64) -> String {
    format!(
        "{} older version{}",
        count(value),
        if value == 1 { "" } else { "s" }
    )
}

fn count(value: u64) -> String {
    let digits = value.to_string();
    digits
        .chars()
        .enumerate()
        .fold(String::new(), |mut shown, (at, digit)| {
            if at != 0 && (digits.len() - at).is_multiple_of(3) {
                shown.push(',');
            }
            shown.push(digit);
            shown
        })
}

fn size(bytes: u64) -> String {
    let (unit, divisor) = match bytes {
        1_000_000_000.. => ("GB", 1_000_000_000),
        1_000_000.. => ("MB", 1_000_000),
        1_000.. => ("KB", 1_000),
        _ => return format!("{bytes} B"),
    };
    format!("{:.1} {unit}", bytes as f64 / divisor as f64)
}

fn plan_line(preview: &Value, name: &str, versions: u64) -> Result<String> {
    let bytes = size(preview["bytes"].as_u64().ok_or_else(invalid_response)?);
    let mut line = format!(
        "Trimming deletes {} in {name}, freeing {bytes}, each leaving its tombstone with your reason.",
        older_versions(versions)
    );
    if preview["more"] == true {
        line.push_str(" More remain for a later trim.");
    }
    Ok(line)
}
