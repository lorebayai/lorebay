use axum::extract::{FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, Caller, LayoutSave, LibraryState, SetupCardAnswer, SetupCardChange,
    SpaceAccessError, SpaceLayout, SpaceRole, Write, WriteCall, WriteOperation, Written,
    change_space_layout, change_space_template, get_space_layout, hide_setup_card,
    require_suggestions, restore_space_layout, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome, WriteResult, idempotency_layer};
use lorebay_messages::{Message, message};
use lorebay_problem::ProblemDocument;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath, ApiQuery, LayoutCaller};
use crate::idempotency::{keyed_write, resolve_write_space, resolve_write_space_with_role};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

const HIDE_SETUP_CARD: &str = "/namespaces/{namespace}/spaces/{space}/setup-card/hide";
const LAYOUT: &str = "/namespaces/{namespace}/spaces/{space}/layout";
const RESTORE: &str = "/namespaces/{namespace}/spaces/{space}/layout/restore";
const TEMPLATE: &str = "/namespaces/{namespace}/spaces/{space}/template";

/// Mounts the browser operations on a space's layout and Get started card under the host's internal API prefix.
pub fn space_layout_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(LAYOUT, get(read::<S>).patch(change::<S>))
        .route(RESTORE, post(restore::<S>))
        .route(TEMPLATE, patch(template::<S>))
        .route(HIDE_SETUP_CARD, post(hide::<S>))
        .route_layer(idempotency_layer())
}

#[derive(Deserialize)]
pub(crate) struct SpacePath {
    namespace: String,
    space: String,
}

#[derive(Deserialize)]
pub(crate) struct PageParameter {
    page: Option<String>,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceTemplateBody {
    template: String,
    revision: i64,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RestoreLayoutBody {
    page: String,
    revision: i64,
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/layout",
    operation_id = "get_space_layout",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path), ("space" = String, Path), ("page" = Option<String>, Query)),
    responses(
        (status = 200, body = SpaceLayout),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<PageParameter>,
) -> Result<Json<SpaceLayout>, ApiProblem> {
    let page = query.page.as_deref().unwrap_or("overview");
    let layout =
        get_space_layout(state.library(), &caller, &path.namespace, &path.space, page).await?;
    Ok(Json(layout))
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/spaces/{space}/layout",
    operation_id = "change_space_layout",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path), ("space" = String, Path),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    request_body = LayoutSave,
    responses(
        (status = 200, body = WriteResult<SpaceLayout>),
        (status = 403, description = "access.role_not_allowed; caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "layout.changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    LayoutCaller(caller): LayoutCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let save: LayoutSave = body(&state, request, "Send the revision and the widgets.").await?;
    let call = (WriteOperation::ChangeSpaceLayout, "PATCH", LAYOUT);
    mutate(
        &state,
        &caller,
        &path,
        (key, call, &save),
        async |write, at| Ok(change_space_layout(write, &caller, at, save.clone()).await?),
    )
    .await
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/spaces/{space}/template",
    operation_id = "change_space_template",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path), ("space" = String, Path),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    request_body = SpaceTemplateBody,
    responses(
        (status = 200, body = WriteResult<SpaceLayout>),
        (status = 403, description = "access.role_not_allowed; caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "layout.changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn template<S: WebApiState>(
    State(state): State<S>,
    LayoutCaller(caller): LayoutCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let body: SpaceTemplateBody =
        body(&state, request, "Send a template and the revision.").await?;
    let call = (WriteOperation::ChangeSpaceTemplate, "PATCH", TEMPLATE);
    mutate(
        &state,
        &caller,
        &path,
        (key, call, &body),
        async |write, at| {
            let to = (body.template.as_str(), body.revision);
            Ok(change_space_template(write, &caller, at, to).await?)
        },
    )
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/layout/restore",
    operation_id = "restore_space_layout",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path), ("space" = String, Path),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    request_body = RestoreLayoutBody,
    responses(
        (status = 200, body = WriteResult<SpaceLayout>),
        (status = 403, description = "access.role_not_allowed; caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "layout.changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn restore<S: WebApiState>(
    State(state): State<S>,
    LayoutCaller(caller): LayoutCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let body: RestoreLayoutBody = body(&state, request, "Send the page and the revision.").await?;
    let call = (WriteOperation::RestoreSpaceLayout, "POST", RESTORE);
    mutate(
        &state,
        &caller,
        &path,
        (key, call, &body),
        async |write, at| {
            let from = (body.page.as_str(), body.revision);
            Ok(restore_space_layout(write, &caller, at, from).await?)
        },
    )
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide",
    operation_id = "hide_setup_card",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path), ("space" = String, Path),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    request_body = SetupCardChange,
    responses(
        (status = 200, body = WriteResult<SetupCardAnswer>),
        (status = 403, description = "access.role_not_allowed; caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn hide<S: WebApiState>(
    State(state): State<S>,
    LayoutCaller(caller): LayoutCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let shape = message!(messages, "setup-card-hide-body");
    let change: SetupCardChange = body(&state, request, shape).await?;
    if change.for_everyone {
        require_dismissal(state.library(), &caller, &path.space).await?;
    }
    let call = (WriteOperation::HideSetupCard, "POST", HIDE_SETUP_CARD);
    mutate(
        &state,
        &caller,
        &path,
        (key, call, &change),
        async |write, at| Ok(hide_setup_card(write, &caller, at, change).await?),
    )
    .await
}

/// Refuses a Dismiss before its key is read, so that a repeat answers no one demoted since.
async fn require_dismissal(
    library: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<(), ApiProblem> {
    require_suggestions(library)?;
    let operation = WriteOperation::HideSetupCard;
    let found = resolve_write_space_with_role(library, caller, space, operation).await?;
    if !matches!(found.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(SpaceAccessError::LayoutRoleRequired { space: found.name }.into());
    }
    Ok(())
}

/// A field of the wrong shape answers `validation.failed`, not the 400 of a malformed body.
async fn body<S: WebApiState, T: DeserializeOwned>(
    state: &S,
    request: Request,
    message: impl Into<Message>,
) -> Result<T, ApiProblem> {
    let ApiJson(value) = ApiJson::<Value>::from_request(request, state).await?;
    serde_json::from_value(value).map_err(|_| ApiProblem::invalid("body", "invalid", message))
}

/// Runs one keyed write; a repeat answers from the layout as it stands.
async fn mutate<S: WebApiState, T: Serialize + From<SpaceLayout>>(
    state: &S,
    caller: &Caller,
    path: &SpacePath,
    (key, (operation, method, route), payload): (
        Option<IdempotencyKey>,
        (WriteOperation, &'static str, &'static str),
        &(impl Serialize + Sync),
    ),
    run: impl AsyncFnOnce(&mut Write<'_>, (&str, &str)) -> Result<T, ApiProblem> + Clone,
) -> Result<Response, ApiProblem> {
    let library = state.library();
    // The slug can move to another space, so a keyed write names the space it found by ID.
    let found = match key {
        Some(_) => Some(resolve_write_space(library, caller, &path.space, operation).await?),
        None => None,
    };
    let space = found.as_deref().unwrap_or(&path.space);
    let ids = found.iter().map(|id| id.parse()).collect::<Result<_, _>>();
    let keyed = keyed_write(
        caller,
        key,
        (method, route, ids.map_err(anyhow::Error::from)?),
        Some(payload),
    )?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(space),
    };
    let written = write_once(library, call, async move |write| {
        let answer = run(write, (&path.namespace, space)).await?;
        let outcome = RecordedOutcome::builder()
            .status(StatusCode::OK.as_u16())
            .result_ids(Vec::new())
            .build();
        Ok::<_, ApiProblem>((answer, outcome))
    })
    .await?;
    let answer = match written {
        Written::First(answer) => {
            state.drain_live_bus().await;
            answer
        }
        Written::Repeated(_) => {
            get_space_layout(library, caller, &path.namespace, space, "overview")
                .await?
                .into()
        }
    };
    let result = WriteResult {
        outcome: WriteOutcome::Done,
        result: answer,
    };
    Ok(Json(result).into_response())
}
