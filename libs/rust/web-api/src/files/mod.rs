use axum::Router;
use axum::http::{HeaderValue, header};
use axum::middleware::map_response;
use axum::response::Response;
use axum::routing::{delete, get, post};
use lorebay_http::{BodyWhole, RouteLimits, apply_limits, idempotency_layer};

use crate::WebApiState;

pub(crate) use content::__path_content;
pub(crate) use latest::__path_latest;
pub(crate) use link::{__path_link, LinkRecordResponse};
pub use slots::UploadSlots;
pub(crate) use start::__path_start;
pub(crate) use upload::__path_upload;

pub(crate) use records::{__path_list, __path_read, __path_storage, SpaceFileResponse};
pub(crate) mod content;
pub(crate) mod delete;
pub(crate) mod headers;
mod latest;
mod link;
mod problems;
mod records;
mod slots;
mod start;
mod upload;

// The extractor's bound, at the largest `inline_upload`; the route's own limit follows the setting.
const INLINE_START_BODY: usize = start_body_limit(8 << 20);

// JSON can escape each file byte in six bytes; metadata has its own allowance.
const fn start_body_limit(inline_upload: u64) -> usize {
    6 * inline_upload as usize + 64 * 1024
}

/// Authenticated content routes, relative to the API's `/v1` base, taking the body sizes of `state`'s settings.
pub fn routes<S: WebApiState>(state: &S) -> Router<S> {
    let files = state.library().settings().core.files;
    let start = apply_limits(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
            post(start::start::<S>),
        ),
        RouteLimits::builder()
            .body_limit(start_body_limit(files.inline_upload))
            .build(),
    );
    let upload = apply_limits(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
            post(upload::upload::<S>),
        ),
        RouteLimits::builder()
            .body_limit(files.part_size as usize)
            .body_whole(BodyWhole::Unbounded)
            .media_types(vec!["application/octet-stream"])
            .build(),
    );
    let link = apply_limits(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/link",
            post(link::link::<S>),
        ),
        RouteLimits::builder().build(),
    );
    let download = apply_limits(
        Router::new()
            .route("/namespaces/{namespace}/files", get(latest::latest::<S>))
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}/content",
                get(content::content::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files",
                get(records::list::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/storage",
                get(records::storage::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}",
                get(records::read::<S>),
            ),
        RouteLimits::builder().build(),
    );
    let deletion = apply_limits(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}",
            delete(delete::delete::<S>),
        ),
        RouteLimits::builder().build(),
    );
    start
        .merge(deletion)
        .merge(upload)
        .merge(link)
        .layer(idempotency_layer())
        .merge(download)
        .layer(map_response(secure_response))
}

async fn secure_response(mut response: Response) -> Response {
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "private, no-store"),
        (header::CONTENT_SECURITY_POLICY, "sandbox"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}
