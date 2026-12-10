use std::sync::LazyLock;

use lorebay_http::public_openapi;
use utoipa::openapi::{InfoBuilder, OpenApi, Server};

static FULL: LazyLock<OpenApi> = LazyLock::new(|| {
    let mut document = lorebay_web_api::openapi();
    document.merge(lorebay_auth::openapi());
    document.info = InfoBuilder::new()
        .title(env!("CARGO_PKG_NAME"))
        .version(env!("CARGO_PKG_VERSION"))
        .description(Some(
            "An unsupported method on a recognized path returns 405 `validation.method_not_allowed`. An unknown path normally returns 404 `not_found.generic`.",
        ))
        .build();
    document
});

static PUBLIC: LazyLock<OpenApi> = LazyLock::new(|| {
    let mut document = public_openapi(&FULL);
    document.servers = Some(vec![Server::new("..")]);
    document
});

/// Every route the crates document, named for this server build.
pub(crate) fn full() -> OpenApi {
    FULL.clone()
}

/// The full document without the operations marked for the Internal listener.
pub(crate) fn public() -> OpenApi {
    PUBLIC.clone()
}
