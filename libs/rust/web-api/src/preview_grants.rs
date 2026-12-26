use std::fmt;

use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use lorebay_core::{FilePreview, require_preview_browser};
use lorebay_http::{ApiTime, RequestLanguage};
use lorebay_messages::{Locale, Message, Value as MessageValue, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath};
use crate::messages;
use crate::previews::{PreviewResponse, refusal};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

/// Supported preview grant purposes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrantPurpose {
    Frame,
    Media,
    Rendition,
    Tab,
}

impl GrantPurpose {
    /// Parses a wire purpose name.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "frame" => Some(Self::Frame),
            "media" => Some(Self::Media),
            "rendition" => Some(Self::Rendition),
            "tab" => Some(Self::Tab),
            _ => None,
        }
    }

    /// Returns the wire name for this purpose.
    pub fn name(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::Media => "media",
            Self::Rendition => "rendition",
            Self::Tab => "tab",
        }
    }
}

/// Per-item refusal reason returned when issuing a preview grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrantRefusal {
    NotFound,
    PurposeNotOffered,
}

/// Browser hints forwarded when issuing a `frame` preview grant.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ClientHints {
    pub ua: Option<String>,
    pub ua_platform: Option<String>,
}

/// One requested item in a preview grant issue call.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GrantRequest {
    pub version_id: String,
    pub purpose: GrantPurpose,
}

/// A newly issued preview grant with its initial preview state.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct IssuedGrant {
    pub token: String,
    pub address: String,
    pub expires_at: DateTime<Utc>,
    pub preview: FilePreview,
    pub scripts: Option<&'static str>,
    #[builder(default = None)]
    pub tab_key: Option<Secret<String>>,
}

impl fmt::Debug for IssuedGrant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IssuedGrant")
            .field("token", &"[redacted]")
            .field("address", &"[redacted]")
            .field("expires_at", &self.expires_at)
            .field("preview", &self.preview)
            .field("scripts", &self.scripts)
            .field("tab_key", &self.tab_key)
            .finish()
    }
}

/// Result slot for one requested grant issue.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "grant issue slots sit in a short-lived Vec of at most 100 items"
)]
pub enum IssueItem {
    Grant(IssuedGrant),
    Refused(GrantRefusal),
}

/// Result slot for one requested grant renewal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenewItem {
    Refused,
    Renewed(DateTime<Utc>),
}

const PURPOSE_NOT_OFFERED_CODE: &str = "previews.purpose_not_offered";
pub(crate) const GRANT_REFUSED_CODE: &str = "previews.grant_refused";

pub(crate) fn grant_refused_message() -> Message {
    message!(messages, "previews-grant-refused")
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct IssueBody {
    items: Vec<IssueRequestItem>,
    client_hints: Option<ClientHints>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct IssueRequestItem {
    version_id: String,
    purpose: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct RenewBody {
    tokens: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct IssueGrantsResponse {
    items: Vec<IssueGrantItemResponse>,
}

#[derive(Serialize, ToSchema)]
struct IssueGrantItemResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    grant: Option<IssuedGrantResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<GrantRefusalResponse>,
}

#[derive(Serialize, ToSchema)]
struct IssuedGrantResponse {
    token: String,
    address: String,
    expires_at: ApiTime,
    preview: PreviewResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    scripts: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    tab_key: Option<Secret<String>>,
}

#[derive(Serialize, ToSchema)]
struct GrantRefusalResponse {
    code: &'static str,
    detail: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RenewGrantsResponse {
    items: Vec<RenewGrantItemResponse>,
}

#[derive(Serialize, ToSchema)]
struct RenewGrantItemResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<GrantRefusalResponse>,
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/preview-grants", operation_id = "issue_preview_grants",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = IssueBody,
    responses(
        (status = 200, body = IssueGrantsResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only or caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn issue<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    language: Option<Extension<RequestLanguage>>,
    ApiJson(body): ApiJson<Value>,
) -> Result<(HeaderMap, Json<IssueGrantsResponse>), ApiProblem> {
    require_preview_browser(state.library(), &caller).map_err(refusal)?;
    let (requests, hints) = parse_issue_body(body, state.library().settings().core.filter_ids)?;
    let items = state
        .issue_preview_grants(&caller, &namespace, &requests, hints.as_ref())
        .await
        .map_err(refusal)?;
    let locale = language.map_or(Locale::ENGLISH, |Extension(language)| language.locale());
    let refused = items
        .iter()
        .any(|item| matches!(item, IssueItem::Refused(_)));
    let items = items
        .into_iter()
        .map(|item| render_issue_item(item, locale))
        .collect();
    let headers = language_headers(language, refused);
    Ok((headers, Json(IssueGrantsResponse { items })))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/preview-grants/renewals", operation_id = "renew_preview_grants",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = RenewBody,
    responses(
        (status = 200, body = RenewGrantsResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only or caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn renew<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    language: Option<Extension<RequestLanguage>>,
    ApiJson(body): ApiJson<Value>,
) -> Result<(HeaderMap, Json<RenewGrantsResponse>), ApiProblem> {
    require_preview_browser(state.library(), &caller).map_err(refusal)?;
    let filter_ids = state.library().settings().core.filter_ids;
    let body: RenewBody = serde_json::from_value(body)
        .ok()
        .filter(|body: &RenewBody| !body.tokens.is_empty() && body.tokens.len() <= filter_ids)
        .ok_or_else(|| {
            ApiProblem::invalid(
                "tokens",
                "invalid",
                message!(
                    messages,
                    "web-api-preview-grants-tokens-range",
                    max = MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
                ),
            )
        })?;
    let items = state
        .renew_preview_grants(&caller, &namespace, &body.tokens)
        .await
        .map_err(refusal)?;
    let locale = language.map_or(Locale::ENGLISH, |Extension(language)| language.locale());
    let refused = items.iter().any(|item| matches!(item, RenewItem::Refused));
    let items = items
        .into_iter()
        .map(|item| render_renew_item(item, locale))
        .collect();
    let headers = language_headers(language, refused);
    Ok((headers, Json(RenewGrantsResponse { items })))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/namespaces/{namespace}/preview-grants", post(issue::<S>))
        .route(
            "/namespaces/{namespace}/preview-grants/renewals",
            post(renew::<S>),
        )
}

fn parse_issue_body(
    body: Value,
    filter_ids: usize,
) -> Result<(Vec<GrantRequest>, Option<ClientHints>), ApiProblem> {
    let body: IssueBody = serde_json::from_value(body)
        .ok()
        .filter(|body: &IssueBody| !body.items.is_empty() && body.items.len() <= filter_ids)
        .ok_or_else(|| {
            ApiProblem::invalid(
                "items",
                "invalid",
                message!(
                    messages,
                    "web-api-preview-grants-items-range",
                    max = MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
                ),
            )
        })?;
    let mut requests = Vec::with_capacity(body.items.len());
    for item in body.items {
        let Some(purpose) = GrantPurpose::parse(&item.purpose) else {
            return Err(ApiProblem::invalid(
                "items.purpose",
                "invalid",
                message!(messages, "web-api-preview-grants-purpose-unsupported"),
            ));
        };
        requests.push(GrantRequest {
            version_id: item.version_id,
            purpose,
        });
    }
    if requests.len() > 1
        && requests
            .iter()
            .any(|item| item.purpose == GrantPurpose::Tab)
    {
        return Err(ApiProblem::invalid(
            "items",
            "invalid",
            message!(messages, "web-api-preview-grants-tab-alone"),
        ));
    }
    Ok((requests, body.client_hints))
}

fn language_headers(language: Option<Extension<RequestLanguage>>, refused: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if refused && let Some(Extension(language)) = language {
        language.apply(&mut headers);
    }
    headers
}

fn word_refusal(message: Message, locale: Locale) -> String {
    message.render(&locale).unwrap_or_default()
}

fn render_issue_item(item: IssueItem, locale: Locale) -> IssueGrantItemResponse {
    match item {
        IssueItem::Grant(grant) => IssueGrantItemResponse {
            grant: Some(IssuedGrantResponse {
                token: grant.token,
                address: grant.address,
                expires_at: ApiTime(grant.expires_at),
                preview: PreviewResponse::from(grant.preview),
                scripts: grant.scripts,
                tab_key: grant.tab_key,
            }),
            refusal: None,
        },
        IssueItem::Refused(GrantRefusal::NotFound) => IssueGrantItemResponse {
            grant: None,
            refusal: Some(GrantRefusalResponse {
                code: "not_found.generic",
                detail: word_refusal(message!(messages, "web-api-not-found-generic"), locale),
            }),
        },
        IssueItem::Refused(GrantRefusal::PurposeNotOffered) => IssueGrantItemResponse {
            grant: None,
            refusal: Some(GrantRefusalResponse {
                code: PURPOSE_NOT_OFFERED_CODE,
                detail: word_refusal(message!(messages, "previews-purpose-not-offered"), locale),
            }),
        },
    }
}

fn render_renew_item(item: RenewItem, locale: Locale) -> RenewGrantItemResponse {
    match item {
        RenewItem::Renewed(expires_at) => RenewGrantItemResponse {
            expires_at: Some(ApiTime(expires_at)),
            refusal: None,
        },
        RenewItem::Refused => RenewGrantItemResponse {
            expires_at: None,
            refusal: Some(GrantRefusalResponse {
                code: GRANT_REFUSED_CODE,
                detail: word_refusal(grant_refused_message(), locale),
            }),
        },
    }
}
