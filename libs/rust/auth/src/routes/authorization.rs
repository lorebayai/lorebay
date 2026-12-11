use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::read_namespace;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::{IntoParams, ToSchema};

use crate::AuthState;
use crate::domain::authorization::{
    self, AgentNameConflict, AuthorizationDecision, AuthorizationDetails, AuthorizationError,
    AuthorizationInput, CLI_CLIENT_ID, SignInRequestDetails,
};
use crate::domain::caller::VerifiedCaller;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, not_found_problem, read_json};

#[derive(Clone, Debug, Deserialize, IntoParams, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct AuthorizationRequest {
    /// The registered client ID.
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
    /// The namespace's MCP address or the server's bare MCP address, which resolves to the live bootstrap org.
    #[param(required = true)]
    #[schema(required = true, nullable = false)]
    resource: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DecisionRequest {
    #[serde(flatten)]
    authorization: AuthorizationRequest,
    decision: Decision,
    agent_name: Option<String>,
    #[serde(default)]
    replace_existing: bool,
}

impl AuthorizationRequest {
    fn validate(self) -> Result<AuthorizationInput, AuthProblem> {
        if self.client_id.is_empty() {
            return Err(invalid_parameter("client_id"));
        }
        if self.client_id == CLI_CLIENT_ID {
            return Err(field_problem(
                "client_id",
                "unauthorized_client",
                "This client signs in with a device code.",
            )
            .into());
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

pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: AuthorizationRequest = read_json(request, &state).await?;
    let input = request.validate()?;
    let details = authorization::read_authorization_request(&state, &caller, &input).await?;
    Ok((
        no_store_headers(),
        Json(AuthorizationResponse::from(details)),
    )
        .into_response())
}

pub(crate) async fn decide(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: DecisionRequest = read_json(request, &state).await?;
    let input = request.authorization.validate()?;
    let decision = match request.decision {
        Decision::Approve => AuthorizationDecision::Approve {
            agent_name: request.agent_name,
            conflict: if request.replace_existing {
                AgentNameConflict::Replace
            } else {
                AgentNameConflict::Reject
            },
        },
        Decision::Decline => AuthorizationDecision::Decline,
    };
    let redirect = authorization::decide_authorization(&state, &caller, input, decision).await?;
    Ok((
        no_store_headers(),
        Json(
            DecisionResponse::builder()
                .outcome("done")
                .redirect_url(redirect)
                .build(),
        ),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/v1/me/sign-in-requests/authorize",
    operation_id = "get_sign_in_request",
    params(AuthorizationRequest),
    responses(
        (status = 200, body = SignInRequestResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic, including malformed or unresolvable authorization parameters", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn get_sign_in_request(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    query: Result<Query<AuthorizationRequest>, QueryRejection>,
) -> Result<Response, AuthProblem> {
    caller.person()?;
    let Query(request) = query.map_err(|_| not_found_problem())?;
    let input = request.validate().map_err(|_| not_found_problem())?;
    let details = authorization::read_sign_in_request(&state, &caller, &input)
        .await
        .map_err(|error| match error {
            AuthorizationError::InvalidParameter(_) | AuthorizationError::InvalidTarget => {
                not_found_problem().into()
            }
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
    description = "The resource must resolve to the namespace in the path.",
    params(("namespace" = String, Path, description = "The namespace's slug")),
    request_body = SignInDecisionRequest,
    responses(
        (status = 200, description = "Sign-in canceled", body = SignInDecisionResponse),
        (status = 201, description = "Sign-in authorized", body = SignInDecisionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    caller.person()?;
    let Path(namespace) = path.map_err(|_| not_found_problem())?;
    let tenant = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let request: SignInDecisionRequest = read_json(request, &state).await?;
    let mut input = request.request.validate()?;
    if matches!(request.decision, SignInDecision::Connect) && request.posts.is_none() {
        return Err(field_problem("posts", "required", "Choose whether this agent posts.").into());
    }
    input.expected_tenant = Some(tenant.id);
    input.posts = request.posts;
    let (decision, status) = match request.decision {
        SignInDecision::Cancel => (AuthorizationDecision::Decline, StatusCode::OK),
        SignInDecision::Connect => (
            AuthorizationDecision::Approve {
                agent_name: None,
                conflict: AgentNameConflict::Reject,
            },
            StatusCode::CREATED,
        ),
    };
    let redirect = authorization::decide_authorization(&state, &caller, input, decision).await?;
    Ok((
        status,
        no_store_headers(),
        Json(
            SignInDecisionResponse::builder()
                .outcome("done")
                .redirect(redirect)
                .build(),
        ),
    )
        .into_response())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Approve,
    Decline,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AuthorizationResponse {
    client_name: String,
    redirect_host: String,
    default_agent_name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DecisionResponse {
    outcome: &'static str,
    redirect_url: Secret<String>,
}

impl From<AuthorizationDetails> for AuthorizationResponse {
    fn from(details: AuthorizationDetails) -> Self {
        Self::builder()
            .client_name(details.client_name)
            .redirect_host(details.redirect_host)
            .default_agent_name(details.default_agent_name)
            .build()
    }
}

fn invalid_parameter(field: &str) -> AuthProblem {
    field_problem(field, "invalid", "Invalid authorization parameter.").into()
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInDecisionRequest {
    request: AuthorizationRequest,
    decision: SignInDecision,
    /// Whether the agent posts. A boolean is required for `connect`.
    posts: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SignInDecision {
    Cancel,
    Connect,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInDecisionResponse {
    outcome: &'static str,
    #[schema(value_type = String)]
    redirect: Secret<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SignInRequestResponse {
    kind: &'static str,
    tool: ToolResponse,
    person: PersonResponse,
    tenant: TenantResponse,
    read_only: bool,
    posts: bool,
    #[schema(required = true)]
    posts_set_by: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ToolResponse {
    name: String,
    vendor: VendorResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct VendorResponse {
    name: String,
    strength: &'static str,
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
struct TenantResponse {
    id: String,
    slug: String,
    name: String,
}

impl From<SignInRequestDetails> for SignInRequestResponse {
    fn from(details: SignInRequestDetails) -> Self {
        Self::builder()
            .kind("first_sign_in")
            .tool(
                ToolResponse::builder()
                    .name(details.authorization.client_name.clone())
                    .vendor(
                        VendorResponse::builder()
                            .name(details.authorization.client_name)
                            .strength("self_described")
                            .build(),
                    )
                    .build(),
            )
            .person(
                PersonResponse::builder()
                    .id(details.person.id)
                    .name(details.person.name)
                    .build(),
            )
            .tenant(
                TenantResponse::builder()
                    .id(details.tenant.id)
                    .slug(details.tenant.slug)
                    .name(details.tenant.name)
                    .build(),
            )
            .read_only(false)
            .posts(false)
            .posts_set_by(None)
            .build()
    }
}
