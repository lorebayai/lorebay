use lorebay_http::set_openapi_bearer_auth;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;

use crate::routes;

#[derive(OpenApi)]
#[openapi(paths(routes::counts))]
struct NotificationsDocument;

/// The Inbox counts contract, served only for browser sessions on the Internal listener.
pub fn openapi() -> Document {
    let mut document = NotificationsDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}
