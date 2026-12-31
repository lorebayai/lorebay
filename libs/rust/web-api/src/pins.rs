use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, Caller, LibraryState, Pin, PinCallIds, PinPage, PinTargetKind, Write, WriteCall,
    WriteOperation, Written, add_pin, list_pins, move_pin, prepare_pin_add, prepare_pin_record,
    remove_pin, replay_pin, replay_pin_remove, write_once,
};
use lorebay_http::{IdempotencyKey, PageQuery, RecordedOutcome, idempotency_layer};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath, ApiQuery, PinCaller};
use crate::idempotency::keyed_write;
use crate::pagination::page_options;
use crate::problems::ApiProblem;
use crate::{WebApiState, messages};

const PINS_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/pins";
const PIN_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/pins/{record}";
const MOVE_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/pins/{record}/move";

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PinsPath {
    space: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PinPath {
    space: String,
    record: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PinQuery {
    kind: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AddPinRequest {
    target: String,
    version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MovePinRequest {
    place: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PinResponse {
    outcome: &'static str,
    pin: Pin,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RemovePinResponse {
    outcome: &'static str,
}

/// Routes for people to list and manage Space pins under the Web API prefix.
pub fn pin_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(PINS_ROUTE, get(list::<S>).post(add::<S>))
        .route(MOVE_ROUTE, post(move_to::<S>))
        .route(PIN_ROUTE, delete(remove::<S>))
        .route_layer(idempotency_layer())
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/pins",
    operation_id = "list_pins",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("kind" = Option<PinTargetKind>, Query, description = "The kind of target to list"),
        PageQuery,
    ),
    responses(
        (status = 200, body = PinPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    PinCaller(caller): PinCaller,
    ApiPath(path): ApiPath<PinsPath>,
    ApiQuery(query): ApiQuery<PinQuery>,
    page: PageQuery,
) -> Result<Json<PinPage>, ApiProblem> {
    let kind = match query.kind.as_deref() {
        None => None,
        Some("entry") => Some(PinTargetKind::Entry),
        Some("file") => Some(PinTargetKind::File),
        Some("goal") => Some(PinTargetKind::Goal),
        Some("link") => Some(PinTargetKind::Link),
        Some("live_view") => Some(PinTargetKind::LiveView),
        Some(_) => {
            return Err(ApiProblem::invalid(
                "kind",
                "invalid",
                message!(messages, "web-api-validation-failed-pin-kind"),
            ));
        }
    };
    Ok(Json(
        list_pins(
            state.library(),
            &caller,
            &path.space,
            kind,
            page_options(&page),
        )
        .await?,
    ))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/pins",
    operation_id = "add_pin",
    request_body = AddPinRequest,
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A UUIDv7 for this write"),
    ),
    responses(
        (status = 201, body = PinResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "pin.in_open_proposal; knowledge.entry_removed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; pin.not_offered; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    PinCaller(caller): PinCaller,
    ApiPath(path): ApiPath<PinsPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<AddPinRequest>,
) -> Result<Response, ApiProblem> {
    mutate(
        state.library(),
        &caller,
        &path.space,
        key,
        Mutation::Add(input),
    )
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move",
    operation_id = "move_pin",
    request_body = MovePinRequest,
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("record" = String, Path, description = "The pinned target's ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A UUIDv7 for this write"),
    ),
    responses(
        (status = 200, body = PinResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; pin.not_pinned; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; pin.place_out_of_range; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn move_to<S: WebApiState>(
    State(state): State<S>,
    PinCaller(caller): PinCaller,
    ApiPath(path): ApiPath<PinPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<MovePinRequest>,
) -> Result<Response, ApiProblem> {
    mutate(
        state.library(),
        &caller,
        &path.space,
        key,
        Mutation::Move {
            record: &path.record,
            input,
        },
    )
    .await
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}",
    operation_id = "remove_pin",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("record" = String, Path, description = "The pinned target's ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A UUIDv7 for this write"),
    ),
    responses(
        (status = 200, body = RemovePinResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; pin.not_pinned; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    PinCaller(caller): PinCaller,
    ApiPath(path): ApiPath<PinPath>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    mutate(
        state.library(),
        &caller,
        &path.space,
        key,
        Mutation::Remove(&path.record),
    )
    .await
}

#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Mutation<'a> {
    Add(AddPinRequest),
    Move {
        #[serde(skip)]
        record: &'a str,
        #[serde(flatten)]
        input: MovePinRequest,
    },
    Remove(&'a str),
}

impl Mutation<'_> {
    fn route(&self) -> (WriteOperation, &'static str, &'static str, StatusCode) {
        match self {
            Self::Add(_) => (
                WriteOperation::AddPin,
                "POST",
                PINS_ROUTE,
                StatusCode::CREATED,
            ),
            Self::Move { .. } => (WriteOperation::MovePin, "POST", MOVE_ROUTE, StatusCode::OK),
            Self::Remove(_) => (
                WriteOperation::RemovePin,
                "DELETE",
                PIN_ROUTE,
                StatusCode::OK,
            ),
        }
    }

    async fn prepare(
        &self,
        library: &LibraryState,
        caller: &Caller,
        space: &str,
        operation: WriteOperation,
    ) -> Result<PinCallIds, ApiProblem> {
        Ok(match self {
            Self::Add(input) => {
                prepare_pin_add(library, caller, space, &input.target, input.version).await?
            }
            Self::Move { record, .. } | Self::Remove(record) => {
                prepare_pin_record(library, caller, space, record, operation).await?
            }
        })
    }

    async fn apply(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        space: &str,
        expected: Option<PinCallIds>,
    ) -> Result<Option<Pin>, ApiProblem> {
        match self {
            Self::Add(input) => Ok(Some(
                add_pin(
                    write,
                    caller,
                    space,
                    (&input.target, input.version),
                    expected,
                )
                .await?,
            )),
            Self::Move { record, input } => Ok(Some(
                move_pin(write, caller, space, (record, input.place), expected).await?,
            )),
            Self::Remove(record) => {
                remove_pin(write, caller, space, record, expected).await?;
                Ok(None)
            }
        }
    }
}

async fn mutate(
    library: &LibraryState,
    caller: &Caller,
    space: &str,
    key: Option<IdempotencyKey>,
    mutation: Mutation<'_>,
) -> Result<Response, ApiProblem> {
    let (operation, method, route, status) = mutation.route();
    let (expected, keyed) = if key.is_some() {
        let ids = mutation.prepare(library, caller, space, operation).await?;
        let payload = (!matches!(mutation, Mutation::Remove(_))).then_some(&mutation);
        let keyed = keyed_write(
            caller,
            key,
            (method, route, vec![ids.space_id, ids.target_id]),
            payload,
        )?;
        (Some(ids), keyed)
    } else {
        (None, None)
    };
    // The slug can move to another space, so a keyed write names the space it found by ID.
    let found = expected.map(|ids| ids.space_id.to_string());
    let space = found.as_deref().unwrap_or(space);
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(space),
    };
    match write_once(library, call, async |write| {
        let pin = mutation.apply(write, caller, space, expected).await?;
        let outcome = RecordedOutcome::builder()
            .status(status.as_u16())
            .result_ids(
                expected
                    .into_iter()
                    .map(|ids| ids.target_id)
                    .collect::<Vec<_>>(),
            )
            .build();
        Ok::<_, ApiProblem>((response(status, pin), outcome))
    })
    .await?
    {
        Written::First(response) => Ok(response),
        Written::Repeated(outcome) => {
            let ids = expected.ok_or_else(|| anyhow::anyhow!("Missing keyed pin identities"))?;
            let status = StatusCode::from_u16(outcome.status).map_err(anyhow::Error::from)?;
            let pin = if operation == WriteOperation::RemovePin {
                replay_pin_remove(library, caller, space, ids).await?;
                None
            } else {
                Some(replay_pin(library, caller, space, ids).await?)
            };
            Ok(response(status, pin))
        }
    }
}

fn response(status: StatusCode, pin: Option<Pin>) -> Response {
    match pin {
        Some(pin) => (
            status,
            Json(PinResponse {
                outcome: "done",
                pin,
            }),
        )
            .into_response(),
        None => (status, Json(RemovePinResponse { outcome: "done" })).into_response(),
    }
}
