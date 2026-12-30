use std::collections::{BTreeMap, HashSet};
use std::env::temp_dir;
use std::fs::{create_dir_all, remove_dir_all};
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use lorebay_auth::Config as IdentityConfig;
use lorebay_types::{Released, Secret, Surface};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::openapi::{core_surfaces, documents};
use crate::release_gates::CORE_RELEASES;
use crate::{Server, ServerConfig};

const HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Builds default server state on a temporary SQLite database and returns its
/// registered MCP tool definitions and assembled OpenAPI documents as JSON.
#[doc(hidden)]
pub async fn dump_reference() -> Result<Value> {
    let dir = temp_dir().join(format!("lorebay-reference-{}", Uuid::now_v7()));
    create_dir_all(&dir).context("could not create reference temp directory")?;
    let result = collect(&dir).await;
    let _ = remove_dir_all(&dir);
    result
}

async fn collect(dir: &Path) -> Result<Value> {
    let db = dir.join("reference.sqlite");
    let config = ServerConfig::builder()
        .identity(
            IdentityConfig::builder()
                .hash_key(Some(Secret::from(HASH_KEY.to_owned())))
                .build(),
        )
        .database_url(Some(Secret::from(format!(
            "sqlite:{}?mode=rwc",
            db.display()
        ))))
        .data_directory(dir)
        .build();
    let captured = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&captured);
    let _router = Server::builder(config)
        .initialize(move |state| {
            let tools = state.described_tools();
            let (default_full, default_public) = state.openapi_default()?;
            let mut guard = slot.lock().unwrap_or_else(|error| error.into_inner());
            *guard = Some((tools, default_full, default_public));
            Ok(())
        })
        .build()
        .await?;
    let (tools, default_full, default_public) = captured
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
        .context("missing captured server state")?;
    Ok(json!({
        "mcp_tools": tools,
        "openapi": openapi_bundle(default_full, default_public)?,
    }))
}

fn openapi_bundle(default_full: Value, default_public: Value) -> Result<Value> {
    let all_surfaces: HashSet<Surface> =
        CORE_RELEASES.iter().map(|(surface, _)| *surface).collect();
    let all_released = Released::builder().surfaces(all_surfaces).build();
    let all_docs = documents(&all_released, &[], None, true);
    let all_full = serde_json::to_value(&all_docs.full)?;
    let all_public = serde_json::to_value(&all_docs.public)?;
    let prerequisites = route_prerequisites(&all_full);
    Ok(json!({
        "default_full": default_full,
        "default_public": default_public,
        "all_full": all_full,
        "all_public": all_public,
        "prerequisites": prerequisites,
    }))
}

fn route_prerequisites(document: &Value) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(paths) = document.get("paths").and_then(Value::as_object) else {
        return out;
    };
    for (path, item) in paths {
        let Some(methods) = item.as_object() else {
            continue;
        };
        for method in methods.keys() {
            let lower = method.to_ascii_lowercase();
            let mut needs: Vec<String> = core_surfaces(path, &lower)
                .iter()
                .map(|surface| (*surface).to_owned())
                .collect();
            if path == "/v1/namespaces/{namespace}/join" && lower == "post" {
                needs.push("AccountJoinPrompt".to_owned());
            }
            out.insert(format!("{} {path}", method.to_ascii_uppercase()), needs);
        }
    }
    out
}
