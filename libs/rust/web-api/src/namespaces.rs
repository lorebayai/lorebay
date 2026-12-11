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
    name: String,
    kind: &'static str,
    address: String,
    #[schema(required = true)]
    role: Option<NamespaceRole>,
    permissions: Vec<String>,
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
        ("namespace" = String, Path, description = "The namespace's slug"),
    ),
    responses(
        (status = 200, body = NamespaceResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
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
            .id(namespace.id)
            .slug(namespace.slug)
            .name(namespace.name)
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
