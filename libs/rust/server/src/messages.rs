use lorebay_messages::{Catalog, Catalogs, File, HostCatalogs};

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

/// The catalogs of every crate a server runs, then the Host's.
pub fn catalogs(host: Option<HostCatalogs>) -> Catalogs {
    let catalogs = Catalogs::new(&[
        &lorebay_audit::MESSAGES,
        &lorebay_auth::MESSAGES,
        &lorebay_core::MESSAGES,
        &lorebay_http::MESSAGES,
        &lorebay_live::MESSAGES,
        &lorebay_mcp::MESSAGES,
        &lorebay_notifications::MESSAGES,
        &lorebay_problem::MESSAGES,
        &lorebay_web_api::MESSAGES,
        &MESSAGES,
    ]);
    match host {
        Some(host) => catalogs.with_host(host),
        None => catalogs,
    }
}
