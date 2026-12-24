use crate::{Catalog, File};

pub const FILES: &[File] = &[
    File::new("en", "formats", include_str!("../messages/en/formats.ftl")),
    File::new(
        "qaa",
        "formats",
        include_str!("../messages/qaa/formats.ftl"),
    ),
];

pub static MESSAGES: Catalog = Catalog::new(FILES);
