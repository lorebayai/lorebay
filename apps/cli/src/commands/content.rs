use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::args::{ContentOptions, KnowledgeApprovalChanges, KnowledgeChanges};
use crate::constants::CLI_USAGE;
use crate::error::{Failure, Result};

pub(super) fn read(options: ContentOptions) -> Result<(Option<String>, Option<String>)> {
    let Some(path) = options.content_file else {
        return Ok((options.content, None));
    };
    let text = read_source(&path)?;
    let hash = digest(&text);
    Ok((Some(text), Some(hash)))
}

pub(super) fn approval_edit(changes: KnowledgeApprovalChanges) -> Result<(Value, Option<String>)> {
    let KnowledgeApprovalChanges {
        mut fields,
        body_file,
    } = changes;
    fields.content.content_file = fields.content.content_file.or(body_file);
    let (mut fields, digest) = knowledge_fields(fields)?;
    if fields.get("name").and_then(Value::as_str) == Some("") {
        fields.insert("name".into(), Value::Null);
    }
    let body = if fields.is_empty() {
        json!({})
    } else {
        json!({"edit": fields})
    };
    Ok((body, digest))
}

pub(super) fn knowledge_fields(
    changes: KnowledgeChanges,
) -> Result<(serde_json::Map<String, Value>, Option<String>)> {
    let (text, digest) = read(changes.content)?;
    let fields = [
        ("path", changes.path),
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ]
    .into_iter()
    .filter_map(|(field, value)| Some((field.into(), json!(value?))))
    .collect();
    Ok((fields, digest))
}

pub(super) fn read_json_object(
    path: &Path,
    invalid_message: &str,
) -> Result<(serde_json::Map<String, Value>, Option<String>)> {
    let raw = read_source(path)?;
    let body = serde_json::from_str::<serde_json::Map<String, Value>>(&raw)
        .map_err(|_| Failure::local(CLI_USAGE, invalid_message))?;
    let hash = (path == Path::new("-")).then(|| digest(&raw));
    Ok((body, hash))
}

fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn read_private(text: Option<String>, body_file: Option<PathBuf>) -> Result<String> {
    if let Some(path) = body_file {
        return read_source(&path);
    }
    text.ok_or_else(|| Failure::local(CLI_USAGE, "Supply --text or --body-file."))
}

pub(super) fn read_source(path: &Path) -> Result<String> {
    let result = if path == Path::new("-") {
        let mut content = String::new();
        io::stdin().read_to_string(&mut content).map(|_| content)
    } else {
        fs::read_to_string(path)
    };
    result.map_err(|error| {
        Failure::local(CLI_USAGE, format!("Could not read UTF-8 content: {error}"))
    })
}
