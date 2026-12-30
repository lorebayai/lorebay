use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use lorebay_core::RequestSizes;
use lorebay_core::{
    CallTarget, Caller, CommentCall, CommentEdit, CommentPage, CommentRecordRef, CommentReplay,
    CommentTarget, EntryCommentRoute, LibraryState, NewComment, PageOptions, Write, WriteCall,
    WriteOperation, Written, add_comment, authorize_repeat, delete_comment, edit_comment,
    list_comments, prepare_comment_call, refuse_request_comments, remove_comment, replay_comment,
    write_once,
};
use lorebay_http::apply_body_limit;
use lorebay_http::{IdempotencyKey, PageQuery, RecordedOutcome, idempotency_layer};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Deserializer, Serialize, de};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, CommentCaller};
use crate::idempotency::keyed_write;
use crate::knowledge::method_refusal;
use crate::problems::ApiProblem;

pub(crate) const ENTRY_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments";
const ENTRY_ITEM_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}";
const ENTRY_TEXT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}/text";
pub(crate) const FILE_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/files/{file}/comments";
const FILE_ITEM_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}";
const FILE_TEXT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}/text";
pub(crate) const PROPOSAL_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments";
const PROPOSAL_ITEM_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}";
const PROPOSAL_TEXT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}/text";
const REQUEST_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/requests/{request}/comments";
pub(crate) const RESULT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments";
const RESULT_ITEM_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}";
const RESULT_TEXT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text";

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CommentsPath {
    space: String,
    entry: Option<String>,
    file: Option<String>,
    proposal: Option<String>,
    task: Option<String>,
    #[serde(default, deserialize_with = "comment_number")]
    comment: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestCommentsPath {
    space: String,
    request: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AddCommentRequest {
    body: String,
    reply_to: Option<i64>,
    version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EditCommentRequest {
    body: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CommentResponse {
    outcome: &'static str,
    comment: lorebay_core::Comment,
    removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeleteCommentResponse {
    outcome: &'static str,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[serde(deny_unknown_fields)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemoveCommentTextRequest {
    #[serde(default)]
    confirm: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemoveCommentResponse {
    outcome: &'static str,
    comment: lorebay_core::Comment,
}

#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Mutation {
    Add(AddCommentRequest),
    Delete,
    Edit(EditCommentRequest),
    RemoveText(RemoveCommentTextRequest),
}

impl CommentsPath {
    fn target(&self) -> Result<CommentTarget<'_>, ApiProblem> {
        let record = match (
            self.entry.as_deref(),
            self.file.as_deref(),
            self.proposal.as_deref(),
            self.task.as_deref(),
        ) {
            (Some(entry), None, None, None) => CommentRecordRef::Entry(entry),
            (None, Some(file), None, None) => CommentRecordRef::File(file),
            (None, None, Some(proposal), None) => CommentRecordRef::Proposal(proposal),
            (None, None, None, Some(task)) => CommentRecordRef::Result(task),
            _ => return Err(ApiProblem::not_found()),
        };
        Ok(CommentTarget {
            space: &self.space,
            record,
        })
    }
}

impl Mutation {
    fn route(
        &self,
        target: CommentTarget<'_>,
    ) -> (WriteOperation, &'static str, &'static str, StatusCode) {
        let (collection, item, text) = match target.record {
            CommentRecordRef::Entry(_) => (ENTRY_ROUTE, ENTRY_ITEM_ROUTE, ENTRY_TEXT_ROUTE),
            CommentRecordRef::File(_) => (FILE_ROUTE, FILE_ITEM_ROUTE, FILE_TEXT_ROUTE),
            CommentRecordRef::Proposal(_) => {
                (PROPOSAL_ROUTE, PROPOSAL_ITEM_ROUTE, PROPOSAL_TEXT_ROUTE)
            }
            CommentRecordRef::Result(_) => (RESULT_ROUTE, RESULT_ITEM_ROUTE, RESULT_TEXT_ROUTE),
        };
        match self {
            Self::Add(_) => (
                WriteOperation::AddComment,
                "POST",
                collection,
                StatusCode::CREATED,
            ),
            Self::Delete => (
                WriteOperation::DeleteComment,
                "DELETE",
                item,
                StatusCode::OK,
            ),
            Self::RemoveText(_) => (
                WriteOperation::RemoveComment,
                "DELETE",
                text,
                StatusCode::OK,
            ),
            Self::Edit(_) => (WriteOperation::EditComment, "PATCH", item, StatusCode::OK),
        }
    }
}

/// Comment routes outside the Knowledge entry dispatcher.
pub fn comment_routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    apply_body_limit(
        Router::new()
            .route(FILE_ROUTE, get(list::<S>).post(add::<S>))
            .route(FILE_ITEM_ROUTE, delete(remove::<S>).patch(edit::<S>))
            .route(FILE_TEXT_ROUTE, delete(remove_text::<S>))
            .route(PROPOSAL_ROUTE, get(list::<S>).post(add::<S>))
            .route(PROPOSAL_ITEM_ROUTE, delete(remove::<S>).patch(edit::<S>))
            .route(PROPOSAL_TEXT_ROUTE, delete(remove_text::<S>))
            .route(REQUEST_ROUTE, post(refuse_request::<S>))
            .route(RESULT_ROUTE, get(list::<S>).post(add::<S>))
            .route(RESULT_ITEM_ROUTE, delete(remove::<S>).patch(edit::<S>))
            .route(RESULT_TEXT_ROUTE, delete(remove_text::<S>))
            .layer(idempotency_layer()),
        sizes.comment,
    )
}

pub(crate) async fn dispatch_entry<S: WebApiState>(
    state: S,
    caller: CommentCaller,
    space: String,
    (entry, route): (String, EntryCommentRoute<'_>),
    request: Request,
) -> Result<Response, ApiProblem> {
    let (mut parts, body) = request.into_parts();
    let key = parts.extensions.get::<IdempotencyKey>().copied();
    let method = parts.method.clone();
    let comment = match route {
        EntryCommentRoute::Collection => None,
        EntryCommentRoute::Item(number) | EntryCommentRoute::Text(number) => parse_number(number),
    };
    let path = CommentsPath {
        space,
        entry: Some(entry),
        file: None,
        proposal: None,
        task: None,
        comment,
    };
    use EntryCommentRoute::{Collection, Item, Text};
    match (route, method) {
        (Collection, Method::GET | Method::HEAD) => {
            let page = PageQuery::from_request_parts(&mut parts, &state).await?;
            Ok(list(State(state), caller, ApiPath(path), page)
                .await?
                .into_response())
        }
        (Collection, Method::POST) => {
            let input = ApiJson::from_request(Request::from_parts(parts, body), &state).await?;
            add(State(state), caller, ApiPath(path), key, input).await
        }
        (Item(_), Method::PATCH | Method::DELETE) | (Text(_), Method::DELETE)
            if comment.is_none() =>
        {
            Err(ApiProblem::not_found())
        }
        (Item(_), Method::PATCH) => {
            let input = ApiJson::from_request(Request::from_parts(parts, body), &state).await?;
            edit(State(state), caller, ApiPath(path), key, input).await
        }
        (Item(_), Method::DELETE) => remove(State(state), caller, ApiPath(path), key).await,
        (Text(_), Method::DELETE) => {
            let input = ApiJson::from_request(Request::from_parts(parts, body), &state).await?;
            remove_text(State(state), caller, ApiPath(path), key, input).await
        }
        _ => Ok(method_refusal(
            parts.uri.path(),
            &parts.method,
            match route {
                Collection => "GET, HEAD, POST",
                Item(_) => "PATCH, DELETE",
                Text(_) => "DELETE",
            },
        )),
    }
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/comments",
    operation_id = "refuse_request_comments",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
    ),
    responses(
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "comment.not_offered", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn refuse_request<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<RequestCommentsPath>,
) -> Result<(), ApiProblem> {
    Err(
        refuse_request_comments(state.library(), &caller, &path.space, &path.request)
            .await
            .into(),
    )
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments",
    operation_id = "list_result_comments",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = CommentPage),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<CommentsPath>,
    page: PageQuery,
) -> Result<Json<CommentPage>, ApiProblem> {
    let page = PageOptions {
        page_size: u64::from(page.limit()),
        cursor: page.cursor().map(str::to_owned),
    };
    Ok(Json(
        list_comments(state.library(), &caller, path.target()?, page).await?,
    ))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments",
    operation_id = "add_result_comment",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = AddCommentRequest,
    responses(
        (status = 201, body = CommentResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only; comment.too_long", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "comment.not_offered; validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<CommentsPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<AddCommentRequest>,
) -> Result<Response, ApiProblem> {
    mutate(state.library(), &caller, &path, key, Mutation::Add(input)).await
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}",
    operation_id = "edit_result_comment",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("comment" = i64, Path, description = "The comment's number on the record"),
    ),
    request_body = EditCommentRequest,
    responses(
        (status = 200, body = CommentResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only; comment.not_author; comment.too_long", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "comment.text_removed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn edit<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<CommentsPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<EditCommentRequest>,
) -> Result<Response, ApiProblem> {
    mutate(state.library(), &caller, &path, key, Mutation::Edit(input)).await
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}",
    operation_id = "delete_result_comment",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("comment" = i64, Path, description = "The comment's number on the record"),
    ),
    responses(
        (status = 200, body = DeleteCommentResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only; comment.not_author", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<CommentsPath>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    mutate(state.library(), &caller, &path, key, Mutation::Delete).await
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text",
    operation_id = "remove_result_comment",
    request_body = RemoveCommentTextRequest,
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("comment" = i64, Path, description = "The comment's number on the record"),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    responses(
        (status = 200, body = RemoveCommentResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn remove_text<S: WebApiState>(
    State(state): State<S>,
    CommentCaller(caller): CommentCaller,
    ApiPath(path): ApiPath<CommentsPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<RemoveCommentTextRequest>,
) -> Result<Response, ApiProblem> {
    mutate(
        state.library(),
        &caller,
        &path,
        key,
        Mutation::RemoveText(input),
    )
    .await
}

async fn mutate(
    library: &LibraryState,
    caller: &Caller,
    path: &CommentsPath,
    key: Option<IdempotencyKey>,
    mutation: Mutation,
) -> Result<Response, ApiProblem> {
    let target = path.target()?;
    let (operation, method, route, status) = mutation.route(target);
    let call = CommentCall {
        target,
        operation,
        number: path.comment,
    };
    let expected = prepare_comment_call(library, caller, call).await?;
    // The slug can move to another space, so everything from here names the space by ID.
    let space = expected.space_id.to_string();
    let target = CommentTarget {
        space: &space,
        ..target
    };
    let call = CommentCall { target, ..call };
    if key.is_some() {
        authorize_repeat(library, caller, operation, CallTarget::Space(target.space)).await?;
    }
    let ids = [
        Some(expected.space_id),
        Some(expected.record_id),
        expected.comment_id,
    ]
    .into_iter()
    .flatten()
    .collect();
    let payload = (!matches!(mutation, Mutation::Delete)).then_some(&mutation);
    let keyed = keyed_write(caller, key, (method, route, ids), payload)?;
    let write_call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(target.space),
    };
    match write_once(library, write_call, async |write| {
        let (comment, erasure_entry_id) = apply(write, caller, call, mutation, &expected).await?;
        let id = comment
            .as_ref()
            .map(|comment| comment.comment.id)
            .or(expected.comment_id)
            .ok_or_else(|| anyhow::anyhow!("Missing comment outcome ID"))?;
        let outcome = RecordedOutcome::builder()
            .status(status.as_u16())
            .result_ids(vec![id])
            .erasure_entry_id(erasure_entry_id)
            .build();
        Ok::<_, ApiProblem>((response(status, operation, comment), outcome))
    })
    .await?
    {
        Written::First(response) => Ok(response),
        Written::Repeated(outcome) => replay_response(library, caller, call, status, outcome).await,
    }
}

async fn replay_response(
    library: &LibraryState,
    caller: &Caller,
    call: CommentCall<'_>,
    status: StatusCode,
    outcome: RecordedOutcome,
) -> Result<Response, ApiProblem> {
    let comment_id = outcome
        .result_ids
        .first()
        .copied()
        .ok_or_else(|| anyhow::anyhow!("Missing recorded comment ID"))?;
    let comment = replay_comment(
        library,
        caller,
        CommentReplay {
            target: call.target,
            operation: call.operation,
            comment_id,
        },
    )
    .await?;
    let comment = (call.operation != WriteOperation::DeleteComment).then_some(CommentResponse {
        outcome: "done",
        comment,
        removed: Vec::new(),
    });
    Ok(response(status, call.operation, comment))
}

async fn apply(
    write: &mut Write<'_>,
    caller: &Caller,
    call: CommentCall<'_>,
    mutation: Mutation,
    expected: &lorebay_core::CommentCallIds,
) -> Result<(Option<CommentResponse>, Option<Uuid>), ApiProblem> {
    let change = match mutation {
        Mutation::Add(input) => {
            add_comment(
                write,
                caller,
                call.target,
                NewComment {
                    body: input.body,
                    reply_to: input.reply_to,
                    version: input.version,
                },
                expected,
            )
            .await?
        }
        Mutation::Delete => {
            delete_comment(write, caller, call.target, expected).await?;
            return Ok((None, None));
        }
        Mutation::RemoveText(input) => {
            let result =
                remove_comment(write, caller, call.target, input.confirm, expected).await?;
            return Ok((
                Some(CommentResponse {
                    outcome: "done",
                    comment: result.comment,
                    removed: Vec::new(),
                }),
                result.erasure_entry_id,
            ));
        }
        Mutation::Edit(input) => {
            let number = call.number.ok_or_else(ApiProblem::not_found)?;
            edit_comment(
                write,
                caller,
                call.target,
                CommentEdit {
                    number,
                    body: input.body,
                },
                expected,
            )
            .await?
        }
    };
    Ok((
        Some(CommentResponse {
            outcome: "done",
            comment: change.comment,
            removed: change.removed,
        }),
        None,
    ))
}

fn comment_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_number(&value)
        .map(Some)
        .ok_or_else(|| de::Error::custom("Expected a positive comment number"))
}

fn parse_number(value: &str) -> Option<i64> {
    value.parse::<i64>().ok().filter(|number| *number > 0)
}

fn response(
    status: StatusCode,
    operation: WriteOperation,
    comment: Option<CommentResponse>,
) -> Response {
    match comment {
        Some(result) if operation == WriteOperation::RemoveComment => Json(RemoveCommentResponse {
            outcome: result.outcome,
            comment: result.comment,
        })
        .into_response(),
        Some(comment) => (status, Json(comment)).into_response(),
        None => Json(DeleteCommentResponse { outcome: "done" }).into_response(),
    }
}
