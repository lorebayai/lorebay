use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use lorebay_config::format_size;
use lorebay_types::Sha256;
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::addressing::Space;
use crate::args::{AgentFileRole, OutputMode};
use crate::cli_env::DEFAULT_PART_SIZE;
use crate::constants::CLI_USAGE;
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text, upload_api_path};
use crate::output;
use crate::writes::WriteKey;

/// Maximum inline upload size (1 MiB). TODO(#3082): upload larger files in parts.
pub(super) const INLINE_LIMIT: u64 = 1_048_576;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum UploadKind {
    Capture,
    TaskFile,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct InlineUpload {
    pub digest: String,
    pub body: Value,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PreparedUpload {
    pub name: String,
    pub size: u64,
    pub digest: String,
    #[builder(default = None)]
    pub inline_content: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TaskUploadSpec {
    #[builder(default = None)]
    pub description: Option<String>,
    #[builder(default = None)]
    pub role: Option<AgentFileRole>,
    #[builder(default = None)]
    pub text: Option<String>,
    pub kind: UploadKind,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct UploadedTaskFile {
    pub file: Value,
    #[builder(default = Vec::new())]
    pub start_removed: Vec<String>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ReadBound {
    AllowParts,
    InlineOnly,
}

/// Reads at most `INLINE_LIMIT` bytes once, hashing and encoding the same bytes.
pub(super) fn read_inline_upload(path: &Path) -> Result<InlineUpload> {
    let prepared = read_upload(path, INLINE_LIMIT, ReadBound::InlineOnly)?;
    let Some(content) = prepared.inline_content else {
        return Err(Failure::local(
            CLI_USAGE,
            "Files larger than 1 MiB are not supported from the CLI yet; attach them via the streamed API.",
        ));
    };
    let body = json!({
        "name": prepared.name,
        "content": content,
        "encoding": "base64",
    });
    Ok(InlineUpload::builder()
        .digest(prepared.digest)
        .body(body)
        .build())
}

/// The server's inline limit may be below this client's.
pub(super) fn inline_refusal(error: Failure, mode: OutputMode) -> Failure {
    let body = error.body();
    let too_large = body["status"] == 413
        || body["status"] == 422
            && body["errors"].as_array().is_some_and(|fields| {
                fields.iter().any(|field| {
                    matches!(field["field"].as_str(), Some("content" | "file.content"))
                        && field["code"] == "too_large"
                })
            });
    if matches!(mode, OutputMode::Json) || !too_large {
        return error;
    }
    Failure::local(
        CLI_USAGE,
        "The file exceeds this server's inline upload limit; attach it via the streamed API.",
    )
}

pub(super) fn prepare_upload(path: &Path, inline_limit: u64) -> Result<PreparedUpload> {
    read_upload(path, inline_limit, ReadBound::AllowParts)
}

fn read_upload(path: &Path, inline_limit: u64, bound: ReadBound) -> Result<PreparedUpload> {
    let name = file_name(path)?;
    let mut file = open_upload_file(path)?;
    let mut buffer = [0_u8; STREAM_CHUNK_BYTES];
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    let mut inline_bytes = Some(Vec::new());
    loop {
        let to_read = match bound {
            ReadBound::InlineOnly => {
                let remaining = inline_limit.saturating_add(1).saturating_sub(size);
                usize::try_from(remaining).map_or(buffer.len(), |cap| cap.min(buffer.len()))
            }
            ReadBound::AllowParts => buffer.len(),
        };
        if to_read == 0 {
            break;
        }
        let read = file
            .read(&mut buffer[..to_read])
            .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
        if read == 0 {
            break;
        }
        size = size
            .checked_add(read as u64)
            .ok_or_else(|| Failure::local(CLI_USAGE, "The file size exceeds supported bounds."))?;
        if size > inline_limit {
            inline_bytes = None;
            if bound == ReadBound::InlineOnly {
                break;
            }
        }
        let chunk = &buffer[..read];
        hasher.update(chunk);
        if let Some(bytes) = &mut inline_bytes {
            bytes.extend_from_slice(chunk);
        }
    }
    let digest = hasher.finish_hex();
    let inline_content = inline_bytes.map(|bytes| BASE64_STANDARD.encode(bytes));
    Ok(PreparedUpload::builder()
        .name(name)
        .size(size)
        .digest(digest)
        .inline_content(inline_content)
        .build())
}

pub(super) fn check_upload_path(path: &Path) -> Result<()> {
    file_name(path)?;
    open_upload_file(path)?;
    Ok(())
}

pub(super) async fn start_and_upload_task_file(
    (space, task): (&Space, &str),
    (prepared, path): (&PreparedUpload, &Path),
    spec: TaskUploadSpec,
    mode: OutputMode,
) -> Result<(WriteKey, UploadedTaskFile)> {
    let store = &space.session.store;
    let start_key = WriteKey::begin(store, &space.session.sign_in, Some(&prepared.digest)).await?;
    let result = drive_task_upload((space, task), (prepared, path), &spec, &start_key, mode).await;
    match result {
        Ok(uploaded) => Ok((start_key, uploaded)),
        Err(error) => {
            start_key.finish(store, error.exit_code()).await?;
            Err(error)
        }
    }
}

async fn drive_task_upload(
    (space, task): (&Space, &str),
    (prepared, path): (&PreparedUpload, &Path),
    spec: &TaskUploadSpec,
    start_key: &WriteKey,
    mode: OutputMode,
) -> Result<UploadedTaskFile> {
    if matches!(mode, OutputMode::Human) {
        output::hint(&format!(
            "Uploading {} · {}…",
            prepared.name,
            format_size(prepared.size)
        ))?;
    }
    let http = Http::for_session(&space.session)?;
    let start_path = space.path(&["tasks", task, "upload"])?;
    let request = start_request(prepared, spec);
    let start_answer = http
        .authorized_keyed(
            &space.session,
            (Method::POST, &start_path),
            Some(&request),
            start_key,
        )
        .await?;
    if start_answer.get("upload").and_then(Value::as_str).is_none() {
        return Ok(UploadedTaskFile::builder().file(start_answer).build());
    }
    upload_parts_and_report(space, &http, prepared, path, &start_answer).await
}

async fn upload_parts_and_report(
    space: &Space,
    http: &Http,
    prepared: &PreparedUpload,
    path: &Path,
    start_answer: &Value,
) -> Result<UploadedTaskFile> {
    let store_id = required_text(start_answer, "id")?;
    let upload_url = required_text(start_answer, "upload")?;
    let declared = start_answer["declared_size"]
        .as_u64()
        .filter(|&size| size == prepared.size)
        .ok_or_else(invalid_response)?;
    let received = start_answer["received"]
        .as_u64()
        .filter(|&bytes| bytes <= declared)
        .ok_or_else(invalid_response)?;
    let upload_path = upload_api_path(&space.session.sign_in.bases, upload_url)?;
    let separator = if upload_path.contains('?') { '&' } else { '?' };
    let part_size = space.session.sign_in.limits().part_size;
    send_parts(
        http,
        space,
        path,
        (&upload_path, separator),
        (received, declared, part_size),
    )
    .await?;
    let report_path = format!("{upload_path}{separator}sent={declared}");
    let report_digest = format!("{}:{store_id}", prepared.digest);
    let report_key = WriteKey::begin(
        &space.session.store,
        &space.session.sign_in,
        Some(&report_digest),
    )
    .await?;
    let report_result = http
        .authorized_keyed(
            &space.session,
            (Method::POST, &report_path),
            None,
            &report_key,
        )
        .await;
    report_key
        .finish(
            &space.session.store,
            report_result.as_ref().err().map_or(0, Failure::exit_code),
        )
        .await?;
    let file = report_result?;
    let start_removed = removed_strings(&start_answer["removed"]);
    Ok(UploadedTaskFile::builder()
        .file(file)
        .start_removed(start_removed)
        .build())
}

async fn send_parts(
    http: &Http,
    space: &Space,
    path: &Path,
    (upload_path, separator): (&str, char),
    (mut offset, declared, part_size): (u64, u64, u64),
) -> Result<()> {
    if offset >= declared {
        return Ok(());
    }
    let mut file = open_upload_file(path)?;
    let buf_len = usize::try_from(part_size).unwrap_or(DEFAULT_PART_SIZE as usize);
    let mut buffer = vec![0_u8; buf_len];
    while offset < declared {
        let chunk_len = usize::try_from((declared - offset).min(part_size)).map_err(|_| {
            Failure::local(
                CLI_USAGE,
                "The upload part size is too large for this platform.",
            )
        })?;
        read_part(&mut file, offset, &mut buffer[..chunk_len])?;
        let part_path = format!("{upload_path}{separator}offset={offset}");
        let progress = http
            .authorized_bytes(
                &space.session,
                (Method::POST, &part_path),
                &buffer[..chunk_len],
            )
            .await?;
        let next_received = progress["received"].as_u64().ok_or_else(invalid_response)?;
        if next_received <= offset || next_received > declared {
            return Err(invalid_response());
        }
        offset = next_received;
    }
    Ok(())
}

fn read_part(file: &mut File, offset: u64, target: &mut [u8]) -> Result<()> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
    file.read_exact(target).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            Failure::local(
                CLI_USAGE,
                "The file changed while uploading; run the command again.",
            )
        } else {
            Failure::local(CLI_USAGE, format!("Could not read file: {error}"))
        }
    })
}

fn start_request(prepared: &PreparedUpload, spec: &TaskUploadSpec) -> Value {
    let mut request = json!({ "name": prepared.name });
    if let Some(content) = &prepared.inline_content {
        request["content"] = json!(content);
        request["encoding"] = json!("base64");
    } else {
        request["size"] = json!(prepared.size);
    }
    if spec.kind == UploadKind::Capture {
        request["capture"] = json!(true);
    }
    if let Some(description) = &spec.description {
        request["description"] = json!(description);
    }
    if let Some(role) = spec.role {
        request["role"] = json!(role.as_str());
    }
    if let Some(text) = &spec.text {
        request["text"] = json!(text);
    }
    request
}

pub(super) fn removed_strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn file_name(path: &Path) -> Result<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Failure::local(CLI_USAGE, "The file path must end in a valid file name."))
        .map(str::to_owned)
}

fn open_upload_file(path: &Path) -> Result<File> {
    File::open(path)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not open file: {error}")))
}
