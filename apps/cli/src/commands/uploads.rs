use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::addressing::Space;
use crate::constants::CLI_USAGE;
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::writes::WriteKey;

/// Files up to 1 MiB go inline as base64; larger files use the upload route's parts.
pub(super) const INLINE_LIMIT: u64 = 1_048_576;
/// 8 MiB part size: a whole number of 64 KiB frames and at least 5 MiB.
const PART_SIZE: usize = 8 * 1024 * 1024;
const DIGEST_CHUNK: usize = 64 * 1024;

pub(super) struct LocalFile {
    pub name: String,
    pub size: u64,
    pub digest: String,
}

pub(super) fn inspect_file(path: &Path) -> Result<LocalFile> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Failure::local(CLI_USAGE, "The file path must end in a valid file name."))?
        .to_owned();
    let mut file = File::open(path)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not open file: {error}")))?;
    let size = file
        .metadata()
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file size: {error}")))?
        .len();
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; DIGEST_CHUNK];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(LocalFile { name, size, digest })
}

pub(super) fn file_request(path: &Path, info: &LocalFile) -> Result<Value> {
    if info.size <= INLINE_LIMIT {
        let bytes = fs::read(path)
            .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
        if bytes.len() as u64 != info.size {
            return Err(Failure::local(
                CLI_USAGE,
                "The file changed while it was being read.",
            ));
        }
        return Ok(json!({
            "name": info.name,
            "content": BASE64_STANDARD.encode(bytes),
            "encoding": "base64",
        }));
    }
    Ok(json!({
        "name": info.name,
        "size": info.size,
    }))
}

/// Streams remaining bytes of `path` to `store`'s upload URL from `received` and sends the report.
pub(super) async fn finish_store_upload(
    http: &Http,
    space: &Space,
    store: &Store,
    path: &Path,
    started: &Value,
) -> Result<Value> {
    let upload = started["upload"].as_str().ok_or_else(invalid_response)?;
    let store_id = started["id"].as_str().ok_or_else(invalid_response)?;
    let declared_size = started["declared_size"]
        .as_u64()
        .ok_or_else(invalid_response)?;
    let mut offset = started["received"].as_u64().ok_or_else(invalid_response)?;
    let mut file = File::open(path)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not open file: {error}")))?;
    if offset > 0 {
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| Failure::local(CLI_USAGE, format!("Could not seek file: {error}")))?;
    }
    let mut buffer = vec![0_u8; PART_SIZE];
    while offset < declared_size {
        let want = (declared_size - offset).min(PART_SIZE as u64) as usize;
        let read = read_exact_up_to(&mut file, &mut buffer[..want])?;
        if read == 0 {
            return Err(Failure::local(
                CLI_USAGE,
                "The file ended before its declared size.",
            ));
        }
        let url = append_query(upload, "offset", offset);
        let progress = http
            .authorized_raw_part(&space.session, &url, buffer[..read].to_vec())
            .await?;
        let received = progress["received"].as_u64().ok_or_else(invalid_response)?;
        if received <= offset {
            return Err(invalid_response());
        }
        if received != offset + read as u64 {
            file.seek(SeekFrom::Start(received)).map_err(|error| {
                Failure::local(CLI_USAGE, format!("Could not seek file: {error}"))
            })?;
        }
        offset = received;
    }
    let report_key = WriteKey::begin(store, &space.session.sign_in, Some(store_id)).await?;
    let report_url = append_query(upload, "sent", declared_size);
    let result = http
        .authorized_empty_write(&space.session, Method::POST, &report_url, &report_key)
        .await;
    report_key
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

fn read_exact_up_to(file: &mut File, buf: &mut [u8]) -> Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let read = file
            .read(&mut buf[total..])
            .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
        if read == 0 {
            break;
        }
        total += read;
    }
    Ok(total)
}

fn append_query(base: &str, key: &str, value: u64) -> String {
    let separator = if base.contains('?') { '&' } else { '?' };
    format!("{base}{separator}{key}={value}")
}
