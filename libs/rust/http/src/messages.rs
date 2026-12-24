use lorebay_messages::{Catalog, File};

pub const FILES: &[File] = &[
    File::new(
        "en",
        "problems",
        include_str!("../messages/en/problems.ftl"),
    ),
    File::new(
        "qaa",
        "problems",
        include_str!("../messages/qaa/problems.ftl"),
    ),
];
pub static MESSAGES: Catalog = Catalog::new(FILES);
