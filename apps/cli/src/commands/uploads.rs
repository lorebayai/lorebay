use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use typed_builder::TypedBuilder;

use crate::constants::CLI_USAGE;
use crate::error::{Failure, Result};

/// Files up to 1 MiB go inline as base64; larger files are refused until CLI part upload ships.
pub(super) const INLINE_LIMIT: u64 = 1_048_576;
const DIGEST_CHUNK: usize = 64 * 1024;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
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
    Ok(LocalFile::builder()
        .name(name)
        .size(size)
        .digest(digest)
        .build())
}

pub(super) fn file_request(path: &Path, info: &LocalFile) -> Result<Value> {
    if info.size > INLINE_LIMIT {
        return Err(Failure::local(
            CLI_USAGE,
            "Files larger than 1 MiB are not supported from the CLI yet; attach them in the web app or via the API.",
        ));
    }
    let bytes = fs::read(path)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
    if bytes.len() as u64 != info.size {
        return Err(Failure::local(
            CLI_USAGE,
            "The file changed while it was being read.",
        ));
    }
    Ok(json!({
        "name": info.name,
        "content": BASE64_STANDARD.encode(bytes),
        "encoding": "base64",
    }))
}
