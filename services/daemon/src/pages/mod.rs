use aws_lc_rs::digest::{SHA256, digest};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use lorebay_auth::{ConsentPages, no_store_headers};

pub(crate) struct EmbeddedConsentPages;

impl ConsentPages for EmbeddedConsentPages {
    fn authorization(&self) -> Response {
        page(DOCUMENT, SCRIPT)
    }

    fn device(&self) -> Response {
        page(DEVICE_DOCUMENT, DEVICE_SCRIPT)
    }
}

const DEVICE_DOCUMENT: &str = include_str!("../../../../libs/ts/pages/out/device.html");
const DEVICE_SCRIPT: &str = include_str!("../../../../libs/ts/pages/out/device.js");
const DOCUMENT: &str = include_str!("../../../../libs/ts/pages/out/authorization.html");
const SCRIPT: &str = include_str!("../../../../libs/ts/pages/out/authorization.js");

fn page(document: &str, script: &str) -> Response {
    let hash = STANDARD.encode(digest(&SHA256, script.as_bytes()).as_ref());
    let policy = format!(
        "default-src 'none'; script-src 'sha256-{hash}'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    (
        no_store_headers(),
        [
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::X_FRAME_OPTIONS, "DENY".to_owned()),
        ],
        Html(document.replace(
            "<!-- PAGE_SCRIPT -->",
            &format!("<script>{script}</script>"),
        )),
    )
        .into_response()
}
