use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{TenantKind, read_namespace};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::extract::ApiPath;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceResponse {
    id: String,
    slug: String,
    name: String,
    kind: &'static str,
}

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
) -> Result<Json<NamespaceResponse>, ApiProblem> {
    let namespace = read_namespace(state.library(), &caller, &namespace).await?;
    Ok(Json(
        NamespaceResponse::builder()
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
