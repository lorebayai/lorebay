use axum::Router;
use axum::http::{HeaderValue, header};
use axum::middleware::map_response;
use axum::response::Response;
use axum::routing::{delete, get, post};
use lorebay_http::{BodyWhole, RouteLimits, apply_limits, idempotency_layer};

use crate::WebApiState;
use crate::goals::findings_route;

pub(crate) use compare::__path_compare;
pub(crate) use content::__path_content;
pub(crate) use latest::__path_latest;
pub(crate) use link::{__path_link, LinkRecordResponse};
pub use slots::UploadSlots;
pub(crate) use start::__path_start;
pub(crate) use upload::__path_upload;

pub(crate) use records::{
    __path_list, __path_read, __path_storage, __path_tasks, SpaceFileResponse,
};
pub(crate) use remove::__path_remove;
pub(crate) use report::{__path_report, __path_withdraw_report};
pub(crate) use restore::__path_restore;
mod compare;
pub(crate) mod content;
pub(crate) mod delete;
pub(crate) mod headers;
mod latest;
mod link;
mod problems;
mod records;
mod remove;
mod report;
mod restore;
mod search;
mod slots;
pub(crate) mod start;
mod upload;

// The extractor's bound, at the largest `inline_upload`; the route's own limit follows the setting.
pub(crate) const INLINE_START_BODY: usize = start_body_limit(8 << 20);

// JSON can escape each file byte in six bytes; metadata has its own allowance.
pub(crate) const fn start_body_limit(inline_upload: u64) -> usize {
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
    let changes = apply_limits(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/link",
                post(link::link::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}",
                delete(delete::delete::<S>),
            ),
        RouteLimits::builder().build(),
    );
    let remove = apply_limits(
        Router::new().route(remove::REMOVE_FILE_ROUTE, delete(remove::remove::<S>)),
        RouteLimits::builder().build(),
    );
    let restore = apply_limits(
        Router::new().route(restore::RESTORE_ROUTE, post(restore::restore::<S>)),
        RouteLimits::builder().build(),
    );
    let report = apply_limits(
        Router::new()
            .route(report::REPORT_ROUTE, post(report::report::<S>))
            .route(
                report::WITHDRAW_REPORT_ROUTE,
                post(report::withdraw_report::<S>),
            ),
        RouteLimits::builder().build(),
    );
    start
        .merge(upload)
        .merge(changes)
        .merge(remove)
        .merge(restore)
        .merge(report)
        .layer(idempotency_layer())
        .merge(findings_route(files.inline_upload))
        .merge(download_routes())
        .layer(map_response(secure_response))
}

fn download_routes<S: WebApiState>() -> Router<S> {
    apply_limits(
        Router::new()
            .route("/namespaces/{namespace}/files", get(latest::latest::<S>))
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}/content",
                get(content::content::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}/compare",
                get(compare::compare::<S>),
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
                "/namespaces/{namespace}/spaces/{space}/files/tasks",
                get(records::tasks::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/files/{file}",
                get(records::read::<S>),
            ),
        RouteLimits::builder().build(),
    )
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
