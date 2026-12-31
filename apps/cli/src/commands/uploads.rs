use std::fs::File;
use std::io::Read;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use typed_builder::TypedBuilder;

use crate::args::OutputMode;
use crate::constants::CLI_USAGE;
use crate::error::{Failure, Result};

/// Maximum inline upload size (1 MiB). TODO(#706): add CLI multipart upload for larger files.
pub(super) const INLINE_LIMIT: u64 = 1_048_576;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct InlineUpload {
    pub digest: String,
    pub body: Value,
}

/// Reads at most `INLINE_LIMIT` bytes once, hashing and encoding the same bytes.
pub(super) fn read_inline_upload(path: &Path) -> Result<InlineUpload> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Failure::local(CLI_USAGE, "The file path must end in a valid file name."))?
        .to_owned();
    let file = File::open(path)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not open file: {error}")))?;
    let mut bytes = Vec::new();
    file.take(INLINE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Failure::local(CLI_USAGE, format!("Could not read file: {error}")))?;
    if bytes.len() as u64 > INLINE_LIMIT {
        return Err(Failure::local(
            CLI_USAGE,
            "Files larger than 1 MiB are not supported from the CLI yet; attach them via the streamed API.",
        ));
    }
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let body = json!({
        "name": name,
        "content": BASE64_STANDARD.encode(&bytes),
        "encoding": "base64",
    });
    Ok(InlineUpload::builder().digest(digest).body(body).build())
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
