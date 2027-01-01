use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::{
    Caller, FoundLink, KnowledgeProposalVendor, LinkKind, LinkReadError, NamespaceIdentity,
    TenantError, VendorMark, find_link, goal_link_error, goal_link_json, read_browser_link,
    read_goal_link, read_item_link, read_namespace, read_request_link, read_space_link,
    request_link_json, space_link_json, valid_link_token,
};
use lorebay_http::WriteOutcome;
use lorebay_http::{IdempotencyCaller, IdempotencyKey, KeyedWrite, RouteCall};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::{Secret, parse_file_version, positive_link_number, unix_millis};
use sea_orm::TransactionTrait;
use serde::{Deserialize, Serialize};
use std::error::Error as StdError;
use std::slice::from_ref;
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::access::{linked_person, person_in_tenant, reads_only, tenant_kind};
use crate::domain::agents::is_unattended_run;
use crate::domain::authorization::{
    self, AuthorizationDecision, AuthorizationError, AuthorizationInput, AuthorizationTarget,
    CLI_CLIENT_ID, SignInRequestDetails,
};
use crate::domain::caller::VerifiedCaller;
use crate::domain::client_document::document_host;
use crate::domain::named_agents::{
    self, HandOffDecisionError, HandOffDecisionInput, HandOffRefusal, NamedAgentError,
};
use crate::domain::oauth_tool_name;
use crate::domain::stored::wire_time;
use crate::entity::hand_off;
use crate::entity::{agent, agent_sign_in, oauth_client};
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, internal_problem, not_found_problem, read_json};
use crate::repository::hand_off::{
    DELETE_ACCOUNT_HAND_OFF_DECISION, HandOffRepository, STEP_UP_HAND_OFF_KIND,
};

#[derive(Clone, Debug, Deserialize, IntoParams, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct AuthorizationRequest {
    /// The registered client ID, or the `https` address of the app's metadata document.
    client_id: String,
    /// A redirect URI registered for the client.
    redirect_uri: String,
    /// The response type, `code`.
    response_type: String,
    /// The unpadded base64url-encoded SHA-256 proof key challenge.
    #[param(required = true)]
    #[schema(required = true, nullable = false)]
    code_challenge: Option<String>,
    /// The proof key challenge method, `S256`.
    #[param(required = true)]
    #[schema(required = true, nullable = false)]
    code_challenge_method: Option<String>,
    /// The client value to send back in the redirect.
    state: Option<String>,
    /// The namespace's MCP address, when the client names one.
    resource: Option<String>,
}

impl AuthorizationRequest {
    fn validate(self) -> Result<AuthorizationInput, AuthProblem> {
        if self.client_id.is_empty() {
            return Err(invalid_parameter("client_id"));
        }
        if self.client_id == CLI_CLIENT_ID {
            let detail = message!(messages, "auth-validation-failed-device-code-client");
            return Err(field_problem("client_id", "unauthorized_client", detail).into());
        }
        if Url::parse(&self.redirect_uri).is_err() || self.redirect_uri.trim() != self.redirect_uri
        {
            return Err(invalid_parameter("redirect_uri"));
        }
        if self.response_type != "code" {
            return Err(invalid_parameter("response_type"));
        }
        let challenge = self
            .code_challenge
            .ok_or_else(|| invalid_parameter("code_challenge"))?;
        if URL_SAFE_NO_PAD
            .decode(&challenge)
            .map_or(true, |bytes| bytes.len() != 32)
        {
            return Err(invalid_parameter("code_challenge"));
        }
        if self.code_challenge_method.as_deref() != Some("S256") {
            return Err(invalid_parameter("code_challenge_method"));
        }
        Ok(AuthorizationInput::builder()
            .client_id(self.client_id)
            .redirect_uri(self.redirect_uri)
            .code_challenge(challenge)
            .state(self.state)
            .resource(self.resource)
            .build())
    }
}

#[utoipa::path(
    get,
    path = "/v1/me/sign-in-requests/authorize",
    operation_id = "get_sign_in_request",
    params(AuthorizationRequest),
    responses(
        (status = 200, body = SignInRequestResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = Object, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; sign_in.wrong_account", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic, including other malformed authorization parameters and a slug that isn't the organization's", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed, for a resource that isn't an MCP address; sign_in.app_refused, with its cause and the document's host", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.too_many_app_checks. retry_at gives the time to try again.", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn get_sign_in_request(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    query: Result<Query<AuthorizationRequest>, QueryRejection>,
) -> Result<Response, AuthProblem> {
    let Query(request) = query.map_err(|_| not_found_problem())?;
    let input = request.validate().map_err(|_| not_found_problem())?;
    let details = authorization::read_sign_in_request(&state, caller.account_id, &input)
        .await
        .map_err(|error| match error {
            AuthorizationError::InvalidParameter(_) => not_found_problem().into(),
            other => AuthProblem::from(other),
        })?;
    Ok((
        no_store_headers(),
        Json(SignInRequestResponse::from(details)),
    )
        .into_response())
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/sign-ins",
    operation_id = "create_sign_in",
    description = "The resource, when given, must resolve to the namespace in the path.",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = SignInDecisionRequest,
    responses(
        (status = 200, description = "Sign-in canceled", body = SignInDecisionResponse),
        (status = 201, description = "Sign-in authorized", body = SignInDecisionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "agent_sign_in.too_many; a refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; sign_in.wrong_account; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "sign_in.already_used", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; sign_in.app_refused; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent_sign_in.too_many_connects", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create_sign_in(
    State(state): State<AuthState>,
    account: SignedInAccount,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let person = caller.person()?;
    let Path(namespace) = path.map_err(|_| not_found_problem())?;
    let tenant = match read_namespace(&state.library, &caller.library_caller(), &namespace).await {
        Ok(tenant) => tenant,
        Err(TenantError::NotFound) => {
            return Err(refuse_namespace(&state, &caller, account.account_id, request).await);
        }
        Err(error) => return Err(error.into()),
    };
    let key = request.extensions().get::<IdempotencyKey>().copied();
    let request: SignInDecisionRequest = read_json(request, &state).await?;
    let keyed =
        sign_in_key(&state, person, &tenant.id, &request, key).map_err(AuthProblem::from)?;
    let authorization = match &request.request {
        SignInRequestInput::Authorization(input) => input.clone(),
        SignInRequestInput::HandOff(request_id) => {
            return decide_link_request(
                &state,
                &caller,
                (&tenant.id, request_id),
                &request,
                keyed.as_ref(),
            )
            .await;
        }
    };
    let mut input = authorization.validate()?;
    input.expected_tenant = Some(tenant.id);
    input.posts = request.posts;
    let decision = match request.decision {
        SignInDecision::Cancel => AuthorizationDecision::Decline,
        SignInDecision::Connect => AuthorizationDecision::Approve,
    };
    let outcome =
        authorization::decide_authorization(&state, &caller, input, decision, keyed.as_ref())
            .await?;
    Ok((
        decision_status(outcome.decision),
        no_store_headers(),
        Json(
            SignInDecisionResponse::builder()
                .outcome(WriteOutcome::Done)
                .redirect(outcome.redirect)
                .build(),
        ),
    )
        .into_response())
}

/// A sign-in request for another account or organization names the signed-in account, where any other request stays not found.
async fn refuse_namespace(
    state: &AuthState,
    caller: &VerifiedCaller,
    account_id: Uuid,
    request: Request,
) -> AuthProblem {
    let Ok(input) = read_json::<SignInDecisionRequest>(request, state).await else {
        return not_found_problem().into();
    };
    match input.request {
        SignInRequestInput::HandOff(request_id) => {
            match named_agents::hand_off_refusal(state, caller, &request_id, None).await {
                Ok(Some(HandOffRefusal::WrongAccount(error))) => error.into(),
                Ok(Some(HandOffRefusal::AlreadyUsed) | None) => not_found_problem().into(),
                Err(error) => error.into(),
            }
        }
        SignInRequestInput::Authorization(input) => {
            // A malformed request stays not found, as it is when read.
            let Some(resource) = input.validate().ok().and_then(|input| input.resource) else {
                return not_found_problem().into();
            };
            match authorization::check_resource_account(state, account_id, &resource).await {
                Ok(()) | Err(AuthorizationError::InvalidTarget) => not_found_problem().into(),
                Err(error) => error.into(),
            }
        }
    }
}

fn sign_in_key(
    state: &AuthState,
    person: &crate::PersonCaller,
    tenant_id: &str,
    request: &SignInDecisionRequest,
    key: Option<IdempotencyKey>,
) -> Result<Option<KeyedWrite>, AuthorizationError> {
    let Some(key) = key else {
        return Ok(None);
    };
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/sign-ins")
        .tenant_id(Some(
            Uuid::parse_str(tenant_id).map_err(anyhow::Error::from)?,
        ))
        .object_ids(Vec::new())
        .build();
    let caller = IdempotencyCaller::Account(
        Uuid::parse_str(&person.account_id).map_err(anyhow::Error::from)?,
    );
    Ok(Some(named_agents::build_keyed_write(
        caller,
        request,
        key,
        call,
        state.clock.now(),
    )?))
}

fn decision_status(decision: AuthorizationDecision) -> StatusCode {
    match decision {
        AuthorizationDecision::Approve => StatusCode::CREATED,
        AuthorizationDecision::Decline => StatusCode::OK,
    }
}

fn invalid_parameter(field: &str) -> AuthProblem {
    let detail = message!(messages, "auth-validation-failed-authorization-parameter");
    field_problem(field, "invalid", detail).into()
}

async fn decide_link_request(
    state: &AuthState,
    caller: &VerifiedCaller,
    (tenant_id, request_id): (&str, &str),
    request: &SignInDecisionRequest,
    keyed: Option<&KeyedWrite>,
) -> Result<Response, AuthProblem> {
    let decision = match request.decision {
        SignInDecision::Cancel => AuthorizationDecision::Decline,
        SignInDecision::Connect => AuthorizationDecision::Approve,
    };
    let (sign_in_id, answer) = match named_agents::decide_hand_off_keyed(
        state,
        caller,
        HandOffDecisionInput::builder()
            .token(request_id)
            .tenant_id(tenant_id)
            .agent(request.agent.as_deref())
            .name(request.name.as_deref())
            .posts(request.posts)
            .decision(decision)
            .keyed(keyed)
            .build(),
    )
    .await
    {
        Ok(pair) => pair,
        Err(HandOffDecisionError::Named(NamedAgentError::NotFound)) => {
            return Err(
                match named_agents::hand_off_refusal(state, caller, request_id, Some(tenant_id))
                    .await?
                {
                    Some(HandOffRefusal::WrongAccount(error)) => error.into(),
                    Some(HandOffRefusal::AlreadyUsed) => AuthProblem::already_used(),
                    None => super::agents::named_problem(NamedAgentError::NotFound),
                },
            );
        }
        Err(HandOffDecisionError::FixedPosts) => {
            let detail = message!(messages, "auth-validation-failed-posts-connection");
            return Err(field_problem("posts", "fixed", detail).into());
        }
        Err(HandOffDecisionError::Named(error)) => return Err(super::agents::named_problem(error)),
    };
    Ok((
        decision_status(decision),
        no_store_headers(),
        Json(serde_json::json!({"outcome":"done","sign_in":{"id":sign_in_id},"join":answer})),
    )
        .into_response())
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
enum SignInRequestInput {
    Authorization(AuthorizationRequest),
    HandOff(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInDecisionRequest {
    request: SignInRequestInput,
    agent: Option<String>,
    name: Option<String>,
    decision: SignInDecision,
    /// Whether the agent posts. Required for `connect` unless the registration declared `true`, or `false` with a `verified` mark.
    posts: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SignInDecision {
    Cancel,
    Connect,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInDecisionResponse {
    outcome: WriteOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    redirect: Option<Secret<String>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInRequestResponse {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<AgentResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sign_in: Option<ExistingToolResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    tool: ToolResponse,
    person: PersonResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    tenant: Option<NamespaceIdentity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    namespaces: Option<Vec<SignInNamespaceResponse>>,
    read_only: bool,
    posts: bool,
    #[schema(required = true)]
    posts_set_by: Option<&'static str>,
    #[schema(required = true)]
    data_terms: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ToolResponse {
    name: String,
    /// The supplied name when the display name is replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    reported_name: Option<String>,
    #[schema(required = true)]
    software_id: Option<String>,
    #[schema(required = true)]
    version: Option<String>,
    vendor: VendorResponse,
    /// The host of the app's metadata document, when it describes itself in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    document_host: Option<String>,
    /// The redirect address the server checked for the sign-in, in the server's own form.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    redirect_uri: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct VendorResponse {
    #[schema(required = true)]
    code: Option<String>,
    name: String,
    strength: String,
}

impl From<VendorMark> for VendorResponse {
    fn from(vendor: VendorMark) -> Self {
        Self::builder()
            .code(vendor.code.map(str::to_owned))
            .name(oauth_tool_name(&vendor.name))
            .strength(vendor.strength.as_str().to_owned())
            .build()
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SignInPersonResponse)]
struct PersonResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ExistingToolResponse {
    id: String,
    name: String,
    /// The supplied name when the display name is replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    reported_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[schema(as = SignInAgentResponse)]
struct AgentResponse {
    id: String,
    name: String,
    /// The tool the agent already uses, present only for `second_sign_in`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    vendor: Option<KnowledgeProposalVendor>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInNamespaceResponse {
    #[serde(flatten)]
    namespace: NamespaceIdentity,
    read_only: bool,
}

fn in_server_form(redirect_uri: String) -> String {
    Url::parse(&redirect_uri).map_or(redirect_uri, String::from)
}

impl From<SignInRequestDetails> for SignInRequestResponse {
    fn from(details: SignInRequestDetails) -> Self {
        let reported_name = details.authorization.client_name;
        let name = oauth_tool_name(&reported_name).to_owned();
        let reported_name = (name != reported_name).then_some(reported_name);
        let posts = details.authorization.posts;
        let data_terms = details.authorization.vendor.data_terms;
        // Without a named org, each entry of `namespaces` answers for itself.
        let read_only =
            matches!(details.target, AuthorizationTarget::Tenant(_)) && reads_only(&details.person);
        let (tenant, namespaces) = match details.target {
            AuthorizationTarget::Tenant(tenant) => (Some(tenant), None),
            AuthorizationTarget::Namespaces(namespaces) => (
                None,
                Some(
                    namespaces
                        .into_iter()
                        .map(|(namespace, read_only)| SignInNamespaceResponse {
                            namespace,
                            read_only,
                        })
                        .collect(),
                ),
            ),
        };
        Self::builder()
            .kind("first_sign_in")
            .agent(None)
            .sign_in(None)
            .name(None)
            .tool(
                ToolResponse::builder()
                    .name(name)
                    .reported_name(reported_name)
                    .software_id(details.authorization.software_id)
                    .version(details.authorization.software_version)
                    .vendor(VendorResponse::from(details.authorization.vendor))
                    .document_host(details.authorization.document_host)
                    .redirect_uri(in_server_form(details.authorization.redirect_uri))
                    .build(),
            )
            .person(
                PersonResponse::builder()
                    .id(details.person.id)
                    .name(details.person.name)
                    .build(),
            )
            .tenant(tenant)
            .namespaces(namespaces)
            .read_only(read_only)
            .posts(posts.unwrap_or(false))
            .posts_set_by(posts.map(|_| "tool"))
            .data_terms(data_terms)
            .build()
    }
}

#[utoipa::path(
    get,
    path = "/v1/me/sign-in-requests/{request}",
    operation_id = "get_hand_off_request",
    params(("request" = String, Path)),
    responses(
        (status = 200, body = SignInRequestResponse),
        (status = 403, description = "caller.browser_only; sign_in.wrong_account", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "sign_in.already_used", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn get_hand_off_request(
    State(state): State<AuthState>,
    _: SignedInAccount,
    caller: VerifiedCaller,
    Path(request): Path<String>,
) -> Result<Response, AuthProblem> {
    let row = match named_agents::resolve_hand_off(&state, &caller, &request).await {
        Ok(row) => row,
        Err(NamedAgentError::NotFound) => {
            return Err(
                match named_agents::hand_off_refusal(&state, &caller, &request, None).await? {
                    Some(HandOffRefusal::WrongAccount(error)) => error.into(),
                    Some(HandOffRefusal::AlreadyUsed) => AuthProblem::already_used(),
                    None => super::agents::named_problem(NamedAgentError::NotFound),
                },
            );
        }
        Err(error) => return Err(super::agents::named_problem(error)),
    };
    let response = hand_off_response(&state, &row).await?;
    Ok((no_store_headers(), Json(response)).into_response())
}

async fn hand_off_response(
    state: &AuthState,
    row: &hand_off::Model,
) -> Result<SignInRequestResponse, AuthProblem> {
    let tenant_uuid = row.tenant_id.ok_or_else(not_found_problem)?;
    let transaction = state
        .database
        .connection()
        .begin()
        .await
        .map_err(|error| internal_problem(&error, "consent read"))?;
    let (sign_in, client) = hand_off_sign_in(&transaction, tenant_uuid, row).await?;
    let tenant_id = tenant_uuid.to_string();
    let tenant = lorebay_core::tenants_by_id(&transaction, from_ref(&tenant_id))
        .await?
        .remove(&tenant_id)
        .ok_or_else(not_found_problem)?;
    let person = linked_person(&transaction, row.account_id, &tenant_id)
        .await?
        .ok_or_else(not_found_problem)?;
    let carried = named_agents::carried_agents(&transaction, tenant_uuid, sign_in.id)
        .await
        .map_err(super::agents::named_problem)?;
    let named = if row.decision == "second_sign_in" {
        let agent = row.agent_id.ok_or_else(not_found_problem)?;
        crate::repository::agent::AgentRepository::builder()
            .connection(&transaction)
            .build()
            .by_ids(tenant_uuid, &[agent])
            .await
            .map_err(|error| internal_problem(&error, "consent agent"))?
            .into_iter()
            .next()
    } else {
        carried
            .into_iter()
            .find(|agent| agent.disconnected_at.is_none())
    }
    .ok_or_else(not_found_problem)?;
    let existing_tool =
        hand_off_existing_tool(state, &transaction, (tenant_uuid, sign_in.id), row, &named).await?;
    let agent = hand_off_agent(state, &transaction, tenant_uuid, row, named).await?;
    let kind = tenant_kind(&transaction, &tenant_id)
        .await
        .map_err(|error| internal_problem(&error, "consent namespace"))?;
    transaction
        .commit()
        .await
        .map_err(|error| internal_problem(&error, "consent read finish"))?;
    Ok(hand_off_details(
        row,
        (sign_in, client),
        (NamespaceIdentity::new(kind, tenant), person),
        agent,
        existing_tool,
    ))
}

async fn hand_off_sign_in(
    transaction: &sea_orm::DatabaseTransaction,
    tenant_id: uuid::Uuid,
    row: &hand_off::Model,
) -> Result<(agent_sign_in::Model, Option<oauth_client::Model>), AuthProblem> {
    let agent_sign_in_id = row.agent_sign_in_id.ok_or_else(not_found_problem)?;
    let found = crate::repository::agent_sign_in::AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant_id, &[agent_sign_in_id])
        .await
        .map_err(|error| internal_problem(&error, "consent read"))?
        .into_iter()
        .find(|(connection, _)| connection.ended_at.is_none())
        .ok_or_else(not_found_problem)?;
    Ok(found)
}

async fn hand_off_existing_tool(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    (tenant_id, connection): (Uuid, Uuid),
    row: &hand_off::Model,
    named: &agent::Model,
) -> Result<Option<ExistingToolResponse>, AuthProblem> {
    if row.decision != "second_sign_in" {
        return Ok(None);
    }
    let cutoff = state
        .agent_timers
        .retention_cutoff(state.clock.as_ref())
        .map_err(|error| internal_problem(&*error, "consent retention"))?;
    let links = crate::repository::agent_sign_in_agent::AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant_id, &[named.id])
        .await
        .map_err(|error| internal_problem(&error, "consent links"))?;
    let candidate_ids: Vec<Uuid> = links
        .into_iter()
        .map(|link| link.agent_sign_in_id)
        .filter(|id| *id != connection)
        .collect();
    let sign_ins = crate::repository::agent_sign_in::AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant_id, &candidate_ids)
        .await
        .map_err(|error| internal_problem(&error, "consent tool"))?;
    Ok(sign_ins
        .into_iter()
        .map(|(sign_in, _)| sign_in)
        .filter(|sign_in| {
            !is_unattended_run(sign_in) && sign_in.ended_at.is_none_or(|at| wire_time(at) >= cutoff)
        })
        .max_by_key(|sign_in| (sign_in.ended_at.is_none(), sign_in.created_at, sign_in.id))
        .map(|sign_in| {
            let name = oauth_tool_name(&sign_in.tool_name).to_owned();
            let reported_name = (name != sign_in.tool_name).then_some(sign_in.tool_name);
            ExistingToolResponse::builder()
                .id(sign_in.id.to_string())
                .name(name)
                .reported_name(reported_name)
                .build()
        }))
}

async fn hand_off_agent(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    tenant_id: uuid::Uuid,
    row: &hand_off::Model,
    named: agent::Model,
) -> Result<AgentResponse, AuthProblem> {
    let vendor = if row.decision == "second_sign_in" {
        let now = state.clock.now().into();
        state
            .library
            .agent_vendor_marks(transaction, tenant_id, &[named.id], now)
            .await
            .map_err(|error| internal_problem(&*error, "consent agent tool"))?
            .get(&named.id)
            .map(|mark| {
                let mut vendor = KnowledgeProposalVendor::from(mark);
                vendor.name = oauth_tool_name(&vendor.name).to_owned();
                vendor
            })
    } else {
        None
    };
    Ok(AgentResponse {
        id: named.id.to_string(),
        name: named.name,
        vendor,
    })
}

fn hand_off_details(
    row: &hand_off::Model,
    (sign_in, client): (agent_sign_in::Model, Option<oauth_client::Model>),
    (tenant, person): (NamespaceIdentity, lorebay_core::Person),
    agent: AgentResponse,
    existing_tool: Option<ExistingToolResponse>,
) -> SignInRequestResponse {
    let name = oauth_tool_name(&sign_in.tool_name).to_owned();
    SignInRequestResponse {
        kind: if row.decision == "second_sign_in" {
            "second_sign_in"
        } else {
            "second_agent"
        },
        tool: ToolResponse {
            reported_name: (name != sign_in.tool_name).then_some(sign_in.tool_name),
            name,
            software_id: sign_in.tool_code,
            version: sign_in.software_version,
            vendor: VendorResponse {
                code: sign_in.vendor_code,
                name: oauth_tool_name(&sign_in.vendor_name).to_owned(),
                strength: sign_in.vendor_strength,
            },
            document_host: client.as_ref().and_then(document_host),
            redirect_uri: sign_in.redirect_uri.map(in_server_form),
        },
        read_only: reads_only(&person),
        person: PersonResponse {
            id: person.id,
            name: person.name,
        },
        tenant: Some(tenant),
        namespaces: None,
        posts: sign_in.posts,
        posts_set_by: match sign_in.posts_source.as_deref() {
            Some("tool") => Some("tool"),
            Some("person") => Some("person"),
            _ => None,
        },
        data_terms: None,
        agent: Some(agent),
        sign_in: existing_tool,
        name: (row.decision == "second_agent")
            .then(|| row.name.clone())
            .flatten(),
    }
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct LinkQuery {
    /// File version number.
    v: Option<String>,
    /// Knowledge entry revision number.
    r: Option<String>,
    /// Version or revision range (`<a>..<b>`) to compare.
    compare: Option<String>,
    /// Expected short-link kind letter (`r`, `t`, `k`, `f`, `s`, `g`, `c`, `u`).
    expect: Option<String>,
    /// Offer to join an Open space when a verified web session lacks space membership.
    offer_join: Option<bool>,
}

fn browser_link_kind(
    state: &AuthState,
    caller: &VerifiedCaller,
    found: &FoundLink,
    query: &LinkQuery,
) -> Result<Option<LinkKind>, AuthProblem> {
    let expected = match query.expect.as_deref() {
        Some(raw) => {
            let kind = LinkKind::from_letter(raw).ok_or_else(not_found_problem)?;
            if !found.matches_kind(kind) {
                return Err(not_found_problem().into());
            }
            Some(kind)
        }
        None => None,
    };
    if query.offer_join != Some(true) {
        return Ok(None);
    }
    let Some(
        kind @ (LinkKind::File
        | LinkKind::Goal
        | LinkKind::Knowledge
        | LinkKind::Request
        | LinkKind::Task),
    ) = expected
    else {
        return Err(not_found_problem().into());
    };
    if caller.web_session(&state.bases.web).is_err() {
        return Err(not_found_problem().into());
    }
    Ok(Some(kind))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/links/{token}",
    operation_id = "get_link",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("token" = String, Path),
        LinkQuery,
    ),
    responses(
        (status = 200, body = Object),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn get_link(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<LinkQuery>, QueryRejection>,
) -> Result<Response, AuthProblem> {
    let Path((namespace, token)) = path.map_err(|_| not_found_problem())?;
    let Query(query) = query.map_err(|_| not_found_problem())?;
    if !valid_link_token(&token) {
        return Err(not_found_problem().into());
    }
    let tenant = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let Some(found) = find_link(state.database.connection(), &token)
        .await
        .map_err(|error| internal_problem(&error, "short link read"))?
    else {
        return Err(not_found_problem().into());
    };
    let offer_kind = browser_link_kind(&state, &caller, &found, &query)?;
    match &found {
        FoundLink::ConsentHandOff => hand_off_link(&state, &caller, &token, &tenant.id).await,
        FoundLink::StepUpHandOff => step_up_link(&state, &caller, &token).await,
        FoundLink::Goal { tenant_id, goal_id } => {
            goal_link(
                &state,
                &caller,
                (&token, &found),
                (tenant_id, goal_id),
                offer_kind,
            )
            .await
        }
        FoundLink::Request {
            tenant_id,
            request_id,
        } => {
            request_link(
                &state,
                &caller,
                (&token, &found),
                (tenant_id, request_id),
                offer_kind,
            )
            .await
        }
        FoundLink::Space { tenant_id } => space_link(&state, &caller, &token, tenant_id).await,
        _ => item_link(&state, &caller, (&token, &found), &query, offer_kind).await,
    }
}

fn valid_compare(raw: &str, parse_number: impl Fn(&str) -> Option<i64>) -> bool {
    let Some((left, right)) = raw.split_once("..") else {
        return false;
    };
    parse_number(left).is_some() && parse_number(right).is_some()
}

fn link_read_problem(error: LinkReadError) -> AuthProblem {
    match error {
        LinkReadError::Internal(error) => {
            internal_problem(error.as_ref(), "short link read").into()
        }
        LinkReadError::NotFound => not_found_problem().into(),
    }
}

async fn item_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    (token, found): (&str, &FoundLink),
    query: &LinkQuery,
    offer_kind: Option<LinkKind>,
) -> Result<Response, AuthProblem> {
    let (tenant_id, version) = match found {
        FoundLink::File { tenant_id, .. } if query.r.is_none() => {
            let version = match (&query.v, &query.compare) {
                (None, Some(range)) if valid_compare(range, parse_file_version) => None,
                (Some(raw), None) => Some(parse_file_version(raw).ok_or_else(not_found_problem)?),
                (None, None) => None,
                _ => return Err(not_found_problem().into()),
            };
            (tenant_id, version)
        }
        FoundLink::Knowledge { tenant_id, .. } if query.v.is_none() => {
            let version = match (&query.r, &query.compare) {
                (None, Some(range)) if valid_compare(range, positive_link_number) => None,
                (Some(raw), None) => Some(positive_link_number(raw).ok_or_else(not_found_problem)?),
                (None, None) => None,
                _ => return Err(not_found_problem().into()),
            };
            (tenant_id, version)
        }
        FoundLink::Task { tenant_id, .. } | FoundLink::Suggestion { tenant_id, .. }
            if query.v.is_none() && query.r.is_none() && query.compare.is_none() =>
        {
            (tenant_id, None)
        }
        _ => return Err(not_found_problem().into()),
    };
    let reader = link_reader(state, caller, tenant_id)
        .await?
        .ok_or_else(not_found_problem)?;
    let read = match offer_kind {
        Some(expected) => {
            read_browser_link(&state.library, &reader, (found, token), expected, version).await
        }
        None => read_item_link(&state.library, &reader, found, token, version).await,
    };
    let body = read.map_err(link_read_problem)?;
    Ok((no_store_headers(), Json(body)).into_response())
}

async fn hand_off_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
    tenant_id: &str,
) -> Result<Response, AuthProblem> {
    if caller.person().is_err() {
        return Err(not_found_problem().into());
    }
    let row = named_agents::resolve_hand_off(state, caller, token)
        .await
        .map_err(super::agents::named_problem)?;
    if row.tenant_id.is_none_or(|id| id.to_string() != tenant_id) {
        return Err(not_found_problem().into());
    }
    Ok((
        no_store_headers(),
        Json(serde_json::json!({"kind":"consent_hand_off","request":row.id})),
    )
        .into_response())
}

async fn step_up_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
) -> Result<Response, AuthProblem> {
    let Ok(person) = caller.person() else {
        return Err(not_found_problem().into());
    };
    let now = unix_millis(state.clock.now())
        .map_err(|error| internal_problem(&error, "step-up link clock"))?;
    let row = HandOffRepository::builder()
        .connection(state.database.connection())
        .build()
        .by_token(token)
        .await
        .map_err(|error| internal_problem(&error, "step-up link read"))?
        .filter(|row| {
            row.kind == STEP_UP_HAND_OFF_KIND
                && row.decision == DELETE_ACCOUNT_HAND_OFF_DECISION
                && row.account_id.to_string() == person.account_id
                && row.taken_at.is_none()
                && wire_time(row.expires_at) > now
        })
        .ok_or_else(not_found_problem)?;
    Ok((
        no_store_headers(),
        Json(serde_json::json!({
            "kind": "step_up_hand_off",
            "decision": row.decision,
            "name": row.name,
        })),
    )
        .into_response())
}

async fn goal_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    (token, found): (&str, &FoundLink),
    (tenant_id, goal_id): (&str, &str),
    offer_kind: Option<LinkKind>,
) -> Result<Response, AuthProblem> {
    let reader = link_reader(state, caller, tenant_id)
        .await?
        .ok_or_else(not_found_problem)?;
    if let Some(expected) = offer_kind {
        let body = read_browser_link(&state.library, &reader, (found, token), expected, None)
            .await
            .map_err(link_read_problem)?;
        return Ok((no_store_headers(), Json(body)).into_response());
    }
    let link = read_goal_link(&state.library, &reader, goal_id, None)
        .await
        .map_err(|error| match goal_link_error(error) {
            LinkReadError::Internal(error) => {
                AuthProblem::from(internal_problem(error.as_ref(), "short link read"))
            }
            LinkReadError::NotFound => not_found_problem().into(),
        })?;
    let web = &state.library.settings().web_base;
    Ok((no_store_headers(), Json(goal_link_json(web, token, link))).into_response())
}

async fn space_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    token: &str,
    tenant_id: &str,
) -> Result<Response, AuthProblem> {
    let reader = link_reader(state, caller, tenant_id)
        .await?
        .ok_or_else(not_found_problem)?;
    let link = read_space_link(&state.library, &reader, token)
        .await
        .map_err(|error| link_problem(error.code(), &error))?;
    let web = &state.library.settings().web_base;
    Ok((no_store_headers(), Json(space_link_json(web, token, link))).into_response())
}

async fn request_link(
    state: &AuthState,
    caller: &VerifiedCaller,
    (token, found): (&str, &FoundLink),
    (tenant_id, request_id): (&str, &str),
    offer_kind: Option<LinkKind>,
) -> Result<Response, AuthProblem> {
    let reader = link_reader(state, caller, tenant_id)
        .await?
        .ok_or_else(not_found_problem)?;
    if let Some(expected) = offer_kind {
        let body = read_browser_link(&state.library, &reader, (found, token), expected, None)
            .await
            .map_err(link_read_problem)?;
        return Ok((no_store_headers(), Json(body)).into_response());
    }
    let link = read_request_link(&state.library, &reader, request_id)
        .await
        .map_err(|error| link_problem(error.code(), &error))?;
    let web = &state.library.settings().web_base;
    Ok((
        no_store_headers(),
        Json(request_link_json(web, token, link)),
    )
        .into_response())
}

/// Every refusal answers as an unknown link does, so no answer tells what a token names.
fn link_problem(code: &str, error: &(dyn StdError + 'static)) -> AuthProblem {
    if code == "server.internal" {
        internal_problem(error, "short link read").into()
    } else {
        not_found_problem().into()
    }
}

async fn link_reader(
    state: &AuthState,
    caller: &VerifiedCaller,
    tenant_id: &str,
) -> Result<Option<Caller>, AuthProblem> {
    let reader = caller.library_caller();
    if reader.tenant_id == tenant_id {
        return Ok(Some(reader));
    }
    let Ok(person) = caller.web_session(&state.bases.web) else {
        return Ok(None);
    };
    Ok(
        person_in_tenant(state.database.connection(), person, tenant_id)
            .await?
            .map(|person| VerifiedCaller::Person(person).library_caller()),
    )
}
