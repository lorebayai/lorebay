use lorebay_core::NamespaceIdentity;
use lorebay_http::set_openapi_bearer_auth;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;

use crate::inbox::{
    InboxActionResponse, InboxAgentResponse, InboxListItemResponse, InboxNamedResponse,
    InboxPageResponse, InboxRecordResponse, InboxSpaceResponse, InboxUpdateResponse,
};
use crate::routes::{
    self, MarkInboxReadRequest, MarkInboxReadResponse, MarkInboxTaskRequest,
    MarkInboxThroughRequest, MarkInboxUpdateRequest,
};
use crate::settings::{
    ChangeDigestSettingsRequest, ChangeNotificationSettingsRequest, DigestSettingsResponse,
    NotificationSettingsResponse, UnsubscribeResponse, UnsubscribeTokenRequest,
};
use crate::{Category, Choice, DigestFrequency};

/// The Inbox, notification settings, and signed-out unsubscribe contract.
pub fn openapi() -> Document {
    let mut document = NotificationsDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::counts,
        routes::list,
        routes::mark_inbox_read,
        routes::show,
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
        InboxActionResponse,
        InboxAgentResponse,
        InboxListItemResponse,
        InboxNamedResponse,
        InboxPageResponse,
        InboxRecordResponse,
        InboxSpaceResponse,
        InboxUpdateResponse,
        MarkInboxReadRequest,
        MarkInboxReadResponse,
        MarkInboxTaskRequest,
        MarkInboxThroughRequest,
        MarkInboxUpdateRequest,
        NamespaceIdentity,
        NotificationSettingsResponse,
        UnsubscribeResponse,
        UnsubscribeTokenRequest,
    ))
)]
struct NotificationsDocument;
