use std::error::Error;

use axum::extract::rejection::PathRejection;
use axum::extract::{FromRef, FromRequestParts, Path, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodFilter, on};
use axum::{Extension, Json, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{
    ActorKind, AuditContext, SpaceAccessError, TenantError, active_member_space_subquery,
    check_audit_read,
};
use lorebay_database::{begin_read, cursor_timestamp, is_database_timeout};
use lorebay_http::{
    ApiQuery, ApiTime, NOT_FOUND_GENERIC, PageQuery, ProblemResponse, invalid_cursor,
    method_not_allowed, server_internal, server_timeout, set_openapi_bearer_auth,
    validation_failed,
};
use lorebay_messages::{Message, message};
use lorebay_problem::{InvalidField, Problem, ProblemDocument, ProblemMembers};
use lorebay_types::{CursorBinding, KeysetPosition, SortKey, encode_keyset_cursor};
use serde::Deserialize;
use serde::de::value::{Error as DeError, StrDeserializer};
use utoipa::openapi::OpenApi as Document;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::entries::is_possible_kind;
use crate::export::{CsvFilter, csv_export_response};
use crate::present::{
    AuditActor, AuditAgent, AuditEventItem, AuditEventsPage, AuditNamedId, AuditPerson, AuditSpace,
    AuditTarget, HiddenAuditEvents, add_agent_marks, hydrate_audit_items,
};
use crate::{
    AuditCursor, AuditExportBatch, AuditQuery, AuditUpperBound, count_hidden_audit_entries,
    list_audit_entries, messages,
};

/// Audit log HTTP routes relative to `/v1`.
pub fn routes<S>(batch: AuditExportBatch) -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/namespaces/{namespace}/audit-events",
            on(MethodFilter::GET, list_audit_events),
        )
        .layer(Extension(batch))
}

/// Returns the audit-log OpenAPI document with bearer auth configured.
pub fn openapi() -> Document {
    let mut document = AuditDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}

#[derive(OpenApi)]
#[openapi(
    paths(list_audit_events),
    components(schemas(
        AuditEventsPage,
        AuditEventItem,
        AuditActor,
        AuditNamedId,
        AuditAgent,
        AuditPerson,
        AuditTarget,
        AuditSpace,
        HiddenAuditEvents,
        AuditActorQuery,
    ))
)]
struct AuditDocument;

#[derive(Clone, Copy, Debug, ToSchema)]
#[serde(rename_all = "lowercase")]
enum AuditActorQuery {
    Agents,
    People,
}

#[derive(Clone, Debug, IntoParams)]
#[into_params(parameter_in = Query)]
#[expect(
    dead_code,
    reason = "Used by utoipa::IntoParams to document supported query parameters"
)]
struct AuditEventsQueryParams {
    /// Filter by username or ID (matches the person's own acts and their sponsored agents).
    person: Option<String>,
    /// Repeatable event kind filter (OR-matched).
    #[param(value_type = Option<Vec<String>>)]
    kind: Option<Vec<String>>,
    /// Restrict to `people` (direct and personal tokens) or `agents`.
    #[param(value_type = Option<AuditActorQuery>)]
    actor: Option<String>,
    /// Lower inclusive timestamp bound (RFC 3339 UTC with Z and milliseconds).
    from: Option<ApiTime>,
    /// Upper inclusive timestamp bound (RFC 3339 UTC with Z and milliseconds).
    to: Option<ApiTime>,
}

struct ParsedQuery {
    person: Option<String>,
    kinds: Option<Vec<String>>,
    actor: Option<AuditActorQuery>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

impl ParsedQuery {
    fn actor_kind(&self) -> Option<ActorKind> {
        self.actor.map(|actor| match actor {
            AuditActorQuery::Agents => ActorKind::Agent,
            AuditActorQuery::People => ActorKind::Person,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AuditRepresentation {
    Csv,
    Json,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/audit-events",
    operation_id = "list_audit_events",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
        AuditEventsQueryParams,
    ),
    responses(
        (
            status = 200,
            description = "Filtered audit log page (JSON) or full export (CSV when Accept prefers text/csv)",
            content(
                (AuditEventsPage = "application/json"),
                (String = "text/csv"),
            ),
            headers(
                ("Lorebay-Hidden-Events" = u64, description = "Matches `hidden.events` over the export's whole filtered range; sent on every `text/csv` answer, `0` included."),
                ("Lorebay-Hidden-Private-Spaces" = u64, description = "Matches `hidden.private_spaces` over the export's whole filtered range; sent on every `text/csv` answer, `0` included."),
            )
        ),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (
            status = 401,
            description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; agent_sign_in.ended; session.ended",
            body = ProblemDocument,
            content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))
        ),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 405, description = "validation.method_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (
            status = 503,
            description = "server.timeout",
            body = ProblemDocument,
            content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))
        ),
    ),
)]
async fn list_audit_events(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    Extension(batch): Extension<AuditExportBatch>,
    path: Result<Path<String>, PathRejection>,
    mut parts: Parts,
) -> Result<Response, Response> {
    if parts.method != Method::GET {
        return Err(
            ProblemResponse::from(method_not_allowed(parts.uri.path(), &parts.method))
                .into_response(),
        );
    }
    caller
        .person()
        .map_err(|error| AuthProblem::from(error).into_response())?;
    let Path(namespace) =
        path.map_err(|_| AuthProblem::from(TenantError::NotFound).into_response())?;
    let representation = select_representation(&parts.headers);
    let ApiQuery(pairs) = ApiQuery::<Vec<(String, String)>>::from_request_parts(&mut parts, &())
        .await
        .map_err(IntoResponse::into_response)?;
    let filters = parse_query(pairs).map_err(IntoResponse::into_response)?;

    if representation == AuditRepresentation::Csv {
        let actor_kind = filters.actor_kind();
        let filter = CsvFilter {
            person: filters.person,
            actor_kind,
            kinds: filters.kinds,
            from: filters.from,
            to: filters.to,
        };
        return csv_export_response(&auth, &caller, &namespace, filter, batch)
            .await
            .map_err(IntoResponse::into_response);
    }

    let page = PageQuery::from_request_parts(&mut parts, &())
        .await
        .map_err(IntoResponse::into_response)?;
    json_page_response(&auth, &caller, &namespace, &page, &filters).await
}

async fn json_page_response(
    auth: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    page: &PageQuery,
    query: &ParsedQuery,
) -> Result<Response, Response> {
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(|error| internal(&error, "begin audit read").into_response())?;
    let result = match check_audit_read(
        &auth.library,
        &tx,
        &caller.library_caller(),
        namespace,
        query.person.as_deref(),
    )
    .await
    {
        Ok(context) => read_authorized_page(auth, &tx, &context, page, query).await,
        Err(error) => Err(space_problem(error).into_response()),
    };
    if let Err(error) = tx.commit().await
        && result.is_ok()
    {
        return Err(internal(&error, "finish audit read").into_response());
    }
    let body = result?;
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("private, no-store"))],
        Json(body),
    )
        .into_response())
}

async fn read_authorized_page(
    auth: &AuthState,
    tx: &sea_orm::DatabaseTransaction,
    context: &AuditContext,
    page: &PageQuery,
    query: &ParsedQuery,
) -> Result<AuditEventsPage, Response> {
    let binding = cursor_binding(context, query).map_err(IntoResponse::into_response)?;
    let after = decode_cursor(page, &binding).map_err(IntoResponse::into_response)?;
    let visible = active_member_space_subquery(
        context.tenant_id,
        context.caller_person_id,
        context.token_space,
    );
    let audit_query = AuditQuery {
        tenant_id: context.tenant_id,
        actor_kind: query.actor_kind(),
        actor_person_id: context.filter_person_id,
        kinds: query.kinds.as_deref(),
        from: query.from,
        to: query.to.map(AuditUpperBound::inclusive_millisecond),
        visible_spaces: Some(&visible),
        after: after.clone(),
        limit: u64::from(page.limit()),
    };
    read_json_page(auth, tx, context, &audit_query, &binding)
        .await
        .map_err(IntoResponse::into_response)
}

async fn read_json_page(
    auth: &AuthState,
    tx: &sea_orm::DatabaseTransaction,
    context: &AuditContext,
    query: &AuditQuery<'_>,
    binding: &CursorBinding,
) -> Result<AuditEventsPage, AuthProblem> {
    let page = list_audit_entries(tx, query)
        .await
        .map_err(|error| internal(&error, "list audit entries"))?;
    let hidden = if query.after.is_none() {
        if context.token_space.is_some() {
            Some(HiddenAuditEvents {
                events: 0,
                private_spaces: 0,
            })
        } else {
            let counts = count_hidden_audit_entries(tx, query)
                .await
                .map_err(|error| internal(&error, "count hidden audit entries"))?;
            Some(HiddenAuditEvents {
                events: counts.events,
                private_spaces: counts.private_spaces,
            })
        }
    } else {
        None
    };
    let mut items = hydrate_audit_items(tx, context, &page.items)
        .await
        .map_err(|error| internal(&error, "hydrate audit entries"))?;
    add_agent_marks(auth, tx, context.tenant_id, &page.items, &mut items)
        .await
        .map_err(|error| internal(error.as_ref(), "read audit agent tools"))?;
    let next_cursor = page.next.map(|cursor| {
        encode_keyset_cursor(
            binding,
            &KeysetPosition {
                sort_key: SortKey::Time(cursor.occurred_at.into()),
                id: cursor.event_id,
            },
        )
    });
    Ok(AuditEventsPage {
        items,
        next_cursor,
        hidden,
    })
}

fn parse_query(pairs: Vec<(String, String)>) -> Result<ParsedQuery, ProblemResponse> {
    let mut person = None;
    let mut kinds = Vec::new();
    let mut saw_kind = false;
    let mut actor = None;
    let mut from = None;
    let mut to = None;
    let mut errors = Vec::new();
    for (name, value) in pairs {
        match name.as_str() {
            "person" => person = Some(value),
            "kind" => {
                saw_kind = true;
                if is_possible_kind(&value) {
                    kinds.push(value);
                }
            }
            "actor" => match value.as_str() {
                "people" => actor = Some(AuditActorQuery::People),
                "agents" => actor = Some(AuditActorQuery::Agents),
                _ => errors.push(invalid_field(
                    "actor",
                    message!(messages, "audit-validation-failed-actor"),
                )),
            },
            "from" => from = parse_time_field("from", &value, &mut errors),
            "to" => to = parse_time_field("to", &value, &mut errors),
            _ => {}
        }
    }
    if let (Some(start), Some(end)) = (from, to)
        && start > end
    {
        errors.push(invalid_field(
            "to",
            message!(messages, "audit-validation-failed-time-order"),
        ));
    }
    if !errors.is_empty() {
        return Err(ProblemResponse::from(validation_failed(errors)));
    }
    let kinds = saw_kind.then(|| {
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    });
    Ok(ParsedQuery {
        person,
        kinds,
        actor,
        from,
        to,
    })
}

fn parse_time_field(
    field: &'static str,
    value: &str,
    errors: &mut Vec<InvalidField>,
) -> Option<DateTime<Utc>> {
    match parse_api_time(value) {
        Ok(time) => Some(time),
        Err(()) => {
            errors.push(invalid_field(
                field,
                message!(messages, "audit-validation-failed-rfc3339"),
            ));
            None
        }
    }
}

fn parse_api_time(value: &str) -> Result<DateTime<Utc>, ()> {
    let deserializer: StrDeserializer<'_, DeError> = StrDeserializer::new(value);
    ApiTime::deserialize(deserializer)
        .map(|time| time.0)
        .map_err(|_| ())
}

fn invalid_field(field: &'static str, detail: impl Into<Message>) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid")
        .detail(detail)
        .build()
}

fn cursor_binding(
    context: &AuditContext,
    query: &ParsedQuery,
) -> Result<CursorBinding, AuthProblem> {
    let actor = query.actor.map(|kind| match kind {
        AuditActorQuery::Agents => "agents",
        AuditActorQuery::People => "people",
    });
    let from = query
        .from
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true));
    let to = query
        .to
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true));
    let list = serde_json::to_string(&(
        context.tenant_id,
        (
            context.filter_person_id.is_some(),
            context.filter_person_id.flatten(),
        ),
        query.kinds.as_deref(),
        actor,
        from,
        to,
    ))
    .map_err(|error| internal(&error, "encode audit cursor binding"))?;
    Ok(CursorBinding::builder()
        .list(format!("audit-events:{list}"))
        .caller(format!("person:{}", context.caller_person_id))
        .version(1_u16)
        .build())
}

fn decode_cursor(
    page: &PageQuery,
    binding: &CursorBinding,
) -> Result<Option<AuditCursor>, ProblemResponse> {
    let Some(position) = page.position(binding)? else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Time(time) => Ok(Some(AuditCursor {
            occurred_at: cursor_timestamp(time).ok_or_else(invalid_cursor)?,
            event_id: position.id,
        })),
        _ => Err(invalid_cursor()),
    }
}

fn select_representation(headers: &HeaderMap) -> AuditRepresentation {
    let mut best_json: Option<((u8, usize), u16)> = None;
    let mut best_csv: Option<((u8, usize), u16)> = None;
    for value in headers.get_all(ACCEPT) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for item in raw.split(',') {
            let Some(range) = parse_media_range(item) else {
                continue;
            };
            let json_spec = json_specificity(&range);
            let csv_spec = csv_specificity(&range);
            update_best(&mut best_json, json_spec, range.q);
            update_best(&mut best_csv, csv_spec, range.q);
        }
    }
    let json_q = best_json.map_or(0, |(_, q)| q);
    let csv_q = best_csv.map_or(0, |(_, q)| q);
    if csv_q > 0 && csv_q > json_q {
        AuditRepresentation::Csv
    } else {
        AuditRepresentation::Json
    }
}

struct MediaRange<'a> {
    media: &'a str,
    params: Vec<(&'a str, &'a str)>,
    q: u16,
}

fn json_specificity(range: &MediaRange<'_>) -> Option<(u8, usize)> {
    for &(key, value) in &range.params {
        if !key.eq_ignore_ascii_case("charset") || !value.eq_ignore_ascii_case("utf-8") {
            return None;
        }
    }
    let param_count = range.params.len();
    if range.media.eq_ignore_ascii_case("application/json") {
        Some((3, param_count))
    } else if range.media.eq_ignore_ascii_case("application/*") {
        Some((2, param_count))
    } else if range.media == "*/*" {
        Some((1, param_count))
    } else {
        None
    }
}

fn csv_specificity(range: &MediaRange<'_>) -> Option<(u8, usize)> {
    for &(key, value) in &range.params {
        if !key.eq_ignore_ascii_case("charset") || !value.eq_ignore_ascii_case("utf-8") {
            return None;
        }
    }
    let param_count = range.params.len();
    if range.media.eq_ignore_ascii_case("text/csv") {
        Some((3, param_count))
    } else if range.media.eq_ignore_ascii_case("text/*") {
        Some((2, param_count))
    } else if range.media == "*/*" {
        Some((1, param_count))
    } else {
        None
    }
}

fn parse_media_range(item: &str) -> Option<MediaRange<'_>> {
    let mut parts = item.split(';');
    let media = parts.next()?.trim();
    if media.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    let mut q = 1000_u16;
    for param in parts {
        let param = param.trim();
        if param.is_empty() {
            continue;
        }
        let (key, value) = param.split_once('=')?;
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() {
            return None;
        }
        if key.eq_ignore_ascii_case("q") {
            q = parse_qvalue(value)?;
            break;
        }
        let unquoted = value
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or(value);
        params.push((key, unquoted));
    }
    Some(MediaRange { media, params, q })
}

fn parse_qvalue(value: &str) -> Option<u16> {
    if value == "1" {
        return Some(1000);
    }
    if value == "0" {
        return Some(0);
    }
    if let Some(frac) = value.strip_prefix("0.")
        && frac.len() <= 3
        && frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        let mut factor = 100_u16;
        let mut total = 0_u16;
        for byte in frac.bytes() {
            total += u16::from(byte - b'0') * factor;
            factor /= 10;
        }
        return Some(total);
    }
    if let Some(frac) = value.strip_prefix("1.")
        && frac.len() <= 3
        && frac.bytes().all(|byte| byte == b'0')
    {
        return Some(1000);
    }
    None
}

fn update_best(best: &mut Option<((u8, usize), u16)>, spec: Option<(u8, usize)>, q: u16) {
    let Some(spec) = spec else {
        return;
    };
    let replace = match *best {
        None => true,
        Some((prev_spec, prev_q)) => spec > prev_spec || (spec == prev_spec && q > prev_q),
    };
    if replace {
        *best = Some((spec, q));
    }
}

pub(crate) fn space_problem(error: SpaceAccessError) -> AuthProblem {
    if let Some(mut problem) = error.problem() {
        return match error {
            SpaceAccessError::PermissionRequired | SpaceAccessError::ViewerOnly { .. } => {
                problem.detail = message!(messages, "audit-access-role-not-allowed");
                problem.members = ProblemMembers::default();
                problem.into()
            }
            SpaceAccessError::Tenant(TenantError::NotFound) | SpaceAccessError::NotFound => {
                Problem::builder()
                    .code(NOT_FOUND_GENERIC)
                    .detail(message!(messages, "audit-not-found-generic"))
                    .build()
                    .into()
            }
            _ => problem.into(),
        };
    }
    match error {
        SpaceAccessError::Tenant(error) => error.into(),
        error => internal(&error, "authorize audit read"),
    }
}

pub(crate) fn internal(error: &(dyn Error + 'static), operation: &'static str) -> AuthProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}
