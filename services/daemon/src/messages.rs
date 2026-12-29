use lorebay_messages::{Catalog, File, HostCatalogs};

pub(crate) const FILES: &[File] = &[File::new(
    "en",
    "refusals",
    include_str!("../messages/en/refusals.ftl"),
)];
pub(crate) const HOST_CATALOGS: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&MESSAGES],
};
pub(crate) static MESSAGES: Catalog = Catalog::new(FILES);
