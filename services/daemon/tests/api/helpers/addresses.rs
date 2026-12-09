use std::fmt::Display;

pub const NAMESPACE: &str = "team";

pub fn api(path: &str) -> String {
    format!("/v1{path}")
}

pub fn namespace_path(path: &str) -> String {
    api(&format!("/namespaces/{NAMESPACE}{path}"))
}

pub fn agents_path() -> String {
    namespace_path("/agents")
}

pub fn agent_path(name: &str) -> String {
    namespace_path(&format!("/agents/{name}"))
}

pub fn namespace_space_path(space: impl Display) -> String {
    namespace_path(&format!("/spaces/{space}"))
}

// TODO(#349): Knowledge, agent and file records move under namespace_space_path.
pub fn space_path(space: impl Display) -> String {
    api(&format!("/spaces/{space}"))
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
    let base = if matches!(
        path.split('?').next(),
        Some("/authorize" | "/device/verify")
    ) {
        ""
    } else {
        "/api"
    };
    format!("{base}/oauth{path}")
}

pub fn mcp_path() -> String {
    "/mcp".to_owned()
}
