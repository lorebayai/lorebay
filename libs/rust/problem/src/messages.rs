use lorebay_messages::{Catalog, File};

pub const FILES: &[File] = &[
    File::new("en", "codes", include_str!("../messages/en/codes.ftl")),
    File::new("en", "shared", include_str!("../messages/en/shared.ftl")),
    File::new("qaa", "codes", include_str!("../messages/qaa/codes.ftl")),
    File::new("qaa", "shared", include_str!("../messages/qaa/shared.ftl")),
];
pub static MESSAGES: Catalog = Catalog::new(FILES);
