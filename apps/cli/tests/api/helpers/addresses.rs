use std::fmt::Display;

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

pub fn mcp_path() -> String {
    "/mcp/team".to_owned()
}
