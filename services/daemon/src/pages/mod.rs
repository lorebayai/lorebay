use aws_lc_rs::digest::{SHA256, digest};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use lorebay_auth::{ConsentPages, no_store_headers};
use lorebay_config::SectionsError;
use lorebay_jobs::ProcessRole;
use lorebay_server::ServerConfig;
use serde_json::Value;

#[derive(Clone, Debug)]
pub(crate) struct EmbeddedConsentPages {
    api_path_json: String,
}

impl EmbeddedConsentPages {
    pub(crate) fn new(config: &ServerConfig) -> Result<Self, SectionsError> {
        let bases = config.bases.resolve()?;
        // TODO(#353): remove this restriction with the embedded pages.
        if config.roles.contains(&ProcessRole::Serve)
            && config.release.get("oauth") != Some(&false)
            && bases.api.origin() != bases.web.origin()
        {
            return Err(SectionsError::Invalid {
                key: "bases.api".to_owned(),
                reason: "embedded pages need the same origin as bases.web until #353".to_owned(),
            });
        }
        Ok(Self {
            api_path_json: Value::String(bases.api.path().trim_end_matches('/').to_owned())
                .to_string()
                .replace('<', "\\u003c"),
        })
    }
}

impl ConsentPages for EmbeddedConsentPages {
    fn authorization(&self) -> Response {
        page(DOCUMENT, SCRIPT, &self.api_path_json)
    }

    fn device(&self) -> Response {
        page(DEVICE_DOCUMENT, DEVICE_SCRIPT, &self.api_path_json)
    }
}

const DEVICE_DOCUMENT: &str = include_str!("../../../../libs/ts/pages/out/device.html");
const DEVICE_SCRIPT: &str = include_str!("../../../../libs/ts/pages/out/device.js");
const DOCUMENT: &str = include_str!("../../../../libs/ts/pages/out/authorization.html");
const SCRIPT: &str = include_str!("../../../../libs/ts/pages/out/authorization.js");

fn page(document: &str, script: &str, api_path: &str) -> Response {
    let script = script.replace("\"__LOREBAY_API_PATH__\"", api_path);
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
