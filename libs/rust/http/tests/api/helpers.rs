use axum::body::{Body, to_bytes};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::DateTime;
use http::{HeaderMap, HeaderValue, Request, StatusCode};
use lorebay_http::{
    ApiTime, Page, PageQuery, ProblemResponse, ProblemSettings, RouteLimits, apply_limits,
    apply_problems, idempotency_layer, openapi_route, public_openapi,
};
use lorebay_problem::{ErrorCode, ExitCodes, Problem, ProblemDocument};
use lorebay_types::{CursorBinding, KeysetPosition, SortKey};
use serde::Serialize;
use serde_json::{Value, json};
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use utoipa::openapi::OpenApi as OpenApiDocument;
use utoipa::openapi::extensions::ExtensionsBuilder;
use utoipa::openapi::path::{HttpMethod, OperationBuilder};
use utoipa::openapi::response::ResponseBuilder;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

pub const HOST: &str = "lorebay.example.com";
pub const EXAMPLE_CALLER: &str = "x-example-caller";

pub fn example_router() -> Router {
    let api = Router::new()
        .route("/v1/missing", get(missing))
        .route("/v1/broken", get(broken))
        .route("/v1/items", get(items));
    let session = Router::new()
        .route("/v1/session/missing", get(missing))
        .route("/v1/session/items", get(session_items));
    let api_settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    let session_settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Omit)
        .host(HOST)
        .build();

    apply_problems(api, api_settings).merge(apply_problems(session, session_settings))
}

pub fn notes_router(state: ()) -> Router {
    let notes = Router::new()
        .route("/v1/notes", post(create_note))
        .layer(idempotency_layer())
        .with_state(state);
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .build();
    apply_problems(
        apply_limits(notes, RouteLimits::builder().build()),
        settings,
    )
}

pub fn example_openapi_router() -> Router {
    let mut full = ExampleApi::openapi();
    full.paths.add_path_operation(
        "/v1/items",
        vec![HttpMethod::Post],
        OperationBuilder::new()
            .response("204", ResponseBuilder::new().description("Updated"))
            .extensions(Some(
                ExtensionsBuilder::new().add("x-internal", true).build(),
            )),
    );
    openapi_router(full)
}

pub fn openapi_router(full: OpenApiDocument) -> Router {
    let public = public_openapi(&full);
    Router::new()
        .route("/openapi.json", openapi_route(full))
        .route("/v1/openapi.json", openapi_route(public))
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture request fails the scenario"
)]
pub fn request(path: &str) -> Request<Body> {
    Request::get(path)
        .body(Body::empty())
        .expect("the fixture supplies a valid request path")
}

pub fn list_request(path: &str, caller: &'static str) -> Request<Body> {
    let mut request = request(path);
    request
        .headers_mut()
        .insert(EXAMPLE_CALLER, HeaderValue::from_static(caller));
    request
}

#[expect(
    clippy::expect_used,
    reason = "a router response that cannot be read as JSON fails the scenario"
)]
pub async fn call(router: Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = router
        .oneshot(request)
        .await
        .expect("an in-process router has no transport errors");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, RESPONSE_LIMIT)
        .await
        .expect("a fixture body fits inside the response budget");
    let document = serde_json::from_slice(&bytes).expect("a fixture body is valid JSON");
    (parts.status, parts.headers, document)
}

const RESPONSE_LIMIT: usize = 16_384;
const MISSING: ErrorCode = ErrorCode {
    code: "example.missing",
    status: 404,
    title: "Missing",
    exit_code: 4,
};
const BROKEN: ErrorCode = ErrorCode {
    code: "example.broken",
    status: 299,
    title: "Broken",
    exit_code: 2,
};

#[derive(OpenApi)]
#[openapi(paths(items, session_items))]
struct ExampleApi;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Item {
    #[schema(value_type = String)]
    id: Uuid,
    name: &'static str,
    updated_at: ApiTime,
}

async fn create_note() -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, Json(json!({})))
}

#[utoipa::path(
    get,
    path = "/v1/items",
    params(PageQuery),
    responses(
        (status = 200, description = "Page of items", body = Page<Item>),
        (status = 422, description = "Invalid page query", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
async fn items(headers: HeaderMap, query: PageQuery) -> Result<Json<Page<Item>>, ProblemResponse> {
    let caller = headers
        .get(EXAMPLE_CALLER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let binding = CursorBinding::builder()
        .list("items")
        .caller(caller)
        .version(1_u16)
        .build();
    let position = query.position(&binding)?;
    let after = position
        .as_ref()
        .and_then(|position| match &position.sort_key {
            SortKey::Text(name) => Some((name.as_str(), position.id)),
            _ => None,
        });
    let mut items: Vec<_> = example_items()
        .filter(|item| after.is_none_or(|key| (item.name, item.id) > key))
        .take(usize::from(query.limit()) + 1)
        .collect();
    let next = if items.len() > usize::from(query.limit()) {
        items.pop();
        items.last().map(|item| {
            KeysetPosition::builder()
                .sort_key(SortKey::Text(item.name.to_owned()))
                .id(item.id)
                .build()
        })
    } else {
        None
    };
    Ok(Json(Page::new(items, next.as_ref(), &binding)))
}

#[utoipa::path(
    get,
    path = "/v1/session/items",
    params(PageQuery),
    responses(
        (status = 200, description = "Page of items", body = Page<Item>),
        (status = 422, description = "Invalid page query", body = ProblemDocument, content_type = "application/problem+json")
    ),
    extensions(("x-internal" = json!(true)))
)]
async fn session_items(
    headers: HeaderMap,
    query: PageQuery,
) -> Result<Json<Page<Item>>, ProblemResponse> {
    items(headers, query).await
}

#[expect(
    clippy::expect_used,
    reason = "the example items need a time with submillisecond precision"
)]
fn example_items() -> impl Iterator<Item = Item> {
    let timestamp = DateTime::parse_from_rfc3339("2026-11-26T03:42:13.123456+01:00")
        .expect("the fixture represents a valid offset time");
    ["Acorn", "Birch", "Cedar", "Dogwood", "Elm"]
        .into_iter()
        .enumerate()
        .map(move |(index, name)| {
            Item::builder()
                .id(Uuid::from_u128(
                    0x019a_fab0_c42b_7000_8000_0000_0000_0000 + index as u128,
                ))
                .name(name)
                .updated_at(ApiTime(timestamp.to_utc()))
                .build()
        })
}

async fn missing() -> ProblemResponse {
    Problem::builder()
        .code(MISSING)
        .detail("Example E-1 doesn't exist or you don't have access.")
        .build()
        .into()
}

async fn broken() -> ProblemResponse {
    Problem::builder()
        .code(BROKEN)
        .detail("Private error context")
        .build()
        .into()
}
