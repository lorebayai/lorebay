use lorebay_messages::{Catalog, File};

pub const FILES: &[File] = &[
    File::new("en", "files", include_str!("../messages/en/files.ftl")),
    File::new("en", "goals", include_str!("../messages/en/goals.ftl")),
    File::new(
        "en",
        "knowledge",
        include_str!("../messages/en/knowledge.ftl"),
    ),
    File::new("en", "pages", include_str!("../messages/en/pages.ftl")),
    File::new("en", "prompts", include_str!("../messages/en/prompts.ftl")),
    File::new(
        "en",
        "refusals",
        include_str!("../messages/en/refusals.ftl"),
    ),
    File::new(
        "en",
        "requests",
        include_str!("../messages/en/requests.ftl"),
    ),
    File::new("en", "tasks", include_str!("../messages/en/tasks.ftl")),
    File::new("qaa", "files", include_str!("../messages/qaa/files.ftl")),
    File::new("qaa", "goals", include_str!("../messages/qaa/goals.ftl")),
    File::new(
        "qaa",
        "knowledge",
        include_str!("../messages/qaa/knowledge.ftl"),
    ),
    File::new("qaa", "pages", include_str!("../messages/qaa/pages.ftl")),
    File::new(
        "qaa",
        "prompts",
        include_str!("../messages/qaa/prompts.ftl"),
    ),
    File::new(
        "qaa",
        "refusals",
        include_str!("../messages/qaa/refusals.ftl"),
    ),
    File::new(
        "qaa",
        "requests",
        include_str!("../messages/qaa/requests.ftl"),
    ),
    File::new("qaa", "tasks", include_str!("../messages/qaa/tasks.ftl")),
];
pub static MESSAGES: Catalog = Catalog::new(FILES);
