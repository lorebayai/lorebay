use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use lorebay_types::{sha256_hex, shown_characters};
use reqwest::header::CONTENT_DISPOSITION;
use reqwest::{Method, Response};
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use url::form_urlencoded;

use crate::addressing::Space;
use crate::agent_shell;
use crate::args::{
    AgentFileCommand, FileLinkOptions, FileSearchOptions, FileUploadOptions, LinkAudience,
    OutputMode, Page,
};
use crate::constants::{
    AMBIGUOUS_RECORD, CLI_CONNECTION, CLI_USAGE, FILE_GROUP, FILE_SEARCH_SURFACE,
};
use crate::credentials::{Credential, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Field, Fields, Outcome};
use crate::writes::WriteKey;
use uuid::Uuid;

use super::person_remove::and_list;
use super::records::{self, RecordKind};
use super::search::Lines;
use super::tasks::task_named;
use super::uploads::{
    TaskUploadSpec, UploadKind, UploadedTaskFile, check_upload_path, prepare_upload,
    removed_strings, start_and_upload_task_file,
};
use super::{
    Listing, display_day, display_field, display_time, display_value, page_outcome, person_name,
    read_page,
};
use super::{next_page, unsupported};

pub(super) async fn run(
    command: AgentFileCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    match command {
        AgentFileCommand::Compare {
            space,
            file,
            from,
            to,
        } => compare(store, (space.as_deref(), &file), (from, to)).await,
        AgentFileCommand::Download {
            space,
            file,
            version,
            to,
            replace,
        } => download_named(store, (space.as_deref(), &file), version, (&to, replace)).await,
        AgentFileCommand::List { space, task, page } => {
            list(store, space.as_deref(), task, page).await
        }
        AgentFileCommand::Search {
            words,
            space,
            options,
        } => search(store, space.as_deref(), &words.join(" "), options).await,
        AgentFileCommand::Show { space, file } => show_named(store, space.as_deref(), &file).await,
        AgentFileCommand::Storage { space } => storage(store, space.as_deref()).await,
        other => run_write(other, store, mode).await,
    }
}

async fn run_write(command: AgentFileCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        AgentFileCommand::Delete {
            space,
            file,
            version,
            superseded,
            reason,
            yes,
            confirmation,
        } => {
            delete_or_trim(
                store,
                (space, file, version),
                (superseded, reason),
                (mode, yes, confirmation),
            )
            .await
        }
        AgentFileCommand::Link {
            space,
            task,
            url,
            options,
        } => link_file(store, (space.as_deref(), &task), url, options, mode).await,
        AgentFileCommand::Remove { space, file, yes } => {
            remove_command(store, space.as_deref(), &file, (yes, mode)).await
        }
        AgentFileCommand::Report { space, file } => {
            report_link(store, space.as_deref(), &file, "report").await
        }
        AgentFileCommand::Restore {
            space,
            file,
            version,
        } => restore_named(store, (space.as_deref(), &file), version).await,
        AgentFileCommand::Upload {
            space,
            task,
            path,
            options,
        } => upload_file(store, (space.as_deref(), &task), &path, options, mode).await,
        AgentFileCommand::WithdrawReport { space, file } => {
            report_link(store, space.as_deref(), &file, "withdraw-report").await
        }
        _ => Err(invalid_response()),
    }
}

async fn delete_or_trim(
    store: &Store,
    (space, file, version): (Option<String>, Option<String>, Option<i64>),
    (superseded, reason): (bool, String),
    (mode, yes, confirmation): (OutputMode, bool, Option<String>),
) -> Result<Outcome> {
    if superseded {
        if confirmation.is_some() {
            return Err(Failure::local(
                CLI_USAGE,
                "--confirmation applies only when deleting a single file version.",
            ));
        }
        return super::file_trim::run(store, space.as_deref(), reason, (mode, yes)).await;
    }
    let file = file.ok_or_else(invalid_response)?;
    let target = (space.as_deref(), file.as_str());
    delete(store, target, (version, reason), (mode, yes, confirmation)).await
}

async fn download_named(
    store: &Store,
    (space, file): (Option<&str>, &str),
    version: Option<i64>,
    target: (&Path, bool),
) -> Result<Outcome> {
    let (space, file, link_version) = locate(store, space, file).await?;
    let version = records::merge_version(link_version, version)?;
    download(&space, &file, version, target).await
}

async fn show_named(store: &Store, space: Option<&str>, file: &str) -> Result<Outcome> {
    let (space, file, version) = locate(store, space, file).await?;
    read(&space, &file, version).await
}

async fn restore_named(
    store: &Store,
    (space, file): (Option<&str>, &str),
    version: Option<i64>,
) -> Result<Outcome> {
    let (space, file, link_version) = locate(store, space, file).await?;
    let version = required_version(link_version, version)?;
    restore(&space, &space.session.store, &file, version).await
}

fn required_version(link: Option<i64>, flag: Option<i64>) -> Result<i64> {
    records::merge_version(link, flag)?
        .ok_or_else(|| Failure::local(CLI_USAGE, "Pass --version <N>, or a file link with ?v=<N>."))
}

async fn compare(
    store: &Store,
    (space, file): (Option<&str>, &str),
    (from, to): (i64, i64),
) -> Result<Outcome> {
    let (space, file, _) = locate(store, space, file).await?;
    compare_versions(&space, &file, (from, to)).await
}

pub(super) async fn compare_versions(
    space: &Space,
    file: &str,
    (from, to): (i64, i64),
) -> Result<Outcome> {
    if let Credential::Agent(agent) = &space.session.sign_in.credential {
        return agent_shell::refuse_person_only(&space.session.store, agent, "file compare", None)
            .await;
    }
    let path = space.path(&[FILES, file, "compare"])?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &format!("{path}?from={from}&to={to}"),
            None,
        )
        .await?;
    let mut fields = vec![
        Field::SingleLine("File", display_field(&body, "name")),
        Field::SingleLine("From", comparison_side(&body["from"])),
        Field::SingleLine("To", comparison_side(&body["to"])),
    ];
    if let Some(difference) = body["difference"].as_str() {
        fields.push(Field::Multiline("Difference", difference.to_owned()));
    }
    if let Some(line) = comparison_unavailable(&body) {
        fields.push(Field::SingleLine("Comparison", line));
    }
    Ok(Outcome::new(body, Fields::builder().values(fields).build()))
}

fn comparison_side(side: &Value) -> String {
    if let Some(tombstone) = side["tombstone"].as_str() {
        return tombstone.to_owned();
    }
    let author = &side["author"]["name"];
    let mut line = format!("v{} · {}", side["number"], display_value(author));
    if let Some(restored) = side["restored_from"].as_str() {
        line.push_str(&format!(" · {restored}"));
    }
    if let Some(count) = side["hidden_runs"].as_u64().filter(|count| *count > 0) {
        line.push_str(&format!(" · {count} hidden text runs"));
    }
    line
}

fn comparison_unavailable(body: &Value) -> Option<String> {
    let line = match body["unavailable"].as_str()? {
        "too_large" => format!(
            "A version exceeds the comparison limit of {} bytes.",
            display_field(body, "largest"),
        ),
        "not_text" => "This file has no text comparison.".to_owned(),
        _ => return None,
    };
    let from = body["from"]["download"].as_str()?;
    let to = body["to"]["download"].as_str()?;
    Some(format!("{line} Downloads · {from} · {to}"))
}

async fn report_link(
    store: &Store,
    supplied_space: Option<&str>,
    file: &str,
    route: &str,
) -> Result<Outcome> {
    if supplied_space.is_none() {
        records::reject_short_file_version(store, file, route)?;
    }
    let (space, file, link_version) = locate(store, supplied_space, file).await?;
    if let Some(version) = link_version {
        return Err(Failure::local(
            CLI_USAGE,
            format!(
                "This link names version {version}; file {route} is for the whole link. Pass the file key or ID, or a link without ?v=."
            ),
        ));
    }
    if let Credential::Agent(agent) = &space.session.sign_in.credential {
        return agent_shell::refuse_person_only(store, agent, &format!("file {route}"), None).await;
    }
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let result = async {
        let path = report_target(&http, &space, store, &write, (&file, route)).await?;
        let body = http
            .authorized_write(&space.session, (Method::POST, &path), &json!({}), &write)
            .await?;
        Ok(file_output(body))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

async fn report_target(
    http: &Http,
    space: &Space,
    store: &Store,
    write: &WriteKey,
    (file, route): (&str, &str),
) -> Result<String> {
    if let Some(target) = write.target(store).await? {
        return target.path.ok_or_else(invalid_response);
    }
    let lookup = space.path(&[FILES, file])?;
    let current = http
        .authorized(&space.session, Method::GET, &lookup, None)
        .await?;
    if current["tombstone"].is_string() {
        return space.path(&[FILES, file, route]);
    }
    let ns = space
        .session
        .sign_in
        .namespace_id()
        .ok_or_else(invalid_response)?;
    let space_id = required_text(&current["space"], "id")?;
    let id = required_text(&current, "id")?;
    let path = format!("/v1/namespaces/{ns}/spaces/{space_id}/files/{id}/{route}");
    let target = WriteTarget::builder()
        .id(Uuid::parse_str(id).map_err(|_| invalid_response())?)
        .path(Some(path.clone()))
        .build();
    write
        .bind_target(store, target)
        .await?
        .path
        .ok_or_else(invalid_response)
}

pub(super) fn format_link_reports(reports: &Value) -> Option<String> {
    let items = reports.as_array()?;
    if items.is_empty() {
        return None;
    }
    let names: Vec<String> = items
        .iter()
        .map(|report| person_name(&report["name"], report["former"] == true))
        .collect();
    let mut dates = Vec::new();
    for report in items {
        let day = display_day(&report["reported_at"]);
        if !day.is_empty() && !dates.contains(&day) {
            dates.push(day);
        }
    }
    let when = dates.join(", ");
    let line = if names.len() == 1 {
        format!("{} can't open this · {when}", names[0])
    } else {
        format!("{} can't open this · reported {when}", and_list(&names))
    };
    Some(line)
}

async fn restore(space: &Space, store: &Store, file: &str, version: i64) -> Result<Outcome> {
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let result = async {
        let path = if matches!(&space.session.sign_in.credential, Credential::Agent(_)) {
            space.path(&[FILES, file, "restore"])?
        } else {
            restore_target(&http, space, store, &write, (file, version))
                .await?
                .path
                .ok_or_else(invalid_response)?
        };
        let body = http
            .authorized_write(
                &space.session,
                (Method::POST, &path),
                &json!({"version": version}),
                &write,
            )
            .await?;
        let fields = vec![
            Field::SingleLine("Version", format!("v{}", display_field(&body, "version"))),
            Field::SingleLine("Restored", display_field(&body, "restored_from")),
        ];
        Ok(Outcome::new(body, Fields::builder().values(fields).build()))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

async fn restore_target(
    http: &Http,
    space: &Space,
    store: &Store,
    write: &WriteKey,
    (file, version): (&str, i64),
) -> Result<WriteTarget> {
    if let Some(target) = write.target(store).await? {
        return Ok(target);
    }
    let ns = space
        .session
        .sign_in
        .namespace_id()
        .ok_or_else(invalid_response)?;
    let lookup = space.path(&[FILES, file])?;
    let latest = http
        .authorized(&space.session, Method::GET, &lookup, None)
        .await?;
    let current = if latest["tombstone"].is_string() {
        http.authorized(
            &space.session,
            Method::GET,
            &format!("{lookup}?v={version}"),
            None,
        )
        .await?
    } else {
        latest
    };
    if let Some(tombstone) = current["tombstone"].as_str() {
        return Err(Failure::server(json!({
            "code": "file.version_deleted", "status": 409, "exit_code": 1, "detail": tombstone,
            "tombstone_code": current["tombstone_code"], "tombstone_values": current["tombstone_values"],
        })));
    }
    let space_id = required_text(&current["space"], "id")?;
    let id = required_text(&current, "id")?;
    let path = format!("/v1/namespaces/{ns}/spaces/{space_id}/files/{id}/restore");
    let target = WriteTarget::builder()
        .id(Uuid::parse_str(id).map_err(|_| invalid_response())?)
        .path(Some(path))
        .build();
    write.bind_target(store, target).await
}

async fn search(
    store: &Store,
    space: Option<&str>,
    words: &str,
    options: FileSearchOptions,
) -> Result<Outcome> {
    let space = Space::required(store, space.or_else(|| store.agent_space()), FILE_GROUP).await?;
    if !space.session.sign_in.lists(FILE_SEARCH_SURFACE) {
        return Err(unsupported(&["file search".to_owned()]));
    }
    let mut query = form_urlencoded::Serializer::new(String::new());
    query
        .append_pair("q", words)
        .append_pair("sort", &options.sort);
    let limit = options.limit.map(|limit| limit.to_string());
    let filters = [
        ("task", options.task.as_deref()),
        ("name", options.name.as_deref()),
        ("limit", limit.as_deref()),
    ];
    for (name, value) in filters
        .into_iter()
        .chain([("cursor", options.page.after.as_deref())])
    {
        if let Some(value) = value {
            query.append_pair(name, value);
        }
    }
    let path = format!("{}?{}", space.path(&[FILES])?, query.finish());
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    let groups = body["items"].as_array().ok_or_else(invalid_response)?;
    let counts = body["matches"].as_array().ok_or_else(invalid_response)?;
    let mut outcome = Outcome::list(groups.clone(), Lines(search_lines(groups, counts)));
    if let Some(cursor) = body["next_cursor"].as_str() {
        let group = groups.first().ok_or_else(invalid_response)?;
        let command = search_continuation(&space, group, &options)?;
        // Leading whitespace keeps a search word from being parsed as an option.
        let quoted = if words.starts_with('-') {
            output::shell_word(&format!(" {words}"))
        } else {
            output::shell_word(words)
        };
        outcome.next = Some(next_page(&format!("{command} {quoted}"), cursor));
    }
    outcome.delivery = output::extract_delivery(&body);
    Ok(outcome)
}

fn search_continuation(
    space: &Space,
    group: &Value,
    options: &FileSearchOptions,
) -> Result<String> {
    let file = group["files"]
        .as_array()
        .and_then(|files| files.first())
        .ok_or_else(invalid_response)?;
    let namespace = space
        .session
        .sign_in
        .namespace_id()
        .ok_or_else(invalid_response)?;
    let space_id = required_text(&file["space"], "id")?;
    let mut command = format!(
        "file search --space {} --sort {}",
        output::shell_word(&format!("{namespace}/{space_id}")),
        output::shell_word(&options.sort)
    );
    if let Some(limit) = options.limit {
        command.push_str(&format!(" --limit {limit}"));
    }
    Ok(command)
}

fn search_lines(groups: &[Value], counts: &[Value]) -> Vec<String> {
    if groups.is_empty() {
        return vec!["No matching files.".to_owned()];
    }
    let counts = counts
        .iter()
        .map(|row| {
            format!(
                "{} · {}",
                display_value(&row["key"]),
                display_value(&row["count"])
            )
        })
        .collect::<Vec<_>>()
        .join("  ");
    let mut lines = vec![format!("Tasks with matches: {counts}")];
    for group in groups {
        lines.push(format!(
            "{} {}",
            display_value(&group["task"]["key"]),
            display_value(&group["task"]["title"])
        ));
        lines.extend(
            group["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(search_line),
        );
    }
    lines
}

fn search_line(row: &Value) -> String {
    let matched = &row["match"];
    let place = match matched["place"].as_str() {
        Some("description") => matched["by"].as_str().map_or_else(
            || "in the description".to_owned(),
            |name| format!("in {name}'s description"),
        ),
        Some("text") => "in the file text".to_owned(),
        Some("rendition") => "in the attached text".to_owned(),
        Some("link_title") => "in the link title".to_owned(),
        Some("link") => "in the link details".to_owned(),
        Some("key") => "in the file key".to_owned(),
        Some("task") => "in the task or goal".to_owned(),
        Some("agent") => "in the agent details".to_owned(),
        Some("names") => "in the names".to_owned(),
        _ => "in the file name".to_owned(),
    };
    let version = matched["version"]
        .as_u64()
        .map_or_else(String::new, |version| format!(" v{version}"));
    let cut = matched["searched_bytes"]
        .as_u64()
        .map_or_else(String::new, |bytes| {
            let (amount, unit) = if bytes.is_multiple_of(1_000_000) {
                (bytes / 1_000_000, "MB")
            } else if bytes.is_multiple_of(1_000) {
                (bytes / 1_000, "KB")
            } else {
                (bytes, "B")
            };
            format!(" · searched the first {amount} {unit}")
        });
    let reports = if row["link"].is_object() {
        format_link_reports(&row["link"]["reports"])
            .map_or_else(String::new, |line| format!(" ({line})"))
    } else {
        String::new()
    };
    format!(
        "  {} {}{version} · {place}: {}{cut}{reports}",
        display_value(&row["key"]),
        display_value(&row["title"]),
        display_value(&matched["snippet"])
    )
}

async fn remove_command(
    store: &Store,
    space: Option<&str>,
    file: &str,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let (space, file, link_version) = locate(store, space, file).await?;
    if let Some(version) = link_version {
        return Err(Failure::local(
            CLI_USAGE,
            format!(
                "This link names version {version}; file remove deletes the whole file, not one version. Pass the file key or ID, or a link without ?v=."
            ),
        ));
    }
    if let Credential::Agent(agent) = &space.session.sign_in.credential {
        return agent_shell::refuse_person_only(&space.session.store, agent, "file remove", None)
            .await;
    }
    remove(&space, &space.session.store, &file, (yes, mode)).await
}

async fn remove(
    space: &Space,
    store: &Store,
    file: &str,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let result = async {
        let target = resolve_remove_target(&http, space, store, &write, file).await?;
        let path = target.path.as_deref().ok_or_else(invalid_response)?;
        if !yes {
            let label = target.label.as_deref().unwrap_or(file);
            confirm_remove(&http, space, path, label, mode).await?;
        }
        let body = http
            .authorized_write(
                &space.session,
                (Method::DELETE, path),
                &json!({"confirm": true}),
                &write,
            )
            .await?;
        let line = format!(
            "{} · {}",
            display_value(&body["name"]),
            display_value(&body["tombstone"])
        );
        Ok(Outcome::new(
            body,
            Fields::builder()
                .values(vec![Field::SingleLine("Removed", line)])
                .build(),
        ))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

async fn resolve_remove_target(
    http: &Http,
    space: &Space,
    store: &Store,
    write: &WriteKey,
    file: &str,
) -> Result<WriteTarget> {
    if let Some(target) = write.target(store).await? {
        return Ok(target);
    }
    let lookup_path = space.path(&[FILES, file])?;
    let current = http
        .authorized(&space.session, Method::GET, &lookup_path, None)
        .await?;
    let (namespace_id, space_id, file_id, label) = if let (Some(space_id), Some(file_id)) =
        (current["space"]["id"].as_str(), current["id"].as_str())
    {
        let ns = space
            .session
            .sign_in
            .namespace_id()
            .ok_or_else(invalid_response)?;
        let label = format!(
            "{} {}",
            display_value(&current["key"]),
            display_value(&current["name"])
        );
        (
            ns.to_owned(),
            space_id.to_owned(),
            file_id.to_owned(),
            label,
        )
    } else {
        resolve_erased_remove_target(http, space, &lookup_path).await?
    };
    let uuid = Uuid::parse_str(&file_id).map_err(|_| invalid_response())?;
    let path = format!("/v1/namespaces/{namespace_id}/spaces/{space_id}/files/{file_id}");
    write
        .bind_target(
            store,
            WriteTarget::builder()
                .id(uuid)
                .path(Some(path))
                .label(Some(label))
                .build(),
        )
        .await
}

async fn resolve_erased_remove_target(
    http: &Http,
    space: &Space,
    lookup_path: &str,
) -> Result<(String, String, String, String)> {
    // An erased tombstone omits space/id on GET; resolve IDs via the authorized preview.
    let preview_err = http
        .authorized_without_key(
            &space.session,
            Method::DELETE,
            lookup_path,
            Some(&json!({"confirm": false})),
        )
        .await
        .err()
        .ok_or_else(invalid_response)?;
    let Some(item) = remove_preview_file(&preview_err) else {
        return Err(preview_err);
    };
    let ns = item["namespace_id"]
        .as_str()
        .or_else(|| space.session.sign_in.namespace_id())
        .ok_or_else(invalid_response)?
        .to_owned();
    let space_id = item["space_id"]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    let file_id = item["id"].as_str().ok_or_else(invalid_response)?.to_owned();
    let label = format!(
        "{} {}",
        display_value(&item["key"]),
        display_value(&item["name"])
    );
    Ok((ns, space_id, file_id, label))
}

async fn confirm_remove(
    http: &Http,
    space: &Space,
    path: &str,
    label: &str,
    mode: OutputMode,
) -> Result<()> {
    let preview_err = http
        .authorized_without_key(
            &space.session,
            Method::DELETE,
            path,
            Some(&json!({"confirm": false})),
        )
        .await
        .err()
        .ok_or_else(invalid_response)?;
    let Some(preview) = confirm_required_preview(&preview_err) else {
        return Err(preview_err);
    };
    if matches!(mode, OutputMode::Json) {
        return Err(preview_err);
    }
    let prompt = format_remove_label(&preview, label);
    output::confirm("Remove", &prompt).map_err(|error| {
        if error.exit_code() == 2 {
            Failure::local(
                CLI_USAGE,
                "Pass --yes to remove this file without a prompt.",
            )
        } else {
            error
        }
    })
}

fn confirm_required_preview(error: &Failure) -> Option<Vec<Value>> {
    let body = error.body();
    if body["status"] != 422 {
        return None;
    }
    let needs_confirm = body["errors"]
        .as_array()?
        .iter()
        .any(|field| field["field"] == "confirm" && field["code"] == "required");
    if !needs_confirm {
        return None;
    }
    let items = body["preview"].as_array()?;
    let has_file = items.iter().any(|item| item["kind"] == "file");
    (has_file && !items.is_empty()).then(|| items.clone())
}

fn remove_preview_file(error: &Failure) -> Option<Value> {
    confirm_required_preview(error)?
        .into_iter()
        .find(|item| item["kind"] == "file")
}

fn format_remove_label(preview: &[Value], fallback: &str) -> String {
    let file = preview.iter().find(|item| item["kind"] == "file");
    let finding = preview.iter().find(|item| item["kind"] == "finding");
    let base = file.map_or_else(
        || fallback.to_owned(),
        |item| {
            format!(
                "{} {}",
                display_value(&item["key"]),
                display_value(&item["name"])
            )
        },
    );
    match finding {
        Some(item) => format!(
            "{base} (finding on {} · {})",
            display_value(&item["goal_key"]),
            display_value(&item["check_key"])
        ),
        None => base,
    }
}

async fn locate(
    store: &Store,
    supplied: Option<&str>,
    file: &str,
) -> Result<(Space, String, Option<i64>)> {
    let named = records::named(store, supplied, file, RecordKind::File).await?;
    let store = &named.store;
    let (space, item) = match (named.space.as_deref(), named.item.split_once('/')) {
        (Some(space), Some((task, _))) if records::canonical_key(task, 'T').is_some() => {
            (Space::resolve(store, space, FILE_GROUP).await?, named.item)
        }
        _ => Space::item(store, named.space.as_deref(), &named.item, FILE_GROUP).await?,
    };
    let item = match item.split_once('/') {
        Some((task, name)) => {
            let task = records::canonical_key(task, 'T').ok_or_else(Failure::not_found)?;
            if name.is_empty() || name.contains('\0') {
                return Err(Failure::not_found());
            }
            exact_file_id_on_task(&space, &task, name).await?
        }
        None => item,
    };
    Ok((space, item, named.revision))
}

async fn download(
    space: &Space,
    file: &str,
    version: Option<i64>,
    (to, replace): (&Path, bool),
) -> Result<Outcome> {
    if !to.is_dir() {
        return Err(Failure::local(
            CLI_USAGE,
            "--to must name an existing directory.",
        ));
    }
    let mut path = space.path(&[FILES, file, "content"])?;
    if let Some(number) = version {
        path.push_str(&format!("?v={number}"));
    }
    let response = Http::for_session(&space.session)?
        .content(&space.session, &path)
        .await?;
    let filename = response
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|header| header.to_str().ok())
        .and_then(download_name)
        .ok_or_else(invalid_download)?;
    save(response, to, &filename, replace).await?;
    Ok(Outcome::completion("File downloaded."))
}

async fn upload_file(
    store: &Store,
    (space, task): (Option<&str>, &str),
    path: &Path,
    options: FileUploadOptions,
    mode: OutputMode,
) -> Result<Outcome> {
    check_upload_path(path)?;
    let (space, task) = task_named(store, space, task).await?;
    space
        .session
        .sign_in
        .ensure_limits(&space.session.store)
        .await?;
    let inline_limit = space.session.sign_in.limits().inline_upload;
    let prepared = prepare_upload(path, inline_limit)?;
    let spec = TaskUploadSpec::builder()
        .description(options.description)
        .role(options.role)
        .text(options.text)
        .kind(UploadKind::TaskFile)
        .build();
    let (start_key, uploaded) =
        start_and_upload_task_file((&space, &task), (&prepared, path), spec, mode).await?;
    start_key.finish(&space.session.store, 0).await?;
    Ok(upload_output(&task, uploaded))
}

fn upload_output(task: &str, uploaded: UploadedTaskFile) -> Outcome {
    let body = uploaded.file;
    let name = display_field(&body, "name");
    let version = display_field(&body, "version");
    let role = display_field(&body, "role");
    let added_by = body["added_by"]["name"].as_str().map(|_| {
        let adder = &body["added_by"];
        format!(
            " · by {}",
            person_name(&adder["name"], adder["former"] == true)
        )
    });
    let saved = format!(
        "{task}/{name} v{version} · {role}{}",
        added_by.as_deref().unwrap_or_default()
    );
    let mut values = vec![Field::SingleLine("Saved", saved)];
    for item in body["missing"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        values.push(Field::SingleLine("Missing", item.to_owned()));
    }
    if let Some(short) = body["short_link"].as_str() {
        values.push(Field::SingleLine("Link", short.to_owned()));
    }
    let removed = if uploaded.start_removed.is_empty() {
        removed_strings(&body["removed"])
    } else {
        uploaded.start_removed
    };
    for line in removed {
        values.push(Field::SingleLine("Removed", line));
    }
    Outcome::new(body, Fields::builder().values(values).build())
}

async fn link_file(
    store: &Store,
    (space, task): (Option<&str>, &str),
    url: String,
    options: FileLinkOptions,
    mode: OutputMode,
) -> Result<Outcome> {
    if !options.person.is_empty() && options.audience != Some(LinkAudience::People) {
        return Err(Failure::local(
            CLI_USAGE,
            "--person requires --audience people.",
        ));
    }
    if let Some(copy_path) = &options.copy {
        check_upload_path(copy_path)?;
    }
    let (space, task) = task_named(store, space, task).await?;
    let mut request = link_request_body(url, &options);
    if let (Some(copy_path), Some(taken_at)) = (&options.copy, options.taken_at) {
        space
            .session
            .sign_in
            .ensure_limits(&space.session.store)
            .await?;
        let inline_limit = space.session.sign_in.limits().inline_upload;
        let prepared = prepare_upload(copy_path, inline_limit)?;
        let spec = TaskUploadSpec::builder().kind(UploadKind::Capture).build();
        let (copy_key, uploaded) =
            start_and_upload_task_file((&space, &task), (&prepared, copy_path), spec, mode).await?;
        let result = match required_text(&uploaded.file, "id") {
            Ok(copy_id) => {
                request["capture"] = json!({ "file_id": copy_id, "taken_at": taken_at });
                send_link(&space, &task, &request).await
            }
            Err(error) => Err(error),
        };
        copy_key
            .finish(
                &space.session.store,
                result.as_ref().err().map_or(0, Failure::exit_code),
            )
            .await?;
        return result;
    }
    send_link(&space, &task, &request).await
}

async fn send_link(space: &Space, task: &str, request: &Value) -> Result<Outcome> {
    let serialized = serde_json::to_string(request).map_err(|_| invalid_response())?;
    let digest = sha256_hex(&serialized);
    let path = space.path(&["tasks", task, "link"])?;
    let body = Http::for_session(&space.session)?
        .authorized_input(
            &space.session,
            (Method::POST, &path),
            Some(request),
            Some(&digest),
        )
        .await?;
    Ok(link_answer_output(task, body))
}

fn link_request_body(url: String, options: &FileLinkOptions) -> Value {
    let mut request = json!({ "address": url });
    for (field, value) in [
        ("source", options.source.as_deref()),
        ("source_kind", options.source_kind.as_deref()),
        ("title", options.title.as_deref()),
        ("summary", options.summary.as_deref()),
        ("version", options.version.as_deref()),
        ("status", options.status.as_deref()),
        ("status_at", options.status_at.as_deref()),
    ] {
        if let Some(value) = value {
            request[field] = json!(value);
        }
    }
    if let Some(role) = options.role {
        request["role"] = json!(role.as_str());
    }
    if let Some(audience) = options.audience {
        request["audience"] = match audience {
            LinkAudience::People => json!({ "kind": "people", "people": options.person }),
            other => json!({ "kind": other.as_str() }),
        };
    }
    request
}

fn link_answer_output(task: &str, body: Value) -> Outcome {
    let link = &body["link"];
    let mut values = vec![Field::SingleLine("Key", display_field(&body, "key"))];
    insert_short_link(&body, &mut values);
    if let Some(title) = link["title"].as_str() {
        values.push(Field::SingleLine("Title", title.to_owned()));
    }
    if let Some(summary) = body["summary"].as_str() {
        values.push(Field::SingleLine("Summary", summary.to_owned()));
    }
    push_link_metadata(link, &mut values);
    values.push(Field::SingleLine(
        "Agent name",
        display_field(&body, "agent_name"),
    ));
    values.push(Field::SingleLine("Task", task.to_owned()));
    let omitted: Vec<_> = body["omitted"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !omitted.is_empty() {
        values.push(Field::SingleLine("Omitted", omitted.join(", ")));
    }
    if let Some(prompt) = body["version_prompt"].as_str() {
        values.push(Field::SingleLine("Next", prompt.to_owned()));
    }
    for line in removed_strings(&body["removed"]) {
        values.push(Field::SingleLine("Removed", line));
    }
    Outcome::new(body, Fields::builder().values(values).build())
}

async fn list(
    store: &Store,
    input: Option<&str>,
    task: Option<String>,
    page: Page,
) -> Result<Outcome> {
    let (space, task) = match task {
        Some(task) => {
            let named = records::named(store, input, &task, RecordKind::Task).await?;
            let (space, task) = Space::item(
                &named.store,
                named.space.as_deref(),
                &named.item,
                FILE_GROUP,
            )
            .await?;
            (space, Some(task))
        }
        None => (Space::required(store, input, FILE_GROUP).await?, None),
    };
    let mut command = format!("file list --space {}", space.argument());
    let mut query = Vec::new();
    if let Some(task) = task {
        command.push_str(&format!(" --task {}", output::shell_word(&task)));
        query.push(("task", task));
    }
    let mut listing = Listing::builder()
        .path(space.path(&[FILES])?)
        .command(command)
        .columns(vec![
            "Key",
            "Name",
            "Kind",
            "Task",
            "Version",
            "State",
            "Short link",
        ])
        .fields(vec![
            "key",
            "name",
            "kind",
            "task",
            "version",
            "state",
            "short_link",
        ])
        .display_field(listed_field as fn(&Value, &str) -> String)
        .query(query)
        .build();
    let mut body = read_page(&space.session, &page, &listing).await?;
    // The server pages groups, each with its files; a list line is one file.
    let groups = body["items"].as_array().ok_or_else(invalid_response)?;
    let files: Vec<_> = groups.iter().flat_map(files_with_heading).collect();
    if files.iter().any(|file| attached_owner(file).is_some()) {
        listing.columns.push("Attached to");
        listing.fields.push("attached_to");
    }
    body["items"] = Value::Array(files);
    page_outcome(&listing, &body)
}

fn files_with_heading(group: &Value) -> impl Iterator<Item = Value> {
    group["files"].as_array().into_iter().flatten().map(|file| {
        let mut file = file.clone();
        for heading in ["task", "goal", "check", "entry"] {
            if !group[heading].is_null() {
                file[heading] = group[heading].clone();
            }
        }
        file
    })
}

/// The check, entry or waiting change a person attached a file to, as one line.
fn attached_owner(item: &Value) -> Option<String> {
    let under = |first: &Value, second: &Value| {
        format!("{} · {}", display_value(first), display_value(second))
    };
    if item["check"].is_object() {
        return Some(under(&item["goal"]["key"], &item["check"]["key"]));
    }
    if !item["entry"].is_object() {
        return None;
    }
    let line = under(&item["entry"]["key"], &item["entry"]["path"]);
    Some(match item["proposal"]["request_key"].as_str() {
        Some(request) => format!("{line} (proposal {})", output::safe(request)),
        None => line,
    })
}

fn listed_field(item: &Value, field: &str) -> String {
    if field == "task" {
        return display_value(&item["task"]["key"]);
    }
    if field == "attached_to" {
        return attached_owner(item).unwrap_or_default();
    }
    if field == "name"
        && item["link"].is_object()
        && let Some(reports) = format_link_reports(&item["link"]["reports"])
    {
        return format!("{} ({reports})", display_field(item, field));
    }
    display_field(item, field)
}

async fn storage(store: &Store, input: Option<&str>) -> Result<Outcome> {
    let space = Space::required(store, input, FILE_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[FILES, "storage"])?,
            None,
        )
        .await?;
    Ok(storage_output(body))
}

fn storage_output(body: Value) -> Outcome {
    let mut values: Vec<_> = STORAGE_FIELDS
        .into_iter()
        .map(|(label, field)| Field::SingleLine(label, display_field(&body, field)))
        .collect();
    if let Some(limits) = body["limits"]
        .as_array()
        .filter(|limits| !limits.is_empty())
    {
        let limits = limits
            .iter()
            .map(|limit| {
                output::safe(&format!(
                    "{} · {} of {} · set by {}",
                    display_field(limit, "kind"),
                    display_field(limit, "used"),
                    display_field(limit, "included"),
                    display_field(limit, "set_by")
                ))
            })
            .collect::<Vec<_>>()
            .join("\n");
        values.push(Field::Multiline("Limits", limits));
    }
    Outcome::new(body, Fields::builder().values(values).build())
}

pub(super) async fn read(space: &Space, file: &str, version: Option<i64>) -> Result<Outcome> {
    let mut path = space.path(&[FILES, file])?;
    if let Some(number) = version {
        path.push_str(&format!("?v={number}"));
    }
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    Ok(file_output(body))
}

pub(super) async fn file_id_on_task(space: &Space, task: &str, name: &str) -> Result<String> {
    let page = files_named_on_task(space, task, name).await?;
    task_file_groups(&page, task)
        .find_map(|group| group["files"][0]["id"].as_str().map(str::to_owned))
        .ok_or_else(Failure::not_found)
}

/// Matches a file's name and a link's title or address, and refuses to pick among several.
pub(super) async fn only_file_id_on_task(space: &Space, task: &str, name: &str) -> Result<String> {
    let page = files_named_on_task(space, task, name).await?;
    let files: Vec<_> = task_file_groups(&page, task)
        .flat_map(|group| group["files"].as_array().into_iter().flatten())
        .collect();
    match files.as_slice() {
        [] => Err(Failure::not_found()),
        [only] => Ok(required_text(only, "id")?.to_owned()),
        several => {
            let choices: Vec<_> = several
                .iter()
                .filter_map(|file| file["key"].as_str().or_else(|| file["id"].as_str()))
                .map(output::safe)
                .collect();
            let detail = format!(
                "Several files on {task} are named {}; name one: {}.",
                output::safe(name),
                choices.join(", ")
            );
            Err(Failure::local(CLI_USAGE, detail))
        }
    }
}

pub(super) async fn exact_file_id_on_task(space: &Space, task: &str, name: &str) -> Result<String> {
    let page = files_named_on_task(space, task, name).await?;
    let mut files = task_file_groups(&page, task)
        .flat_map(|group| group["files"].as_array().into_iter().flatten())
        .filter(|file| file["kind"] != "link");
    let file = files.next().ok_or_else(Failure::not_found)?;
    if files.next().is_some() {
        return Err(Failure::local(CLI_USAGE, AMBIGUOUS_RECORD));
    }
    file["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(invalid_response)
}

async fn files_named_on_task(space: &Space, task: &str, name: &str) -> Result<Value> {
    let filter = form_urlencoded::Serializer::new(String::new())
        .append_pair("name", &format!("{task}/{name}"))
        .finish();
    let path = format!("{}?{filter}", space.path(&[FILES])?);
    Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await
}

fn task_file_groups<'a>(page: &'a Value, task: &'a str) -> impl Iterator<Item = &'a Value> {
    page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |group| group["task"]["key"] == task)
}

pub(super) async fn stream_download(
    mut response: Response,
    directory: &Path,
    expected: Option<u64>,
) -> Result<NamedTempFile> {
    let expected = expected.or_else(|| response.content_length());
    let mut temporary = NamedTempFile::new_in(directory).map_err(file_error)?;
    let mut length = 0;
    let url = response.url().clone();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|error| Failure::connection(error.with_url(url.clone())))?
    {
        temporary.write_all(&bytes).map_err(file_error)?;
        length += bytes.len() as u64;
    }
    if expected.is_some_and(|expected| length != expected) {
        return Err(invalid_download());
    }
    temporary.flush().map_err(file_error)?;
    Ok(temporary)
}

pub(super) fn file_error(error: io::Error) -> Failure {
    Failure::local(CLI_USAGE, format!("Could not save the download: {error}"))
}

const FILES: &str = "files";

const STORAGE_FIELDS: [(&str, &str); 5] = [
    ("Space ID", "space_id"),
    ("Current versions", "current"),
    ("Older versions", "older"),
    ("Evidence copies", "evidence"),
    ("Total", "total"),
];

const FILE_FIELDS: [(&str, &str); 10] = [
    ("Key", "key"),
    ("Name", "name"),
    ("Title", "title"),
    ("Kind", "kind"),
    ("Summary", "summary"),
    ("Size", "size"),
    ("Agent name", "agent_name"),
    ("Version", "version"),
    ("State", "state"),
    ("Hash", "hash"),
];

const LINK_FIELDS: [(&str, &str); 4] = [
    ("Key", "key"),
    ("Name", "name"),
    ("Title", "title"),
    ("Kind", "kind"),
];

fn file_output(body: Value) -> Outcome {
    if body["link"].is_object() {
        return link_output(body);
    }
    if body["tombstone"].is_string() {
        return tombstone_output(body);
    }
    let mut values: Vec<_> = FILE_FIELDS
        .into_iter()
        .map(
            |(label, field)| match (field, body["added_by"]["name"].as_str()) {
                ("agent_name", Some(_)) => {
                    let adder = &body["added_by"];
                    let name = person_name(&adder["name"], adder["former"] == true);
                    Field::SingleLine("Added by", name)
                }
                _ => Field::SingleLine(label, display_field(&body, field)),
            },
        )
        .collect();
    insert_short_link(&body, &mut values);
    if body["attached_to"].is_object() {
        let attached = &body["attached_to"];
        let line = format!(
            "{} by {} · {}",
            attached_owner(attached).unwrap_or_default(),
            person_name(
                &attached["attached_by"]["name"],
                attached["attached_by"]["former"] == true
            ),
            display_time(&attached["attached_at"])
        );
        values.push(Field::SingleLine("Attached to", line));
    } else {
        values.push(Field::SingleLine(
            "Task",
            display_value(&body["task"]["key"]),
        ));
    }
    values.push(Field::SingleLine(
        "Created at",
        display_time(&body["created_at"]),
    ));
    values.push(Field::SingleLine(
        "Completed at",
        display_time(&body["completed_at"]),
    ));
    if body["scanned"] == Value::Bool(false) {
        values.push(Field::SingleLine("Scan", "Not scanned for secrets".into()));
    }
    push_file_versions(&body, &mut values);
    if let Some(line) = body["restored_from"].as_str() {
        values.push(Field::SingleLine("Restored", line.to_owned()));
    }
    push_file_text(&body, &mut values);
    Outcome::new(body, Fields::builder().values(values).build())
}

fn tombstone_output(body: Value) -> Outcome {
    let mut values = Vec::new();
    if body["id"].is_string() {
        values.push(Field::SingleLine("ID", display_field(&body, "id")));
    }
    values.extend([
        Field::SingleLine("Version", display_field(&body, "number")),
        Field::SingleLine("Tombstone", display_field(&body, "tombstone")),
    ]);
    Outcome::new(body, Fields::builder().values(values).build())
}

fn push_file_text(body: &Value, values: &mut Vec<Field>) {
    if let Some(count) = body["hidden_runs"].as_u64().filter(|count| *count > 0) {
        values.push(Field::SingleLine(
            "Hidden text",
            format!("{count} left out"),
        ));
    }
    if let Some(cut) = body["text_cut"].as_str() {
        values.push(Field::SingleLine("Text preview", cut.to_owned()));
    }
    values.push(Field::Multiline("Text", display_field(body, "text")));
}

fn insert_short_link(body: &Value, values: &mut Vec<Field>) {
    if let Some(short) = body["short_link"].as_str() {
        values.insert(1, Field::SingleLine("Short link", short.to_owned()));
    }
}

fn push_file_versions(body: &Value, values: &mut Vec<Field>) {
    if let Some(versions) = body["versions"].as_array() {
        let versions = versions
            .iter()
            .map(|version| {
                if let Some(tombstone) = version["tombstone"].as_str() {
                    return tombstone.to_owned();
                }
                let status = version["state"].as_str().unwrap_or_default();
                let scan = if version["scanned"] == Value::Bool(false) {
                    " · Not scanned for secrets"
                } else {
                    ""
                };
                let restored = version["restored_from"]
                    .as_str()
                    .map_or_else(String::new, |line| format!(" · {line}"));
                format!("v{} · {status}{scan}{restored}", version["number"])
            })
            .collect::<Vec<_>>()
            .join("\n");
        values.push(Field::Multiline("Versions", versions));
    }
}

fn link_output(body: Value) -> Outcome {
    let link = &body["link"];
    let mut values: Vec<_> = LINK_FIELDS
        .into_iter()
        .map(|(label, field)| Field::SingleLine(label, display_field(&body, field)))
        .collect();
    insert_short_link(&body, &mut values);
    if let Some(state) = body["state"].as_str() {
        values.push(Field::SingleLine("State", state.to_owned()));
    }
    if let Some(summary) = body["summary"].as_str() {
        values.push(Field::SingleLine("Summary", summary.to_owned()));
    }
    if let Some(reports) = format_link_reports(&link["reports"]) {
        values.push(Field::SingleLine("Reports", reports));
    }
    push_link_metadata(link, &mut values);
    values.push(Field::SingleLine(
        "Agent name",
        display_field(&body, "agent_name"),
    ));
    values.push(Field::SingleLine(
        "Task",
        display_value(&body["task"]["key"]),
    ));
    values.push(Field::SingleLine(
        "Created at",
        display_time(&body["created_at"]),
    ));
    values.push(Field::SingleLine(
        "Completed at",
        display_time(&body["completed_at"]),
    ));
    Outcome::new(body, Fields::builder().values(values).build())
}

fn push_link_metadata(link: &Value, values: &mut Vec<Field>) {
    values.push(Field::SingleLine(
        "Address",
        display_value(&link["address"]),
    ));
    for (label, field) in [
        ("Source", "source"),
        ("Source kind", "source_kind"),
        ("Role", "role"),
        ("Version", "version"),
        ("Status", "status"),
        ("Status at", "status_at"),
    ] {
        if let Some(raw) = link[field].as_str() {
            let value = if field == "status_at" {
                display_time(&link[field])
            } else {
                raw.to_owned()
            };
            values.push(Field::SingleLine(label, value));
        }
    }
    if link["audience"].is_object() {
        values.push(Field::SingleLine(
            "Audience",
            format_audience(&link["audience"]),
        ));
    }
    if link["capture"].is_object() {
        let taken_at = display_time(&link["capture"]["taken_at"]);
        let key = display_value(&link["capture"]["key"]);
        values.push(Field::SingleLine(
            "Copy",
            format!("as of {taken_at} · {key}"),
        ));
    }
    values.push(Field::SingleLine(
        "Recorded for",
        person_name(
            &link["recorded_for_name"],
            link["recorded_for_former"] == true,
        ),
    ));
}

fn format_audience(audience: &Value) -> String {
    let kind = audience["kind"].as_str().unwrap_or_default();
    if kind == "people" {
        let people = audience["people"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        return format!("people: {people}");
    }
    kind.to_owned()
}

async fn save(response: Response, directory: &Path, filename: &str, replace: bool) -> Result<()> {
    let destination = directory.join(filename);
    if replace {
        match fs::symlink_metadata(&destination) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(Failure::local(
                    CLI_USAGE,
                    "The destination must be a regular file.",
                ));
            }
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(file_error(error));
            }
            _ => {}
        }
    }
    let temporary = stream_download(response, directory, None).await?;
    let result = if replace {
        temporary.persist(&destination)
    } else {
        temporary.persist_noclobber(&destination)
    };
    result.map_err(|error| file_error(error.error))?;
    Ok(())
}

fn download_name(header: &str) -> Option<String> {
    let mut quoted = false;
    let mut escaped = false;
    let mut parameters = Vec::new();
    let mut start = 0;
    for (index, character) in header.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                parameters.push(&header[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if quoted || escaped {
        return None;
    }
    parameters.push(&header[start..]);
    let mut plain = None;
    let mut extended = None;
    for parameter in parameters.into_iter().skip(1) {
        let Some((name, value)) = parameter.trim().split_once('=') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("filename*") {
            extended = extended_name(value.trim()).and_then(safe_name);
        } else if name.trim().eq_ignore_ascii_case("filename") {
            plain = plain_name(value.trim()).and_then(safe_name);
        }
    }
    extended.or(plain)
}

fn extended_name(value: &str) -> Option<String> {
    let mut parts = value.splitn(3, '\'');
    if !parts.next()?.eq_ignore_ascii_case("utf-8") {
        return None;
    }
    parts.next()?;
    let mut bytes = parts.next()?.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        decoded.push(byte);
    }
    String::from_utf8(decoded).ok()
}

fn plain_name(value: &str) -> Option<String> {
    if !value.starts_with('"') {
        return Some(value.to_owned());
    }
    let mut name = String::new();
    let mut characters = value.strip_prefix('"')?.strip_suffix('"')?.chars();
    while let Some(character) = characters.next() {
        name.push(if character == '\\' {
            characters.next()?
        } else {
            character
        });
    }
    Some(name)
}

fn safe_name(value: String) -> Option<String> {
    let name = value.rsplit(['/', '\\']).next()?;
    if matches!(name, "" | "." | "..")
        || name.chars().any(char::is_control)
        || shown_characters(name.chars()) != name
    {
        return None;
    }
    Some(name.to_owned())
}

fn invalid_download() -> Failure {
    Failure::local(
        CLI_CONNECTION,
        "The server returned an invalid file download.",
    )
}

async fn delete(
    store: &Store,
    (space, file): (Option<&str>, &str),
    (version, reason): (Option<i64>, String),
    (mode, yes, confirmation): (OutputMode, bool, Option<String>),
) -> Result<Outcome> {
    let (space, file, linked) = locate(store, space, file).await?;
    let version = required_version(linked, version)?;
    let http = Http::for_session(&space.session)?;
    if store.agent.is_some() {
        let path = space.path(&[FILES, &file, "versions", &version.to_string()])?;
        let body = http
            .authorized(
                &space.session,
                Method::DELETE,
                &path,
                Some(&json!({"reason": reason})),
            )
            .await?;
        return Ok(file_output(body));
    }
    let view = super::space_members::PreviewRender {
        mode,
        agent_verb: "",
        render: render_file_deletion_preview,
    };
    let base_body = json!({"reason": reason});
    if let Some(body) = super::space_members::replay_saved_confirmation(
        &space.session,
        Method::DELETE,
        &base_body,
        view,
    )
    .await?
    {
        return Ok(file_output(body));
    }
    let label = file.clone();
    let (space, pinned_file) =
        super::pin_target(&http, &space, Some((&space.path(&[FILES, &file])?, "id"))).await?;
    let file = pinned_file.unwrap_or(file);
    let file_id = Uuid::parse_str(&file).map_err(|_| invalid_response())?;
    let path = space.path(&[FILES, &file, "versions", &version.to_string()])?;
    let target_label = format!("{label} v{version}");
    let body = super::space_members::confirmed_write(
        super::space_members::ConfirmTarget {
            session: &space.session,
            method: Method::DELETE,
            path: &path,
            id: file_id,
            base_body,
            confirmation,
        },
        super::space_members::ConfirmPrompt {
            action: "Delete",
            target: &target_label,
            yes,
            require_preview: true,
            view,
        },
    )
    .await?;
    Ok(file_output(body))
}

fn render_file_deletion_preview(preview: &Value, mode: OutputMode, agent_verb: &str) -> Result<()> {
    let formatted = deletion_preview_output(preview.clone(), mode);
    super::space_members::render_member_preview(&formatted, mode, agent_verb)
}

fn deletion_preview_output(preview: Value, mode: OutputMode) -> Value {
    if matches!(mode, OutputMode::Json) {
        return preview;
    }
    Value::Array(
        preview
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|item| {
                if !item.is_object() {
                    return vec![item.clone()];
                }
                format!(
                    "Version v{} · {} bytes · {}\nChecks: {}\nResults: {}\nPins: {}",
                    item["number"],
                    item["size"],
                    display_time(&item["created_at"]),
                    deletion_references(
                        item["checks"].as_array().map_or(&[][..], Vec::as_slice),
                        &["goal", "check"]
                    ),
                    deletion_references(
                        item["results"].as_array().map_or(&[][..], Vec::as_slice),
                        &["task", "version"]
                    ),
                    deletion_references(
                        item["pins"].as_array().map_or(&[][..], Vec::as_slice),
                        &["place"]
                    )
                )
                .lines()
                .map(|line| json!(line))
                .collect()
            })
            .collect(),
    )
}

fn deletion_references(items: &[Value], fields: &[&str]) -> String {
    if items.is_empty() {
        return "None".into();
    }
    items
        .iter()
        .map(|item| {
            fields
                .iter()
                .map(|field| {
                    if *field == "place" {
                        return format!("pin {}", item[*field]);
                    }
                    item[*field]
                        .as_str()
                        .map_or_else(|| item[*field].to_string(), str::to_owned)
                })
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .collect::<Vec<_>>()
        .join(", ")
}
