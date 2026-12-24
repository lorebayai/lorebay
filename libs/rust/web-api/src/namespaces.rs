use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{OrgRole, TenantKind, read_namespace};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::extract::ApiPath;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceResponse {
    id: String,
    slug: String,
    /// An org's own name, or "<person>'s org" for a person's own org.
    name: String,
    kind: &'static str,
    /// The person's own name, for their own org alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    person_name: Option<String>,
    address: String,
    #[schema(required = true)]
    role: Option<NamespaceRole>,
    permissions: Vec<String>,
    /// ID of the caller's person in this namespace (the person an agent works for).
    person_id: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NamespaceRole {
    Admin,
    Member,
}

impl From<OrgRole> for NamespaceRole {
    fn from(role: OrgRole) -> Self {
        match role {
            OrgRole::Admin => Self::Admin,
            OrgRole::Member => Self::Member,
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}",
    operation_id = "get_namespace",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
    ),
    responses(
        (status = 200, body = NamespaceResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
) -> Result<Json<NamespaceResponse>, ApiProblem> {
    let namespace = read_namespace(state.library(), &caller, &namespace).await?;
    Ok(Json(
        NamespaceResponse::builder()
            .address(namespace.address)
            .role(namespace.role.map(Into::into))
            .permissions(namespace.permissions)
            .person_id(caller.person_id())
            .id(namespace.id)
            .slug(namespace.slug)
            .name(namespace.name)
            .person_name(namespace.person_name)
            .kind(match namespace.kind {
                TenantKind::Org => "org",
                TenantKind::Personal => "personal",
            })
            .build(),
    ))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/namespaces/{namespace}", get(read::<S>))
}
