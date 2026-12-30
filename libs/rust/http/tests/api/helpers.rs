use std::collections::HashMap;
use std::env;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::{Body, to_bytes};
use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use chrono::DateTime;
use http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use lorebay_database::{Backend, Database, DatabaseOptions, WriteError};
use lorebay_http::{
    ApiTime, Claim, HttpLimits, INTERNAL_EXTENSION, IdempotencyCaller, IdempotencyError,
    IdempotencyKey, KeyedWrite, Page, PageQuery, ProblemResponse, ProblemSettings, RecordedOutcome,
    RequestDigest, RouteCall, RouteLimits, apply_limits, apply_problems, claim_write,
    filter_openapi, idempotency_layer, malformed, migrations as http_migrations, openapi_route,
    server_internal, server_timeout,
};
use lorebay_jobs::migrations as jobs_migrations;
use lorebay_messages::Message;
use lorebay_problem::{ErrorCode, ExitCodes, Problem, ProblemDocument};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteFile, SqliteTemplate};
use lorebay_types::{Clock, CursorBinding, KeysetPosition, SortKey};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, PaginatorTrait,
    Schema,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::sleep;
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
pub const EXAMPLE_ACCOUNT: &str = "x-example-account";
pub const FAIL_NOTE: &str = "x-example-fail-note";
pub const HOLD_NOTE: &str = "x-example-hold-note";
pub const PASSWORDS: &str = "/v1/passwords";

pub struct NotesDatabase {
    pub state: NotesState,
    _guard: DatabaseGuard,
}

#[derive(Clone)]
pub struct NotesState {
    pub clock: Arc<ManualClock>,
    pub claimed: Arc<Notify>,
    pub database: Database,
}

pub struct RateLimitDatabase {
    options: DatabaseOptions,
    _guard: DatabaseGuard,
}

impl RateLimitDatabase {
    #[expect(clippy::expect_used, reason = "a limiter needs its own runtime pool")]
    pub async fn connect(&self) -> Database {
        Database::connect(&self.options)
            .await
            .expect("limiter operations need the runtime pool")
    }
}

pub struct ManualClock(Mutex<SystemTime>);

impl ManualClock {
    pub fn new(now: SystemTime) -> Self {
        Self(Mutex::new(now))
    }

    #[expect(clippy::expect_used, reason = "a poisoned clock fails the scenario")]
    pub fn advance(&self, duration: Duration) {
        *self.0.lock().expect("the fixture clock remains usable") += duration;
    }
}

impl Clock for ManualClock {
    #[expect(clippy::expect_used, reason = "a poisoned clock fails the scenario")]
    fn now(&self) -> SystemTime {
        *self.0.lock().expect("the fixture clock remains usable")
    }
}

pub fn backend() -> Backend {
    static BACKEND: OnceLock<Backend> = OnceLock::new();
    *BACKEND.get_or_init(|| match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("postgres") => Backend::Postgres,
        _ => Backend::Sqlite,
    })
}

pub async fn notes_database() -> NotesDatabase {
    notes_database_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000)).await
}

#[expect(
    clippy::expect_used,
    reason = "the scenario needs its own migrated database"
)]
pub async fn notes_database_at(received_at: SystemTime) -> NotesDatabase {
    let (options, guard) = migrated_database().await;
    let admin = options
        .connect_for_migrations()
        .await
        .expect("note table setup needs a read-write connection");
    let schema = Schema::new(admin.get_database_backend());
    admin
        .execute(&schema.create_table_from_entity(note::Entity))
        .await
        .expect("the example write needs a note table");
    admin
        .close()
        .await
        .expect("note table setup connection closes cleanly");
    let database = Database::connect(&options)
        .await
        .expect("writes need the runtime pool");
    NotesDatabase {
        state: NotesState {
            database,
            clock: Arc::new(ManualClock::new(received_at)),
            claimed: Arc::new(Notify::new()),
        },
        _guard: guard,
    }
}

pub async fn rate_limit_database() -> RateLimitDatabase {
    let (options, guard) = migrated_database().await;
    RateLimitDatabase {
        options,
        _guard: guard,
    }
}

#[expect(
    clippy::expect_used,
    reason = "the scenario needs its own migrated database"
)]
async fn migrated_database() -> (DatabaseOptions, DatabaseGuard) {
    static POSTGRES: PostgresTemplate = PostgresTemplate::new();
    static SQLITE: SqliteTemplate = SqliteTemplate::new();
    let (url, guard) = match backend() {
        Backend::Postgres => {
            let database = POSTGRES
                .copy(migrate_schema)
                .await
                .expect("each test needs its own database");
            (
                database.url(),
                DatabaseGuard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = SQLITE
                .copy(async |path| migrate_schema(&format!("sqlite://{}", path.display())).await)
                .await
                .expect("each test needs its own database file");
            (
                format!("sqlite://{}", file.path().display()),
                DatabaseGuard::Sqlite { _file: file },
            )
        }
    };
    let options = DatabaseOptions::from_url(url.into()).expect("both test backends are supported");
    (options, guard)
}

async fn migrate_schema(url: &str) -> anyhow::Result<()> {
    let options = DatabaseOptions::from_url(url.to_owned().into())?;
    let admin = options.connect_for_migrations().await?;
    let migrated = Migrator::up(&admin, None).await;
    admin.close().await?;
    migrated?;
    Ok(())
}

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

pub fn notes_router(state: NotesState) -> Router {
    notes_router_under(state, HttpLimits::default())
}

pub fn notes_router_under(state: NotesState, limits: HttpLimits) -> Router {
    let notes = ["/v1/notes", "/v1/notes/pinned", "/v1/notes/{id}", PASSWORDS]
        .into_iter()
        .fold(Router::new(), |router, route| {
            router.route(route, post(create_note).layer(Extension(route)))
        })
        .route("/v1/notes/count", get(note_count))
        .layer(idempotency_layer())
        .with_state(state);
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(HOST)
        .limits(limits)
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
    let public = filter_openapi(&full, |_, _, operation| {
        operation
            .extensions
            .as_ref()
            .and_then(|extensions| extensions.get(INTERNAL_EXTENSION))
            != Some(&Value::Bool(true))
    });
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
const NOTE_HOLD: Duration = Duration::from_millis(300);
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

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct NoteBody {
    text: String,
}

type NoteRoute = (Method, Extension<&'static str>, Path<HashMap<String, Uuid>>);

async fn create_note(
    State(state): State<NotesState>,
    (method, Extension(template), Path(mut path)): NoteRoute,
    headers: HeaderMap,
    key: Option<IdempotencyKey>,
    Json(body): Json<NoteBody>,
) -> Result<(StatusCode, Json<Value>), ProblemResponse> {
    let route = RouteCall::builder()
        .method(method.as_str())
        .route(template)
        .object_ids(path.remove("id").into_iter().collect::<Vec<_>>())
        .build();
    let secret = route.route == PASSWORDS;
    let write = key
        .map(|key| keyed_note(key, &headers, route, &body, state.clock.now()))
        .transpose()?;
    let text = if secret {
        "password changed".into()
    } else {
        body.text
    };
    let outcome = state
        .database
        .write(async |transaction| {
            write_note(transaction, &state, &headers, write.as_ref(), text).await
        })
        .await
        .map_err(|error| match error {
            WriteError::Database(error) => IdempotencyError::from(error).into(),
            WriteError::Operation(error) => ProblemResponse::from(error),
            WriteError::Timeout(_) => server_timeout().into(),
        })?;
    let status = StatusCode::from_u16(outcome.status).map_err(|_| server_internal())?;
    let id = outcome.result_ids.first().ok_or_else(server_internal)?;
    Ok((status, Json(json!({"id": id}))))
}

fn keyed_note(
    key: IdempotencyKey,
    headers: &HeaderMap,
    call: RouteCall,
    body: &NoteBody,
    received_at: SystemTime,
) -> Result<KeyedWrite, ProblemResponse> {
    let account = headers
        .get(EXAMPLE_ACCOUNT)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(malformed)?;
    let digest = if call.route == PASSWORDS {
        RequestDigest::route_only(&call)
    } else {
        RequestDigest::of(&call, body)
    }
    .map_err(|_| server_internal())?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(received_at)
        .build())
}

async fn write_note(
    transaction: &DatabaseTransaction,
    state: &NotesState,
    headers: &HeaderMap,
    write: Option<&KeyedWrite>,
    text: String,
) -> Result<RecordedOutcome, IdempotencyError> {
    let fresh = if let Some(write) = write {
        match claim_write(transaction, write).await? {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(outcome) => return Ok(outcome),
        }
    } else {
        None
    };
    if headers.contains_key(HOLD_NOTE) {
        state.claimed.notify_one();
        sleep(NOTE_HOLD).await;
    }
    let id = Uuid::now_v7();
    note::Entity::insert(note::ActiveModel {
        id: Set(id),
        text: Set(text),
    })
    .exec(transaction)
    .await?;
    if headers.contains_key(FAIL_NOTE) {
        return Err(DbErr::Custom("example write refused".into()).into());
    }
    let outcome = RecordedOutcome::builder()
        .status(StatusCode::CREATED.as_u16())
        .result_ids(vec![id])
        .build();
    if let Some(run) = fresh {
        run.record(transaction, &outcome).await?;
    }
    Ok(outcome)
}

async fn note_count(State(state): State<NotesState>) -> Result<Json<Value>, ProblemResponse> {
    let count = note::Entity::find()
        .count(state.database.connection())
        .await
        .map_err(|_| server_internal())?;
    Ok(Json(json!({"count": count})))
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
        .detail(Message::verbatim(
            "Example E-1 doesn't exist or you don't have access.",
        ))
        .build()
        .into()
}

async fn broken() -> ProblemResponse {
    Problem::builder()
        .code(BROKEN)
        .detail(Message::verbatim("Private error context"))
        .build()
        .into()
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = http_migrations();
        migrations.extend(jobs_migrations());
        migrations.sort_unstable_by(|left, right| left.name().cmp(right.name()));
        migrations
    }
}

mod note {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "note")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub text: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
