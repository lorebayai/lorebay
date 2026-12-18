use lorebay_http::set_openapi_bearer_auth;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;

use crate::routes;
use crate::settings::{
    ChangeDigestSettingsRequest, ChangeNotificationSettingsRequest, DigestSettingsResponse,
    NotificationSettingsResponse, UnsubscribeResponse, UnsubscribeTokenRequest,
};
use crate::{Category, Choice, DigestFrequency};

/// The Inbox counts, notification settings, and signed-out unsubscribe contract.
pub fn openapi() -> Document {
    let mut document = NotificationsDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::counts,
        routes::get_notification_settings,
        routes::change_notification_settings,
    ),
    components(schemas(
        Category,
        ChangeDigestSettingsRequest,
        ChangeNotificationSettingsRequest,
        Choice,
        DigestFrequency,
        DigestSettingsResponse,
        NotificationSettingsResponse,
        UnsubscribeResponse,
        UnsubscribeTokenRequest,
    ))
)]
struct NotificationsDocument;
