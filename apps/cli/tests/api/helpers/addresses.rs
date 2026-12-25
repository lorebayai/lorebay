use std::fmt::Display;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

pub fn api(path: &str) -> String {
    format!("/v1{path}")
}

pub fn agents_path(namespace: &str) -> String {
    api(&format!("/namespaces/{namespace}/agents"))
}

pub fn space_path(space: impl Display) -> String {
    api(&format!("/namespaces/team/spaces/{space}"))
}

pub fn task_key(number: impl Display) -> String {
    format!("T-{number}")
}

pub fn knowledge_key(number: impl Display) -> String {
    format!("K-{number}")
}

pub fn request_key(number: impl Display) -> String {
    format!("R-{number}")
}

pub fn file_key(number: impl Display) -> String {
    format!("F-{number}")
}

pub fn oauth(path: &str) -> String {
    let base = if path.split('?').next() == Some("/authorize") {
        ""
    } else {
        "/api"
    };
    format!("{base}/oauth{path}")
}

pub fn mcp_path_for(id: &str) -> String {
    format!("/mcp/team/{id}")
}

pub fn token_tenant_id(token: &str) -> String {
    let payload = token.split('.').nth(1).unwrap();
    let bytes = URL_SAFE_NO_PAD.decode(payload).unwrap();
    let claims: Value = serde_json::from_slice(&bytes).unwrap();
    claims["tenant_id"].as_str().unwrap().to_owned()
}
