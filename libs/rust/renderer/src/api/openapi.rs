use axum::Json;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;

use super::v1::renders;

#[utoipa::path(get, path = "/openapi.json", responses(
    (status = 200, description = "The renderer's OpenAPI document")
))]
pub(crate) async fn get_openapi() -> Json<Document> {
    Json(RendererApi::openapi())
}

#[derive(OpenApi)]
#[openapi(paths(get_openapi, renders::post_render))]
struct RendererApi;
