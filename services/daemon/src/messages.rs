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

#[cfg(test)]
mod tests {
    use lorebay_server::catalogs;

    use super::HOST_CATALOGS;

    #[test]
    fn catalogs_are_complete() {
        let hosted = catalogs(Some(HOST_CATALOGS));

        assert_eq!(hosted.check(), Vec::<String>::new());
        assert_eq!(hosted.offered(), catalogs(None).offered());
    }
}
