use std::fmt::Display;

pub fn api(path: &str) -> String {
    format!("/api/v1{path}")
}

pub fn space_path(space: impl Display) -> String {
    api(&format!("/spaces/{space}"))
}

pub fn task_key(number: impl Display) -> String {
    format!("TK-{number}")
}

pub fn knowledge_key(number: impl Display) -> String {
    format!("KN-{number}")
}

pub fn request_key(number: impl Display) -> String {
    format!("RQ-{number}")
}

pub fn file_key(number: impl Display) -> String {
    format!("FL-{number}")
}

pub fn oauth(path: &str) -> String {
    format!("/oauth{path}")
}

pub fn mcp_path() -> String {
    "/mcp".to_owned()
}
