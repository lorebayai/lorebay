use std::error::Error;
use std::time::SystemTime;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{FromRef, FromRequestParts, Path, Query, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{ActorKind, AuditContext, SpaceAccessError, TenantError, read_audit_context};
use lorebay_database::{begin_read, is_database_timeout};
use lorebay_http::{
    ApiTime, PageQuery, ProblemResponse, invalid_cursor, malformed, server_internal,
    server_timeout, set_openapi_bearer_auth, validation_failed,
};
use lorebay_problem::{InvalidField, ProblemDocument};
use lorebay_types::{CursorBinding, KeysetPosition, SortKey, encode_keyset_cursor};
use serde::Deserialize;
use serde::de::value::{Error as DeError, StrDeserializer};
use utoipa::openapi::OpenApi as Document;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::export::{CsvFilter, csv_stream_response, record_export_event};
use crate::present::{
    AuditActor, AuditEventItem, AuditEventsPage, AuditNamedId, AuditSpace, AuditTarget,
    HiddenAuditEvents, hydrate_audit_items,
};
use crate::{
    AuditCursor, AuditQuery, AuditUpperBound, count_hidden_audit_entries, list_audit_entries,
};

/// Audit log HTTP routes relative to `/v1`.
pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(
        "/namespaces/{namespace}/audit-events",
        get(list_audit_events),
    )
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
    /// Filter by username (matches the person's own acts and their sponsored agents).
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
    kinds: Vec<String>,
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

struct AuditEventsQuery {
    page: PageQuery,
    filters: ParsedQuery,
}

impl<S: Send + Sync> FromRequestParts<S> for AuditEventsQuery {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let page = PageQuery::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let Query(pairs) = Query::<Vec<(String, String)>>::from_request_parts(parts, state)
            .await
            .map_err(|_: QueryRejection| ProblemResponse::from(malformed()).into_response())?;
        let filters = parse_query(pairs).map_err(IntoResponse::into_response)?;
        Ok(Self { page, filters })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/audit-events",
    operation_id = "list_audit_events",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
        AuditEventsQueryParams,
    ),
    responses(
        (
            status = 200,
            description = "Filtered audit log page (JSON) or full export (CSV when Accept includes text/csv)",
            content(
                (AuditEventsPage = "application/json"),
                (String = "text/csv"),
            )
        ),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = Object, content_type = "application/problem+json"),
    ),
)]
async fn list_audit_events(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    AuditEventsQuery { page, filters }: AuditEventsQuery,
    headers: HeaderMap,
) -> Result<Response, Response> {
    caller
        .person()
        .map_err(|error| AuthProblem::from(error).into_response())?;
    let Path(namespace) =
        path.map_err(|_| AuthProblem::from(TenantError::NotFound).into_response())?;
    let context = read_audit_context(
        &auth.library,
        &caller.library_caller(),
        &namespace,
        filters.person.as_deref(),
    )
    .await
    .map_err(|error| space_problem(error).into_response())?;

    if asks_for_csv(&headers) {
        record_export_event(&auth, &caller, &context)
            .await
            .map_err(IntoResponse::into_response)?;
        let filter = CsvFilter {
            actor_kind: filters.actor_kind(),
            kinds: filters.kinds,
            from: filters.from,
            to: filters.to,
        };
        return csv_stream_response(&auth, context, filter)
            .await
            .map_err(IntoResponse::into_response);
    }

    json_page_response(&auth, &context, &page, &filters).await
}

async fn json_page_response(
    auth: &AuthState,
    context: &AuditContext,
    page: &PageQuery,
    query: &ParsedQuery,
) -> Result<Response, Response> {
    let binding = cursor_binding(context, query).map_err(IntoResponse::into_response)?;
    let after = decode_cursor(page, &binding).map_err(IntoResponse::into_response)?;
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(|error| internal(&error, "begin audit read").into_response())?;
    let audit_query = AuditQuery {
        tenant_id: context.tenant_id,
        actor_kind: query.actor_kind(),
        actor_person_id: context.filter_person_id,
        kinds: &query.kinds,
        from: query.from,
        to: query.to.map(AuditUpperBound::inclusive_millisecond),
        visible_spaces: Some(&context.member_space_ids),
        after: after.clone(),
        limit: u64::from(page.limit()),
    };
    let result = read_json_page(&tx, context, &audit_query, after.is_none(), &binding).await;
    if let Err(error) = tx.commit().await
        && result.is_ok()
    {
        return Err(internal(&error, "finish audit read").into_response());
    }
    let body = result.map_err(IntoResponse::into_response)?;
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("private, no-store"))],
        Json(body),
    )
        .into_response())
}

async fn read_json_page(
    tx: &sea_orm::DatabaseTransaction,
    context: &AuditContext,
    query: &AuditQuery<'_>,
    first_page: bool,
    binding: &CursorBinding,
) -> Result<AuditEventsPage, AuthProblem> {
    let page = list_audit_entries(tx, query)
        .await
        .map_err(|error| internal(&error, "list audit entries"))?;
    let hidden = if first_page {
        let counts = count_hidden_audit_entries(tx, query)
            .await
            .map_err(|error| internal(&error, "count hidden audit entries"))?;
        Some(HiddenAuditEvents {
            events: counts.events,
            private_spaces: counts.private_spaces,
        })
    } else {
        None
    };
    let items = hydrate_audit_items(tx, context.tenant_id, &context.web_base, &page.items)
        .await
        .map_err(|error| internal(&error, "hydrate audit entries"))?;
    let next_cursor = page.next.map(|cursor| {
        encode_keyset_cursor(
            binding,
            &KeysetPosition {
                sort_key: SortKey::Time(SystemTime::from(cursor.occurred_at)),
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

fn parse_query(pairs: Vec<(String, String)>) -> Result<ParsedQuery, AuthProblem> {
    let mut person = None;
    let mut kinds = Vec::new();
    let mut actor = None;
    let mut from = None;
    let mut to = None;
    let mut errors = Vec::new();
    for (name, value) in pairs {
        match name.as_str() {
            "person" => person = Some(value),
            "kind" => kinds.push(value),
            "actor" => match value.as_str() {
                "people" => actor = Some(AuditActorQuery::People),
                "agents" => actor = Some(AuditActorQuery::Agents),
                _ => errors.push(invalid_field(
                    "actor",
                    "Send `people` or `agents` for actor.",
                )),
            },
            "from" => match parse_api_time(&value) {
                Ok(time) => from = Some(time),
                Err(()) => errors.push(invalid_field(
                    "from",
                    "Send an RFC 3339 time in UTC with Z and milliseconds.",
                )),
            },
            "to" => match parse_api_time(&value) {
                Ok(time) => to = Some(time),
                Err(()) => errors.push(invalid_field(
                    "to",
                    "Send an RFC 3339 time in UTC with Z and milliseconds.",
                )),
            },
            _ => {}
        }
    }
    if let (Some(start), Some(end)) = (from, to)
        && start > end
    {
        errors.push(invalid_field(
            "to",
            "The end time must not be before the start time.",
        ));
    }
    if !errors.is_empty() {
        return Err(validation_failed(errors).into());
    }
    Ok(ParsedQuery {
        person,
        kinds,
        actor,
        from,
        to,
    })
}

fn parse_api_time(value: &str) -> Result<DateTime<Utc>, ()> {
    let deserializer: StrDeserializer<'_, DeError> = StrDeserializer::new(value);
    ApiTime::deserialize(deserializer)
        .map(|time| time.0)
        .map_err(|_| ())
}

fn invalid_field(field: &'static str, detail: &'static str) -> InvalidField {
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
    let mut kinds = query.kinds.clone();
    kinds.sort_unstable();
    kinds.dedup();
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
        query.person.as_deref(),
        kinds,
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
            occurred_at: DateTime::<Utc>::from(time),
            event_id: position.id,
        })),
        _ => Err(invalid_cursor()),
    }
}

fn asks_for_csv(headers: &HeaderMap) -> bool {
    headers
        .get_all(ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|range| range.split(';').next())
        .any(|range| range.trim().eq_ignore_ascii_case("text/csv"))
}

fn space_problem(error: SpaceAccessError) -> AuthProblem {
    if let Some(problem) = error.problem() {
        return problem.into();
    }
    match error {
        SpaceAccessError::Tenant(error) => error.into(),
        error => internal(&error, "authorize audit read"),
    }
}

fn internal(error: &(dyn Error + 'static), operation: &'static str) -> AuthProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}
