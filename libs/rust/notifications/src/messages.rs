use lorebay_messages::{Catalog, File};

pub const FILES: &[File] = &[
    File::new("en", "mail", include_str!("../messages/en/mail.ftl")),
    File::new(
        "en",
        "refusals",
        include_str!("../messages/en/refusals.ftl"),
    ),
    File::new("qaa", "mail", include_str!("../messages/qaa/mail.ftl")),
    File::new(
        "qaa",
        "refusals",
        include_str!("../messages/qaa/refusals.ftl"),
    ),
];
pub static MESSAGES: Catalog = Catalog::new(FILES);
