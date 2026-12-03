use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

// TODO(#353): replace the embedded consent pages with the shared web host.
/// Supplies complete authorization and device-page responses; the default returns 501.
pub trait ConsentPages: Send + Sync {
    fn authorization(&self) -> Response;
    fn device(&self) -> Response;
}

// TODO(#353): remove the default when the shared web host serves consent.
/// Returns pages that answer 501 when the host supplies no embedded pages.
pub fn default_consent_pages() -> Arc<dyn ConsentPages> {
    Arc::new(UnprovidedPages)
}

struct UnprovidedPages;

impl ConsentPages for UnprovidedPages {
    fn authorization(&self) -> Response {
        (
            StatusCode::NOT_IMPLEMENTED,
            "The authorization page is not provided.",
        )
            .into_response()
    }

    fn device(&self) -> Response {
        (
            StatusCode::NOT_IMPLEMENTED,
            "The device verification page is not provided.",
        )
            .into_response()
    }
}
