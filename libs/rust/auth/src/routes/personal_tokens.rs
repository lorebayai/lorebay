use axum::{
    Json,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    ActorChannel, Allowance, Caller, CallerError, LibraryState, TokenRequestState,
    resolve_caller_namespace, token_requests_in,
};
use lorebay_http::{
    ApiTime, IdempotencyKey, Page, PageQuery, ProblemResponse, WriteOutcome, WriteResult,
    feature_unsupported, invalid_cursor,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use lorebay_types::{CursorBinding, KeysetPosition, Secret, SortKey, Surface};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::person_sign_in::{CliSignInListItem, TokenListKind};
use crate::AuthState;
use crate::domain::access::{PersonCaller, PersonSignIn};
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_sign_in;
use crate::domain::personal_tokens::{self, NewToken, PersonalTokenError};
use crate::domain::stored::stored_time;
use crate::entity::personal_token::Model;
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, field_problem, idempotency_problem, internal_problem, read_json,
};
use crate::repository::personal_token::PersonalTokenRepository;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalTokenRecord {
    id: String,
    name: String,
    space: Option<String>,
    can: String,
    created_at: ApiTime,
    expires_at: ApiTime,
    last_used_at: ApiTime,
    state: String,
    reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreateTokenResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    token: PersonalTokenRecord,
    #[schema(value_type=Option<String>)]
    #[serde(skip_serializing_if = "Option::is_none")]
    secret: Option<Secret<String>>,
    server: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalTokenListItem {
    kind: TokenListKind,
    current: bool,
    #[serde(flatten)]
    token: PersonalTokenRecord,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum TokenListItem {
    CliSignIn(CliSignInListItem),
    Token(PersonalTokenListItem),
}

impl From<Model> for PersonalTokenRecord {
    fn from(row: Model) -> Self {
        let reason = row
            .reason_name
            .filter(|_| row.end_state.as_deref() == Some("stopped"))
            .map(|name| format!("stopped: {name}"));
        Self {
            id: row.id.to_string(),
            name: row.name,
            space: row.space_id.map(|id| id.to_string()),
            can: row.can,
            created_at: ApiTime(row.created_at.to_utc()),
            expires_at: ApiTime(row.expires_at.to_utc()),
            last_used_at: ApiTime(row.last_used_at.to_utc()),
            state: row.end_state.unwrap_or_else(|| "active".into()),
            reason,
        }
    }
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/tokens",operation_id="create_token",params(("namespace"=String,Path)),request_body=NewToken,responses((status=201,body=CreateTokenResponse),(status=202,description="Waiting for an OK from a Host, or an agent asks its person to approve (returns the waiting Approval body)",body=CreateTokenResponse),(status=401,body=ProblemDocument),(status=403,body=ProblemDocument),(status=409,body=ProblemDocument),(status=422,body=ProblemDocument),(status=501,body=ProblemDocument)))]
pub(crate) async fn create(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, AuthProblem> {
    require_released(&state)?;
    resolve_caller_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let input: NewToken = read_json(request, &state).await?;
    if caller.library_caller().is_agent() {
        let arguments = serde_json::to_value(&input).map_err(anyhow::Error::from)?;
        return lorebay_web_api::ask_for_change(
            &state.library,
            &caller.library_caller(),
            ("POST", None, key, "/v1/namespaces/{namespace}/tokens"),
            Vec::new(),
            ("create_token", arguments),
        )
        .await
        .map_err(AuthProblem::from);
    }
    let key =
        key.unwrap_or_else(|| IdempotencyKey::mint(state.library.settings().core.write_replay));
    let created = personal_tokens::create(&state, &caller, input, key)
        .await
        .map_err(token_problem)?;
    let token = token_records(&state, &caller.library_caller(), vec![created.row])
        .await
        .map_err(|e| internal_problem(e.as_ref(), "created token"))?
        .pop()
        .ok_or_else(|| {
            internal_problem(
                anyhow::anyhow!("Missing created token").as_ref(),
                "created token",
            )
        })?;
    let waiting = token.state == "waiting";
    let response = CreateTokenResponse {
        outcome: if waiting {
            WriteOutcome::Waiting
        } else {
            WriteOutcome::Done
        },
        token,
        secret: created.secret,
        server: state.bases.api.to_string(),
    };
    let status = if waiting {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CREATED
    };
    Ok((status, no_store_headers(), Json(response)).into_response())
}

#[utoipa::path(post,path="/v1/namespaces/{namespace}/tokens/{token}/revoke",operation_id="revoke_token",params(("namespace"=String,Path),("token"=String,Path)),responses((status=200,body=WriteResult<PersonalTokenRecord>),(status=202,description="An agent asks its person to approve; nothing changes yet"),(status=401,body=ProblemDocument),(status=403,body=ProblemDocument),(status=404,body=ProblemDocument),(status=409,body=ProblemDocument),(status=501,body=ProblemDocument)))]
pub(crate) async fn revoke(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, token)): Path<(String, String)>,
    key: Option<IdempotencyKey>,
) -> Result<Response, AuthProblem> {
    require_released(&state)?;
    resolve_caller_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    if caller.library_caller().is_agent() {
        return lorebay_web_api::ask_for_change(
            &state.library,
            &caller.library_caller(),
            (
                "POST",
                None,
                key,
                "/v1/namespaces/{namespace}/tokens/{token}/revoke",
            ),
            Vec::new(),
            ("revoke_token", serde_json::json!({ "token": token })),
        )
        .await
        .map_err(AuthProblem::from);
    }
    let row = personal_tokens::revoke(&state, &caller, &token)
        .await
        .map_err(token_problem)?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(PersonalTokenRecord::from(row))),
    )
        .into_response())
}

pub(crate) async fn list(
    state: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    query: PageQuery,
) -> Result<Response, ProblemResponse> {
    let tenant = resolve_caller_namespace(&state.library, &caller.library_caller(), namespace)
        .await
        .map_err(|e| AuthProblem::from(e).into_problem())?;
    let person = caller
        .person()
        .map_err(|_| AuthProblem::from(CallerError::PersonRequired).into_problem())?;
    let binding = CursorBinding::builder()
        .list("tokens")
        .caller(format!("{}:{}", person.account_id, tenant.id))
        .version(2_u16)
        .build();
    let position = query.position(&binding)?;
    let (phase, after) = position
        .as_ref()
        .map(cursor)
        .transpose()?
        .unwrap_or(("token", None));
    let mut items = Vec::new();
    let mut next = None;
    if phase == "token"
        && state
            .library
            .settings()
            .released
            .contains(Surface("tokens"))
    {
        (items, next) = token_items(
            state,
            (person, &caller.library_caller()),
            &tenant.id,
            (after, query.limit()),
        )
        .await?;
    }
    if next.is_none() {
        let left = query.limit().saturating_sub(items.len() as u16);
        let cli_after = if phase == "cli" { after } else { None };
        let (cli, more) = cli_items(state, person, &tenant.id, (cli_after, left)).await?;
        items.extend(cli);
        next = more;
    }
    Ok((
        no_store_headers(),
        Json(Page::new(items, next.as_ref(), &binding)),
    )
        .into_response())
}

fn position_at(phase: &str, at: DateTime<Utc>, id: Uuid) -> KeysetPosition {
    KeysetPosition::builder()
        .sort_key(SortKey::Text(format!("{phase}:{}", at.timestamp_millis())))
        .id(id)
        .build()
}

type CursorMark = (chrono::DateTime<chrono::FixedOffset>, Uuid);

fn cursor(position: &KeysetPosition) -> Result<(&str, Option<CursorMark>), ProblemResponse> {
    let SortKey::Text(text) = &position.sort_key else {
        return Err(invalid_cursor());
    };
    let (phase, at) = text
        .split_once(':')
        .filter(|(phase, _)| matches!(*phase, "token" | "cli"))
        .ok_or_else(invalid_cursor)?;
    if phase == "cli" && at == "start" && position.id.is_nil() {
        return Ok((phase, None));
    }
    let at = at
        .parse::<i64>()
        .ok()
        .filter(|at| *at >= 0)
        .ok_or_else(invalid_cursor)?;
    Ok((
        phase,
        Some((stored_time(at).map_err(|_| invalid_cursor())?, position.id)),
    ))
}

fn require_released(state: &AuthState) -> Result<(), AuthProblem> {
    if !state
        .library
        .settings()
        .released
        .contains(Surface("tokens"))
    {
        return Err(feature_unsupported("tokens").into());
    }
    Ok(())
}

pub(crate) fn token_problem(error: PersonalTokenError) -> AuthProblem {
    match error {
        PersonalTokenError::Caller(e) => e.into(),
        PersonalTokenError::Tenant(e) => e.into(),
        PersonalTokenError::Access(e) => e.into(),
        PersonalTokenError::Idempotency(e) => idempotency_problem(e),
        PersonalTokenError::Space(e) => e
            .problem()
            .unwrap_or_else(|| internal_problem(&e, "token space"))
            .into(),
        PersonalTokenError::Invalid(field) => field_problem(
            field,
            "invalid",
            message!(
                messages,
                "personal-token-invalid",
                field = MessageValue::Text(field.into())
            ),
        )
        .into(),
        PersonalTokenError::NameTaken => Problem::builder()
            .code(ErrorCode {
                code: "token.name_taken",
                status: 409,
                title: "Token name taken",
                exit_code: 1,
            })
            .detail(message!(messages, "personal-token-name-taken"))
            .build()
            .into(),
        PersonalTokenError::ExpiryTooLong => Problem::builder()
            .code(ErrorCode {
                code: "token.expiry_too_long",
                status: 422,
                title: "Token life too long",
                exit_code: 2,
            })
            .detail(message!(messages, "personal-token-expiry-too-long"))
            .build()
            .into(),
        PersonalTokenError::ViewerReadOnly => Problem::builder()
            .code(ErrorCode {
                code: "token.viewer_read_only",
                status: 403,
                title: "Read only",
                exit_code: 1,
            })
            .detail(message!(messages, "personal-token-viewer-read-only"))
            .build()
            .into(),
        e => internal_problem(&e, "personal token").into(),
    }
}

type After = Option<(DateTime<FixedOffset>, Uuid)>;

async fn token_items(
    state: &AuthState,
    (person, caller): (&PersonCaller, &Caller),
    tenant: &str,
    (after, limit): (After, u16),
) -> Result<(Vec<TokenListItem>, Option<KeysetPosition>), ProblemResponse> {
    let owner = (
        Uuid::parse_str(&person.account_id).map_err(|_| invalid_cursor())?,
        Uuid::parse_str(tenant).map_err(|_| invalid_cursor())?,
    );
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let mut rows = PersonalTokenRepository::builder()
        .connection(state.database.connection())
        .build()
        .page(owner, now, after, u64::from(limit) + 1)
        .await
        .map_err(|e| internal_problem(&e, "list tokens"))?;
    let more = rows.len() > usize::from(limit);
    rows.truncate(usize::from(limit));
    let next = if more {
        rows.last()
            .map(|r| position_at("token", r.created_at.to_utc(), r.id))
    } else {
        None
    };
    let records = token_records(state, caller, rows.clone())
        .await
        .map_err(|e| internal_problem(e.as_ref(), "token states"))?;
    let items = rows.into_iter().zip(records).map(|(row, token)| {
        let current = matches!(&person.sign_in, PersonSignIn::Token(token) if token.id == row.id.to_string());
        TokenListItem::Token(PersonalTokenListItem { kind: TokenListKind::Token, current, token })
    }).collect();
    Ok((items, next))
}

async fn token_records(
    state: &AuthState,
    caller: &Caller,
    rows: Vec<Model>,
) -> anyhow::Result<Vec<PersonalTokenRecord>> {
    state
        .library
        .run_server_read(async |handle| {
            token_records_in(handle.transaction(), &state.library, caller, rows).await
        })
        .await
}

pub(crate) async fn token_records_in(
    tx: &DatabaseTransaction,
    library: &LibraryState,
    caller: &Caller,
    rows: Vec<Model>,
) -> anyhow::Result<Vec<PersonalTokenRecord>> {
    let ids: Vec<_> = rows.iter().filter_map(|row| row.request_id).collect();
    let requests = token_requests_in(tx, &caller.tenant_id, &ids).await?;
    let callers: Vec<_> = rows
        .iter()
        .map(|row| {
            Ok(Caller {
                token: Some(personal_tokens::identity(row)?),
                person_sign_in_id: None,
                sign_in_device: None,
                channel: Some(ActorChannel::WebApi),
                ..caller.clone()
            })
        })
        .collect::<Result<_, sea_orm::DbErr>>()?;
    let calls: Vec<_> = callers
        .iter()
        .map(personal_tokens::verification_call)
        .collect();
    let allowances = library.caller_policy().allow_batch(tx, &calls).await?;
    anyhow::ensure!(
        allowances.len() == rows.len(),
        "Unexpected token policy batch size"
    );
    rows.into_iter()
        .zip(allowances)
        .map(|(row, allowance)| {
            let request = row.request_id.and_then(|id| requests.get(&id));
            present_token(row, allowance, request)
        })
        .collect()
}

fn present_token(
    row: Model,
    allowance: Allowance,
    request: Option<&TokenRequestState>,
) -> anyhow::Result<PersonalTokenRecord> {
    let request_id = row.request_id;
    let host_reason = row.reason_name.clone();
    let mut record = PersonalTokenRecord::from(row);
    if record.state != "active" {
        return Ok(record);
    }
    if request_id.is_some() {
        match request {
            Some(TokenRequestState::Waiting(whom)) => {
                record.state = "waiting".into();
                record.reason = Some(
                    message!(
                        messages,
                        "personal-token-waiting",
                        whom = MessageValue::Text(whom.clone())
                    )
                    .english(),
                );
                return Ok(record);
            }
            Some(TokenRequestState::Stopped) => {
                record.state = "stopped".into();
                record.reason = host_reason.map(|reason| format!("stopped: {reason}"));
                return Ok(record);
            }
            Some(TokenRequestState::Approved) => {}
            None => anyhow::bail!("Missing token approval"),
        }
    }
    if let Allowance::TokenHeld(reason) = allowance {
        record.state = "held".into();
        record.reason = Some(reason.english());
    }
    Ok(record)
}

async fn cli_items(
    state: &AuthState,
    person: &PersonCaller,
    tenant: &str,
    (after, left): (After, u16),
) -> Result<(Vec<TokenListItem>, Option<KeysetPosition>), ProblemResponse> {
    let mut next = None;
    let (mut rows, more) =
        person_sign_in::list_cli_sign_ins(state, (&person.account_id, tenant), after, left.max(1))
            .await
            .map_err(|e| AuthProblem::from(e).into_problem())?;
    if left == 0 && !rows.is_empty() {
        next = Some(
            KeysetPosition::builder()
                .sort_key(SortKey::Text("cli:start".into()))
                .id(Uuid::nil())
                .build(),
        );
        rows.clear();
    } else if more.is_some() {
        next = rows
            .last()
            .map(|r| position_at("cli", r.created_at.to_utc(), r.id));
    }
    let items = rows
        .into_iter()
        .map(|row| {
            TokenListItem::CliSignIn(
                CliSignInListItem::builder()
                    .kind(TokenListKind::CliSignIn)
                    .current(
                        matches!(&person.sign_in,PersonSignIn::Cli(id) if *id==row.id.to_string()),
                    )
                    .sign_in(row)
                    .build(),
            )
        })
        .collect();
    Ok((items, next))
}
