use axum::Json;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use lorebay_core::{AccountCall, ActorChannel, WriteOperation};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, RouteCall, WriteResult, feature_unsupported,
};
use lorebay_messages::{Locale, Message, Value as MessageValue, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Surface;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::profile::profile_problem;
use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::appearance::{
    AppearanceChange, AppearanceSnapshot, Motion, TextSize, Theme, change_appearance_keyed,
    read_appearance,
};
use crate::domain::named_agents::build_keyed_write;
use crate::domain::profile::validate_time_zone;
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, field_problem, internal_problem, read_json, string_field_message,
    time_zone_message,
};

const APPEARANCE_SURFACE: Surface = Surface("appearance");
const SHORTCUTS_SURFACE: Surface = Surface("single_key_shortcuts");
const PROFILE_SURFACE: Surface = Surface("profile");

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ThemeDto {
    Dark,
    Device,
    Light,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum MotionDto {
    Device,
    Less,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TextSizeDto {
    Larger,
    Standard,
}

impl From<Theme> for ThemeDto {
    fn from(value: Theme) -> Self {
        match value {
            Theme::Dark => Self::Dark,
            Theme::Device => Self::Device,
            Theme::Light => Self::Light,
        }
    }
}

impl From<Motion> for MotionDto {
    fn from(value: Motion) -> Self {
        match value {
            Motion::Device => Self::Device,
            Motion::Less => Self::Less,
        }
    }
}

impl From<TextSize> for TextSizeDto {
    fn from(value: TextSize) -> Self {
        match value {
            TextSize::Larger => Self::Larger,
            TextSize::Standard => Self::Standard,
        }
    }
}

/// An account's display settings and current display revision.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    theme: Option<ThemeDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    motion: Option<MotionDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    text: Option<TextSizeDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    underline_links: Option<bool>,
    single_key_shortcuts: bool,
    #[schema(required = true)]
    time_zone_offered: Option<String>,
    #[schema(required = true)]
    language: Option<String>,
    revision: i64,
}

impl AppearanceRecord {
    fn from_snapshot(state: &AuthState, snapshot: AppearanceSnapshot) -> Self {
        let show_appearance = surface_released(state, APPEARANCE_SURFACE);
        let values = snapshot.values;
        Self::builder()
            .theme(show_appearance.then_some(ThemeDto::from(values.theme)))
            .motion(show_appearance.then_some(MotionDto::from(values.motion)))
            .text(show_appearance.then_some(TextSizeDto::from(values.text)))
            .underline_links(show_appearance.then_some(values.underline_links))
            .single_key_shortcuts(values.single_key_shortcuts)
            .time_zone_offered(values.time_zone_offered)
            .language(snapshot.language.filter(|tag| offers_language(state, tag)))
            .revision(snapshot.revision)
            .build()
    }
}

/// The documented body; the handler reads it as a map to distinguish absent, unknown, and gated members.
#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "utoipa request body schema")]
pub(crate) struct ChangeAppearanceRequest {
    #[schema(nullable = false)]
    theme: Option<ThemeDto>,
    #[schema(nullable = false)]
    motion: Option<MotionDto>,
    #[schema(nullable = false)]
    text: Option<TextSizeDto>,
    #[schema(nullable = false)]
    underline_links: Option<bool>,
    #[schema(nullable = false)]
    single_key_shortcuts: Option<bool>,
    time_zone_offered: Option<Option<String>>,
    language: Option<Option<String>>,
    #[schema(nullable = false)]
    language_detected: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/me/appearance",
    operation_id = "get_appearance",
    extensions(("x-internal" = json!(true))),
    responses(
        (status = 200, body = AppearanceRecord),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: SignedInAccount,
) -> Result<Response, AuthProblem> {
    let snapshot = read_appearance(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, ""))?;
    Ok((
        no_store_headers(),
        Json(AppearanceRecord::from_snapshot(&state, snapshot)),
    )
        .into_response())
}

#[utoipa::path(
    patch,
    path = "/v1/me/appearance",
    operation_id = "change_appearance",
    extensions(("x-internal" = json!(true))),
    request_body = ChangeAppearanceRequest,
    responses(
        (status = 200, body = WriteResult<AppearanceRecord>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let body: Map<String, Value> = read_json(request, &state).await?;
    let change = parse_change(&state, &body)?;
    let payload = serde_json::to_value(&change)
        .map_err(|error| internal_problem(&error, "appearance input"))?;
    let keyed = key
        .map(|key| keyed_write(&state, caller.account_id, &payload, key))
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "appearance claim"))?;
    change_appearance_keyed(
        &state,
        caller.account_id,
        change,
        keyed.as_ref(),
        account_call(&caller),
    )
    .await
    .map_err(|error| profile_problem(error, &state, ""))?;
    let snapshot = read_appearance(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, ""))?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(AppearanceRecord::from_snapshot(
            &state, snapshot,
        ))),
    )
        .into_response())
}

fn surface_released(state: &AuthState, surface: Surface) -> bool {
    state.library.settings().released.contains(surface)
}

fn keyed_write(
    state: &AuthState,
    account_id: Uuid,
    payload: &Value,
    key: IdempotencyKey,
) -> Result<lorebay_http::KeyedWrite, anyhow::Error> {
    build_keyed_write(
        IdempotencyCaller::Account(account_id),
        payload,
        key,
        RouteCall::builder()
            .method("PATCH")
            .route("/v1/me/appearance")
            .object_ids([account_id])
            .build(),
        state.clock.now(),
    )
}

fn account_call(caller: &SignedInAccount) -> AccountCall {
    AccountCall {
        account_id: caller.account_id,
        operation: WriteOperation::ChangeAppearance.into(),
        channel: ActorChannel::Web,
    }
}

fn parse_change(
    state: &AuthState,
    body: &Map<String, Value>,
) -> Result<AppearanceChange, AuthProblem> {
    for field in body.keys() {
        if !matches!(
            field.as_str(),
            "theme"
                | "motion"
                | "text"
                | "underline_links"
                | "single_key_shortcuts"
                | "time_zone_offered"
                | "language"
                | "language_detected"
        ) {
            return Err(field_problem(
                field,
                "unknown",
                message!(
                    messages,
                    "auth-validation-failed-field-not-accepted",
                    field = MessageValue::Text(field.clone())
                ),
            )
            .into());
        }
    }
    check_member_surfaces(state, body)?;
    let (language, language_detected) = parse_language_change(state, body)?;
    Ok(AppearanceChange::builder()
        .theme(parse_enum::<Theme>(
            body.get("theme"),
            "theme",
            message!(messages, "auth-validation-failed-appearance-theme"),
        )?)
        .motion(parse_enum::<Motion>(
            body.get("motion"),
            "motion",
            message!(messages, "auth-validation-failed-appearance-motion"),
        )?)
        .text(parse_enum::<TextSize>(
            body.get("text"),
            "text",
            message!(messages, "auth-validation-failed-appearance-text"),
        )?)
        .underline_links(parse_bool(body.get("underline_links"), "underline_links")?)
        .single_key_shortcuts(parse_bool(
            body.get("single_key_shortcuts"),
            "single_key_shortcuts",
        )?)
        .time_zone_offered(parse_time_zone_offered(body.get("time_zone_offered"))?)
        .language(language)
        .language_detected(language_detected)
        .build())
}

type LanguageChange = (Option<Option<String>>, Option<String>);

fn parse_language_change(
    state: &AuthState,
    body: &Map<String, Value>,
) -> Result<LanguageChange, AuthProblem> {
    let language = match body.get("language") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(parse_language(state, "language", value)?)),
    };
    let detected = body
        .get("language_detected")
        .map(|value| {
            if language != Some(None) {
                return Err(field_problem(
                    "language_detected",
                    "invalid",
                    message!(messages, "auth-validation-failed-appearance-detection"),
                )
                .into());
            }
            parse_language(state, "language_detected", value)
        })
        .transpose()?;
    Ok((language, detected))
}

fn offers_language(state: &AuthState, tag: &str) -> bool {
    state
        .library
        .settings()
        .catalogs
        .offered()
        .iter()
        .any(|locale| locale.as_str() == tag)
}

fn parse_language(state: &AuthState, field: &str, value: &Value) -> Result<String, AuthProblem> {
    let tag = value
        .as_str()
        .ok_or_else(|| field_problem(field, "invalid", string_field_message()))?;
    if offers_language(state, tag) {
        return Ok(tag.to_owned());
    }
    let offered = state.library.settings().catalogs.offered();
    let tags = offered
        .iter()
        .copied()
        .map(Locale::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    Err(field_problem(
        field,
        "invalid",
        message!(
            messages,
            "auth-validation-failed-appearance-language",
            tags = MessageValue::Text(tags)
        ),
    )
    .into())
}

fn check_member_surfaces(state: &AuthState, body: &Map<String, Value>) -> Result<(), AuthProblem> {
    for (field, surface) in [
        ("theme", APPEARANCE_SURFACE),
        ("motion", APPEARANCE_SURFACE),
        ("text", APPEARANCE_SURFACE),
        ("underline_links", APPEARANCE_SURFACE),
        ("single_key_shortcuts", SHORTCUTS_SURFACE),
        ("time_zone_offered", PROFILE_SURFACE),
    ] {
        if body.contains_key(field) && !surface_released(state, surface) {
            return Err(feature_unsupported(surface.0).into());
        }
    }
    Ok(())
}

fn parse_enum<T: DeserializeOwned>(
    value: Option<&Value>,
    field: &str,
    detail: Message,
) -> Result<Option<T>, AuthProblem> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Value::String(_) = value else {
        return Err(field_problem(field, "invalid", detail).into());
    };
    serde_json::from_value(value.clone())
        .map(Some)
        .map_err(|_| field_problem(field, "invalid", detail).into())
}

fn parse_bool(value: Option<&Value>, field: &str) -> Result<Option<bool>, AuthProblem> {
    match value {
        None => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(field_problem(
            field,
            "invalid",
            message!(messages, "auth-validation-failed-boolean"),
        )
        .into()),
    }
}

fn parse_time_zone_offered(value: Option<&Value>) -> Result<Option<Option<String>>, AuthProblem> {
    match value {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(raw)) => validate_time_zone(raw)
            .map(|zone| Some(Some(zone)))
            .map_err(|_| field_problem("time_zone_offered", "invalid", time_zone_message()).into()),
        Some(_) => {
            Err(field_problem("time_zone_offered", "invalid", string_field_message()).into())
        }
    }
}
