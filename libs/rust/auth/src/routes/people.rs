use std::collections::BTreeMap;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallerError, KnowledgeProposalVendor, Person, PrivateGoalsPreview, PrivateSpaceOwnersPreview,
    RemovalConfirmation, SpaceOwnersPreview, SpacePassingGoalPreview, TenantKind, read_namespace,
};
use lorebay_http::OutcomeResponse;
use lorebay_http::WriteOutcome;
use lorebay_http::{
    ApiTime, HttpLimits, IdempotencyError, IdempotencyKey, ProblemResponse, malformed,
    payload_too_large, present, server_internal, validation_failed,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{ErrorCode, InvalidField, PreviewItem, Problem, ProblemDocument};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::domain::caller::VerifiedCaller;
use crate::domain::people_admin::{
    self, OrgPersonChange as ChangePersonBody, PeopleError, PeopleTarget, PersonRemovalPreview,
    RemovePersonInput,
};
use crate::domain::stored::stored_id;
use crate::problem::{
    ACCESS_ROLE_NOT_ALLOWED, AuthProblem, PERSON_USERS_FILE, TENANT_PERSONAL_NAMESPACE, agent_only,
    api_time, confirm_removal_message, field_problem, internal, invalid_field,
    name_or_role_message, not_found, org_role_field_message, person_only, person_problem,
    personal_namespace_role_message, read_json, refused, tenant_problem,
};
use crate::{AuthState, OrgPersonError, OrgRole, messages};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonPath {
    namespace: String,
    person: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangePersonResponse {
    outcome: WriteOutcome,
    person: PersonResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonResponse {
    id: String,
    username: String,
    name: String,
    #[schema(required = true)]
    role: Option<String>,
    #[schema(required = true)]
    removed_at: Option<ApiTime>,
    #[schema(required = true)]
    left: Option<bool>,
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/people/{person}",
    operation_id = "change_person",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("person" = String, Path, description = "The person's ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same change"),
    ),
    request_body(
        content = Object,
        description = "Send at least one of name and role. Name is a nonempty string without leading or trailing whitespace. Role is admin or member in an org. A person's own org has no roles.",
    ),
    responses(
        (status = 200, body = ChangePersonResponse),
        (status = 202, description = "An agent asks its person to approve; nothing changes yet"),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_expired; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    key: Option<IdempotencyKey>,
    path: Result<Path<PersonPath>, PathRejection>,
    request: Request,
) -> Result<Response, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let person_id = stored_id(&path.person).ok_or_else(not_found)?;
    let object: Map<String, Value> = read_json(request, &state)
        .await
        .map_err(AuthProblem::into_problem)?;
    let body = validate_patch_body(object, namespace.kind)?;
    if caller.library_caller().is_agent() {
        let mut arguments = Map::new();
        arguments.insert("person".into(), json!(person_id));
        if let Some(name) = body.name {
            arguments.insert("name".into(), json!(name));
        }
        if let Some(role) = body.role {
            arguments.insert("role".into(), json!(role));
        }
        return lorebay_web_api::ask_for_change(
            &state.library,
            &caller.library_caller(),
            (
                "PATCH",
                None,
                key,
                "/v1/namespaces/{namespace}/people/{person}",
            ),
            vec![person_id],
            ("change_person", Value::Object(arguments)),
        )
        .await;
    }
    let caller = caller.person().map_err(|_| person_only())?;
    let target = PeopleTarget::builder()
        .namespace(namespace)
        .person_id(person_id)
        .key(key)
        .build();
    let changed = people_admin::change_person(&state, caller, target, body)
        .await
        .map_err(people_problem)?;
    let person = person_response(changed.person, changed.role)?;
    Ok((
        changed.status,
        Json(
            ChangePersonResponse::builder()
                .outcome(WriteOutcome::Done)
                .person(person)
                .build(),
        ),
    )
        .into_response())
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemovePersonRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    confirm: Option<bool>,
    #[serde(default)]
    confirmation: Option<String>,
    #[serde(default)]
    added_at: Option<ApiTime>,
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/people/{person}",
    operation_id = "remove_person",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("person" = String, Path, description = "The person's ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same removal; required when the server asks for a fresh sign-in"),
    ),
    request_body = Option<RemovePersonRequest>,
    responses(
        (
            status = 200,
            body = OutcomeResponse,
            headers(
                ("Lorebay-Namespace-Id" = String, description = "The resolved namespace ID"),
                ("Lorebay-Person-Id" = String, description = "The removed person's ID"),
            ),
        ),
        (status = 202, description = "An agent asks its person to approve; nothing changes yet"),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; session.fresh_sign_in_required; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.owner_required; person.membership_changed; person.users_file; request.preview_changed; tenant.personal_namespace; a refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed includes a preview (with each agent's vendor) when a person omits confirmation, or names Idempotency-Key when required; idempotency.key_expired; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn remove(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    key: Option<IdempotencyKey>,
    path: Result<Path<PersonPath>, PathRejection>,
    request: Request,
) -> Result<Response, ProblemResponse> {
    let Path(path) = path.map_err(|_| not_found())?;
    let namespace = read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(tenant_problem)?;
    let person_id = stored_id(&path.person).ok_or_else(not_found)?;
    let namespace_id = namespace.id.clone();
    let person_id_str = person_id.to_string();
    let body = read_remove_person_request(request, &state).await?;
    if caller.library_caller().is_agent() {
        if body.confirm.is_some() {
            return Err(validation_failed(vec![invalid_field(
                "confirm",
                "unknown",
                agent_only("An agent asks its person to approve; leave out confirm."),
            )])
            .into());
        }
        return lorebay_web_api::ask_for_change(
            &state.library,
            &caller.library_caller(),
            (
                "DELETE",
                None,
                key,
                "/v1/namespaces/{namespace}/people/{person}",
            ),
            vec![person_id],
            ("remove_person", json!({"person":person_id})),
        )
        .await;
    }
    let caller = caller.person().map_err(|_| person_only())?;
    let target = PeopleTarget::builder()
        .namespace(namespace)
        .person_id(person_id)
        .key(key)
        .build();
    let input = RemovePersonInput::builder()
        .confirm(RemovalConfirmation::from_wire(
            body.confirm,
            body.confirmation.clone(),
        ))
        .wire_confirm(body.confirm.unwrap_or_default())
        .wire_confirmation(body.confirmation)
        .added_at(body.added_at.map(|time| time.0.timestamp_millis()))
        .build();
    match people_admin::remove_person(&state, caller, target, input).await {
        Ok(status) => Ok(removal_done_response(status, &namespace_id, &person_id_str)),
        Err(PeopleError::ConfirmPreview(preview)) => Ok(confirmation_response(*preview)),
        Err(PeopleError::PreviewChanged(preview)) => Ok(preview_changed_response(*preview)),
        Err(error) => Err(people_problem(error)),
    }
}

fn removal_done_response(status: StatusCode, namespace_id: &str, person_id: &str) -> Response {
    let Ok(ns_header) = HeaderValue::from_str(namespace_id) else {
        return ProblemResponse::from(server_internal()).into_response();
    };
    let Ok(person_header) = HeaderValue::from_str(person_id) else {
        return ProblemResponse::from(server_internal()).into_response();
    };
    (
        status,
        [
            ("Lorebay-Namespace-Id", ns_header),
            ("Lorebay-Person-Id", person_header),
        ],
        Json(OutcomeResponse::done()),
    )
        .into_response()
}

async fn read_remove_person_request(
    mut request: Request,
    state: &AuthState,
) -> Result<RemovePersonRequest, ProblemResponse> {
    let headers = request.headers().clone();
    let limits = HttpLimits::of(request.extensions());
    DefaultBodyLimit::max(limits.body_limit).apply(&mut request);
    let bytes = Bytes::from_request(request, state).await.map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            payload_too_large(limits.body_limit)
        } else {
            malformed()
        }
    })?;
    if bytes.is_empty() {
        return Ok(RemovePersonRequest::default());
    }
    let mut request = Request::new(Body::from(bytes));
    *request.headers_mut() = headers;
    request.extensions_mut().insert(limits);
    let body: Value = read_json(request, state)
        .await
        .map_err(AuthProblem::into_problem)?;
    if !body.is_object() {
        return Err(validation_failed(vec![invalid_field(
            "confirm",
            "invalid",
            message!(messages, "auth-validation-failed-json-object"),
        )])
        .into());
    }
    serde_json::from_value(body).map_err(|error| {
        #[expect(clippy::disallowed_methods, reason = "the parser's own words")]
        let detail = Message::verbatim(error.to_string());
        validation_failed(vec![invalid_field("confirm", "invalid", detail)]).into()
    })
}

fn confirmation_response(preview: PersonRemovalPreview) -> Response {
    let mut problem = validation_failed(vec![invalid_field(
        "confirm",
        "required",
        confirm_removal_message(),
    )]);
    problem.confirmation = Some(preview.confirmation.clone());
    problem.preview = Some(render_removal_preview(preview));
    (
        [(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        )],
        ProblemResponse::from(problem),
    )
        .into_response()
}

fn preview_changed_response(preview: PersonRemovalPreview) -> Response {
    let mut problem = Problem::builder()
        .code(ErrorCode {
            code: "request.preview_changed",
            status: 409,
            title: "Preview changed",
            exit_code: 1,
        })
        .detail(lorebay_core::preview_changed_message())
        .build();
    problem.confirmation = Some(preview.confirmation.clone());
    problem.preview = Some(render_removal_preview(preview));
    (
        [(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        )],
        ProblemResponse::from(problem),
    )
        .into_response()
}

fn render_removal_preview(preview: PersonRemovalPreview) -> Vec<PreviewItem> {
    let mut items = vec![PreviewItem::Line(preview.access_line())];
    let PersonRemovalPreview {
        departure,
        vendors,
        cli_sign_ins,
        server,
        ..
    } = preview;
    let slugs = &departure.visible_space_slugs;
    items.extend(
        departure
            .agents
            .into_iter()
            .map(|agent| agent_preview(agent, &vendors, slugs)),
    );
    if let Some(work) = departure.private_work {
        items.push(private_work_preview(work));
    }
    items.extend(request_preview_items(
        departure.withdrawn_requests,
        departure.passing_requests,
        departure.private_requests,
        departure.outside_requests,
        slugs,
    ));
    items.extend(goal_preview_items(
        departure.passing_goals,
        departure.private_goals,
        slugs,
    ));
    items.extend(
        departure
            .space_owners
            .into_iter()
            .map(|space| space_owners_preview(space, slugs)),
    );
    if let Some(private) = departure.private_space_owners {
        items.push(private_space_owners_preview(private));
    }
    if cli_sign_ins > 0 {
        items.push(record(
            "credentials",
            [("cli_sign_ins", json!(cli_sign_ins))],
        ));
    }
    items.extend(server.lines.into_iter().map(PreviewItem::Line));
    if let Some(refusal) = server.refusal {
        items.push(refusal.preview_item());
    }
    items
}

fn private_space_owners_preview(private: PrivateSpaceOwnersPreview) -> PreviewItem {
    let mut fields = BTreeMap::from([
        ("kind".into(), json!("private_space_owners")),
        ("spaces".into(), json!(private.spaces)),
        ("yours".into(), json!(private.yours)),
    ]);
    for (name, count) in [
        ("access_for_you", private.access_for_you),
        ("access_for_others", private.access_for_others),
    ] {
        if count > 0 {
            fields.insert(name.to_owned(), json!(count));
        }
    }
    PreviewItem::Record(fields)
}

fn request_preview_items(
    withdrawn: Vec<lorebay_core::SpaceWithdrawnRequestsPreview>,
    passing: Vec<lorebay_core::SpacePassingRequestsPreview>,
    private: Option<lorebay_core::PrivateRequestsPreview>,
    outside: u64,
    slugs: &BTreeMap<String, String>,
) -> Vec<PreviewItem> {
    let mut items: Vec<_> = withdrawn
        .into_iter()
        .map(|group| {
            record(
                "withdrawn_requests",
                [
                    ("space_id", json!(group.space_id)),
                    ("space_name", json!(group.space_name)),
                    (
                        "space_slug",
                        json!(group.space_id.as_ref().and_then(|id| slugs.get(id))),
                    ),
                    ("count", json!(group.count)),
                    (
                        "requests",
                        json!(
                            people_admin::named_requests(&group.requests, slugs)
                                .collect::<Vec<_>>()
                        ),
                    ),
                ],
            )
        })
        .collect();
    items.extend(passing.into_iter().map(|group| {
        record(
            "requests",
            [
                ("space_id", json!(group.space_id)),
                ("space_name", json!(group.space_name)),
                ("space_slug", json!(slugs.get(&group.space_id))),
                ("count", json!(group.count)),
                (
                    "recipient",
                    json!(group.recipient.map(|person| json!({
                        "id": person.id,
                        "username": person.username,
                        "name": person.name,
                    }))),
                ),
            ],
        )
    }));
    if let Some(requests) = private {
        items.push(record(
            "private_requests",
            [
                ("count", json!(requests.count)),
                ("unassigned", json!(requests.unassigned)),
                ("spaces", json!(requests.spaces)),
            ],
        ));
    }
    if outside > 0 {
        items.push(record("outside_requests", [("count", json!(outside))]));
    }
    items
}

fn goal_preview_items(
    passing: Vec<SpacePassingGoalPreview>,
    private: Option<PrivateGoalsPreview>,
    slugs: &BTreeMap<String, String>,
) -> Vec<PreviewItem> {
    let mut items: Vec<_> = passing
        .into_iter()
        .map(|goal| {
            record(
                "goal",
                [
                    ("space_id", json!(goal.space_id)),
                    ("space_name", json!(goal.space_name)),
                    ("space_slug", json!(slugs.get(&goal.space_id))),
                    ("goal_id", json!(goal.goal_id)),
                    ("key", json!(goal.key)),
                    ("title", json!(goal.title)),
                    (
                        "recipient",
                        json!({
                            "id": goal.recipient.id,
                            "username": goal.recipient.username,
                            "name": goal.recipient.name,
                        }),
                    ),
                ],
            )
        })
        .collect();
    if let Some(goals) = private {
        items.push(record(
            "private_goals",
            [
                ("goals", json!(goals.goals)),
                ("spaces", json!(goals.spaces)),
            ],
        ));
    }
    items
}

fn space_owners_preview(
    space: SpaceOwnersPreview,
    slugs: &BTreeMap<String, String>,
) -> PreviewItem {
    let owners: Vec<_> = space
        .owners
        .into_iter()
        .map(|person| json!({"id": person.id, "username": person.username, "name": person.name}))
        .collect();
    record(
        "space_owners",
        [
            ("space_id", json!(space.space_id)),
            ("space_name", json!(space.space_name)),
            ("space_slug", json!(slugs.get(&space.space_id))),
            ("owners", json!(owners)),
            ("private", json!(space.private)),
            ("gains_access", json!(space.gains_access)),
            ("gaining_owner_ids", json!(space.gaining_owner_ids)),
        ],
    )
}

fn agent_preview(
    agent: lorebay_core::AgentRemovalPreview,
    vendors: &BTreeMap<String, KnowledgeProposalVendor>,
    slugs: &BTreeMap<String, String>,
) -> PreviewItem {
    let vendor = vendors.get(&agent.agent_id);
    let mut withdrawn = people_admin::named_agent_work(&agent.withdrawn_requests, slugs);
    withdrawn.extend(people_admin::named_requests(
        &agent.outside_withdrawn_requests,
        slugs,
    ));
    record(
        "agent",
        [
            ("agent_id", json!(agent.agent_id)),
            ("agent_name", json!(agent.agent_name)),
            ("vendor", json!(vendor)),
            ("tasks_canceled", json!(agent.tasks_canceled)),
            (
                "planned_tasks_returned",
                json!(agent.planned_tasks_returned),
            ),
            ("requests_withdrawn", json!(agent.requests_withdrawn)),
            ("goals_released", json!(agent.goals_released)),
            (
                "canceled_tasks",
                json!(people_admin::named_agent_work(&agent.canceled_tasks, slugs)),
            ),
            (
                "returned_tasks",
                json!(people_admin::named_agent_work(&agent.returned_tasks, slugs)),
            ),
            (
                "released_goals",
                json!(people_admin::named_agent_work(&agent.released_goals, slugs)),
            ),
            ("withdrawn_requests", json!(withdrawn)),
        ],
    )
}

fn private_work_preview(work: lorebay_core::PrivateAgentWorkPreview) -> PreviewItem {
    record(
        "private_tasks",
        [
            ("tasks_canceled", json!(work.tasks_canceled)),
            ("planned_tasks_returned", json!(work.planned_tasks_returned)),
            ("requests_withdrawn", json!(work.requests_withdrawn)),
            ("goals_released", json!(work.goals_released)),
            ("spaces", json!(work.spaces)),
        ],
    )
}

fn record<const N: usize>(kind: &str, fields: [(&str, Value); N]) -> PreviewItem {
    PreviewItem::Record(
        fields
            .into_iter()
            .chain([("kind", json!(kind))])
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

pub(crate) const PERSON_MEMBERSHIP_CHANGED: ErrorCode = ErrorCode {
    code: "person.membership_changed",
    status: 409,
    title: "Membership changed",
    exit_code: 1,
};

fn validate_patch_body(
    object: Map<String, Value>,
    kind: TenantKind,
) -> Result<ChangePersonBody, ProblemResponse> {
    if object.is_empty() {
        return Err(validation_failed(vec![invalid_field(
            "body",
            "invalid",
            name_or_role_message(),
        )])
        .into());
    }
    let mut name = None;
    let mut role = None;
    let mut errors = Vec::new();
    for (field, value) in object {
        match field.as_str() {
            "name" => match parse_name(&value) {
                Ok(parsed) => name = Some(parsed),
                Err(error) => errors.push(error),
            },
            "role" => match parse_role(&value, kind) {
                Ok(parsed) => role = Some(parsed),
                Err(error) => errors.push(error),
            },
            _ => errors.push(invalid_field(
                field.clone(),
                "unknown",
                message!(
                    messages,
                    "auth-validation-failed-field-unrecognized",
                    field = MessageValue::Text(field)
                ),
            )),
        }
    }
    if errors.is_empty() {
        Ok(ChangePersonBody::builder().name(name).role(role).build())
    } else {
        Err(validation_failed(errors).into())
    }
}

fn parse_name(value: &Value) -> Result<String, InvalidField> {
    let Some(name) = value.as_str() else {
        return Err(invalid_field(
            "name",
            "invalid",
            message!(messages, "auth-validation-failed-name-string"),
        ));
    };
    people_admin::validate_person_name(name)
        .map_err(|error| invalid_field("name", "invalid", error.message()))?;
    Ok(name.to_owned())
}

fn parse_role(value: &Value, kind: TenantKind) -> Result<OrgRole, InvalidField> {
    if kind == TenantKind::Personal {
        return Err(invalid_field(
            "role",
            "invalid",
            personal_namespace_role_message(),
        ));
    }
    match value.as_str() {
        Some("admin") => Ok(OrgRole::Admin),
        Some("member") => Ok(OrgRole::Member),
        _ => Err(invalid_field("role", "invalid", org_role_field_message())),
    }
}

pub(super) fn person_response(
    person: Person,
    role: Option<String>,
) -> Result<PersonResponse, ProblemResponse> {
    Ok(PersonResponse::builder()
        .id(person.id)
        .username(person.username)
        .name(person.name)
        .role(role)
        .removed_at(optional_time(person.removed_at)?)
        .left(person.removed_at.map(|_| person.left))
        .build())
}

pub(super) fn required_time(millis: i64) -> Result<ApiTime, ProblemResponse> {
    api_time(millis).ok_or_else(|| ProblemResponse::from(server_internal()))
}

pub(super) fn optional_time(millis: Option<i64>) -> Result<Option<ApiTime>, ProblemResponse> {
    millis.map(required_time).transpose()
}

fn people_problem(error: PeopleError) -> ProblemResponse {
    match error {
        PeopleError::Change(error) => org_person_problem(error),
        PeopleError::ConfirmPreview(_) | PeopleError::PreviewChanged(_) => server_internal().into(),
        PeopleError::Caller(CallerError::PersonRequired) => person_only(),
        PeopleError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        PeopleError::Caller(
            error @ (CallerError::FreshSignInRequired { .. }
            | CallerError::CliConfirmationReplaced { .. }),
        ) => AuthProblem::from(error).into_problem().into(),
        PeopleError::Caller(other) => internal(&other, "people write"),
        PeopleError::Database(error) => internal(&error, "people write"),
        PeopleError::Idempotency(IdempotencyError::Database(error)) => {
            internal(&error, "people idempotency")
        }
        PeopleError::Idempotency(error) => error.into(),
        PeopleError::Internal(error) => internal(error.as_ref(), "people write"),
        PeopleError::MembershipChanged => Problem::builder()
            .code(PERSON_MEMBERSHIP_CHANGED)
            .detail(error.message())
            .build()
            .into(),
        PeopleError::MissingKey => {
            field_problem("Idempotency-Key", "required", error.message()).into()
        }
        PeopleError::NotFound => not_found(),
        PeopleError::Person(error) => person_problem(error),
        PeopleError::PersonalNamespace { .. } => Problem::builder()
            .code(TENANT_PERSONAL_NAMESPACE)
            .detail(error.message())
            .build()
            .into(),
        PeopleError::UsersFile { .. } => Problem::builder()
            .code(PERSON_USERS_FILE)
            .detail(error.message())
            .build()
            .into(),
    }
}

fn org_person_problem(error: OrgPersonError) -> ProblemResponse {
    match error {
        OrgPersonError::AccountDeleted => CallerError::AccountDeleted.problem().into(),
        OrgPersonError::AccountStopped => CallerError::AccountStopped.problem().into(),
        OrgPersonError::Caller(error) => people_problem(PeopleError::Caller(error)),
        OrgPersonError::Database(error) => internal(&error, "people write"),
        OrgPersonError::Internal(error) => internal(error.as_ref(), "people write"),
        OrgPersonError::InvalidChange { field, detail } => {
            validation_failed(vec![invalid_field(field, "invalid", detail)]).into()
        }
        OrgPersonError::NotFound => not_found(),
        OrgPersonError::Person(error) => person_problem(error),
        OrgPersonError::PersonalNamespaceRole => {
            validation_failed(vec![invalid_field("role", "invalid", error.message())]).into()
        }
        OrgPersonError::RoleNotAllowed { .. } => Problem::builder()
            .code(ACCESS_ROLE_NOT_ALLOWED)
            .detail(error.message())
            .build()
            .into(),
    }
}
