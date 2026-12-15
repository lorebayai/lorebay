use std::sync::LazyLock;

use lorebay_http::public_openapi;
use utoipa::openapi::{InfoBuilder, OpenApi, Server};

static FULL: LazyLock<OpenApi> = LazyLock::new(|| {
    let mut document = lorebay_web_api::openapi();
    document.merge(lorebay_auth::openapi());
    document.merge(lorebay_audit::openapi());
    document.info = InfoBuilder::new()
        .title(env!("CARGO_PKG_NAME"))
        .version(env!("CARGO_PKG_VERSION"))
        .description(Some(
            "An unsupported method on a recognized path returns 405 `validation.method_not_allowed`. An unknown path normally returns 404 `not_found.generic`.\n\n\
             For the operations in this document, 401 responses send `WWW-Authenticate: Bearer` and 503 responses send `Retry-After`. Write requests accept optional `Idempotency-Key` (a UUIDv7) and `Idempotency-Item` (a decimal index from 0 to 2147483647). Every write route with a verified caller claims the key and replays its committed outcome after checking current access. Writes without a verified caller check key format alone.",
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

/// The public routes and the schemas their document references.
pub(crate) fn public() -> OpenApi {
    PUBLIC.clone()
}
