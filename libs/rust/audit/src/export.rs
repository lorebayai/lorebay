use std::collections::BTreeMap;
use std::io;

use axum::body::Body;
use axum::http::header;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::stream::unfold;
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AuditContext, Caller, Event, EventError, Refs,
    SpaceAccessError, active_member_space_subquery, check_audit_export_write, check_audit_read,
    keep_moment_facts,
};
use lorebay_database::{WriteError, begin_read, is_database_timeout};
use lorebay_http::{server_internal, server_timeout};
use sea_orm::sea_query::SelectStatement;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use uuid::Uuid;

use crate::present::{AuditActor, AuditEventItem, hydrate_audit_items, item_occurred_at_string};
use crate::routes::space_problem;
use crate::{AuditCursor, AuditQuery, AuditUpperBound, list_audit_entries};

/// Event kind emitted when a caller exports an organization's audit log as CSV.
pub const AUDIT_LOG_EXPORTED_KIND: &str = "audit_log.exported";
/// Schema version for `audit_log.exported`.
pub const AUDIT_LOG_EXPORTED_VERSION: i16 = 1;

/// Event kinds owned by `lorebay-audit` for consumers that name the kinds they record.
pub fn event_kinds() -> BTreeMap<String, Vec<i16>> {
    BTreeMap::from([(
        AUDIT_LOG_EXPORTED_KIND.to_owned(),
        vec![AUDIT_LOG_EXPORTED_VERSION],
    )])
}

pub(crate) struct CsvFilter {
    pub person: Option<String>,
    pub actor_kind: Option<ActorKind>,
    pub kinds: Option<Vec<String>>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

pub(crate) async fn csv_export_response(
    auth: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    filter: CsvFilter,
) -> Result<Response, AuthProblem> {
    let refreshed = record_export_event(auth, caller, namespace, filter.person.as_deref()).await?;
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(|error| read_problem(&error, "begin audit CSV export read"))?;
    let context = match check_audit_read(
        &auth.library,
        &tx,
        &refreshed,
        namespace,
        filter.person.as_deref(),
    )
    .await
    {
        Ok(context) => context,
        Err(error) => {
            let _ = tx.rollback().await;
            return Err(space_problem(error));
        }
    };
    let visible_spaces = active_member_space_subquery(context.tenant_id, context.caller_person_id);
    Ok(build_csv_response(tx, context, visible_spaces, filter))
}

async fn record_export_event(
    auth: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    person_filter: Option<&str>,
) -> Result<Caller, AuthProblem> {
    let raw_caller = caller.library_caller();
    auth.database
        .write(async |tx| {
            let (refreshed, context) =
                check_audit_export_write(&auth.library, tx, &raw_caller, namespace, person_filter)
                    .await
                    .map_err(ExportWriteError::Access)?;
            let channel = refreshed.channel.unwrap_or(ActorChannel::WebApi);
            let event = Event::builder()
                .id(Uuid::now_v7())
                .kind(AUDIT_LOG_EXPORTED_KIND)
                .schema_version(AUDIT_LOG_EXPORTED_VERSION)
                .operation("ExportAuditEvents")
                .occurred_at(Utc::now())
                .tenant_id(Some(context.tenant_id))
                .actor(Some(
                    Actor::builder()
                        .kind(ActorKind::Person)
                        .channel(channel)
                        .person_id(context.caller_person_id)
                        .build(),
                ))
                .refs(Refs::default())
                .build();
            let names = BTreeMap::from([
                (context.tenant_id, context.tenant_name),
                (context.caller_person_id, context.caller_name),
            ]);
            keep_moment_facts(tx, &event, &names).await?;
            auth.library
                .events()
                .append(tx, &[event])
                .await
                .map_err(ExportWriteError::Event)?;
            Ok::<_, ExportWriteError>(refreshed)
        })
        .await
        .map_err(write_problem)
}

fn build_csv_response(
    tx: DatabaseTransaction,
    context: AuditContext,
    visible_spaces: SelectStatement,
    filter: CsvFilter,
) -> Response {
    let state = CsvStreamState {
        tx: Some(tx),
        context,
        visible_spaces,
        filter,
        cursor: None,
        header_sent: false,
        finished: false,
    };
    let stream = unfold(state, next_csv_chunk);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"audit-log.csv\""),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox"),
    );
    (StatusCode::OK, headers, Body::from_stream(stream)).into_response()
}

const CSV_BATCH_SIZE: u64 = 100;
const CSV_HEADER: &str = "event_id,occurred_at,kind,actor_kind,actor_person_id,actor_person_name,actor_agent_id,actor_agent_name,actor_token_id,actor_token_name,target_kind,target_id,target_key,target_name,target_short_link,space_id,space_slug,space_name\r\n";

#[derive(Debug, Error)]
enum ExportWriteError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Event(#[from] EventError),
}

// Type-level invariant: the stream owns the single `RepeatableRead` transaction across all chunks.
struct CsvStreamState {
    tx: Option<DatabaseTransaction>,
    context: AuditContext,
    visible_spaces: SelectStatement,
    filter: CsvFilter,
    cursor: Option<AuditCursor>,
    header_sent: bool,
    finished: bool,
}

async fn next_csv_chunk(
    mut state: CsvStreamState,
) -> Option<(Result<Bytes, io::Error>, CsvStreamState)> {
    if state.finished {
        return None;
    }
    if !state.header_sent {
        state.header_sent = true;
        return Some((Ok(Bytes::from_static(CSV_HEADER.as_bytes())), state));
    }
    let Some(tx) = state.tx.as_ref() else {
        state.finished = true;
        return None;
    };
    let query = AuditQuery {
        tenant_id: state.context.tenant_id,
        actor_kind: state.filter.actor_kind.clone(),
        actor_person_id: state.context.filter_person_id,
        kinds: state.filter.kinds.as_deref(),
        from: state.filter.from,
        to: state.filter.to.map(AuditUpperBound::inclusive_millisecond),
        visible_spaces: Some(&state.visible_spaces),
        after: state.cursor.clone(),
        limit: CSV_BATCH_SIZE,
    };
    match read_csv_batch(tx, &state.context, &query).await {
        Ok((bytes, next)) => {
            if bytes.is_empty() || next.is_none() {
                close_read(state.tx.take()).await;
                state.finished = true;
            } else {
                state.cursor = next;
            }
            (!bytes.is_empty()).then_some((Ok(bytes), state))
        }
        Err(error) => {
            tracing::error!(%error, "audit CSV export batch failed");
            close_read(state.tx.take()).await;
            state.finished = true;
            Some((Err(io::Error::other(error)), state))
        }
    }
}

async fn read_csv_batch(
    tx: &DatabaseTransaction,
    context: &AuditContext,
    query: &AuditQuery<'_>,
) -> Result<(Bytes, Option<AuditCursor>), DbErr> {
    let page = list_audit_entries(tx, query).await?;
    if page.items.is_empty() {
        return Ok((Bytes::new(), None));
    }
    let items = hydrate_audit_items(tx, context.tenant_id, &context.web_base, &page.items).await?;
    let mut out = String::new();
    for item in &items {
        write_csv_row(&mut out, item);
    }
    Ok((Bytes::from(out), page.next))
}

async fn close_read(tx: Option<DatabaseTransaction>) {
    if let Some(tx) = tx {
        let _ = tx.commit().await;
    }
}

fn write_csv_row(out: &mut String, item: &AuditEventItem) {
    let occurred_at = item_occurred_at_string(item);
    let (actor_kind, person_id, person_name, agent_id, agent_name, token_id, token_name) =
        csv_actor(&item.actor);
    let (target_kind, target_id, target_key, target_name, target_short_link) = match &item.target {
        Some(target) => (
            target.kind.as_str(),
            target.id.as_str(),
            target.key.as_deref().unwrap_or(""),
            target.name.as_deref().unwrap_or(""),
            target.short_link.as_deref().unwrap_or(""),
        ),
        None => ("", "", "", "", ""),
    };
    let (space_id, space_slug, space_name) = match &item.space {
        Some(space) => (
            space.id.as_str(),
            space.slug.as_deref().unwrap_or(""),
            space.name.as_deref().unwrap_or(""),
        ),
        None => ("", "", ""),
    };
    let fields = [
        item.event_id.as_str(),
        occurred_at.as_str(),
        item.kind.as_str(),
        actor_kind,
        person_id,
        person_name,
        agent_id,
        agent_name,
        token_id,
        token_name,
        target_kind,
        target_id,
        target_key,
        target_name,
        target_short_link,
        space_id,
        space_slug,
        space_name,
    ];
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_csv_field(out, field);
    }
    out.push_str("\r\n");
}

fn csv_actor(actor: &AuditActor) -> (&'static str, &str, &str, &str, &str, &str, &str) {
    match actor {
        AuditActor::Person { person } => (
            "person",
            person.id.as_str(),
            person.name.as_deref().unwrap_or(""),
            "",
            "",
            "",
            "",
        ),
        AuditActor::Agent { agent, sponsor } => (
            "agent",
            sponsor.id.as_str(),
            sponsor.name.as_deref().unwrap_or(""),
            agent.id.as_str(),
            agent.name.as_deref().unwrap_or(""),
            "",
            "",
        ),
        AuditActor::Token { person, token } => (
            "token",
            person.id.as_str(),
            person.name.as_deref().unwrap_or(""),
            "",
            "",
            token.id.as_str(),
            token.name.as_deref().unwrap_or(""),
        ),
        AuditActor::Lorebay => ("lorebay", "", "", "", "", "", ""),
    }
}

fn push_csv_field(out: &mut String, value: &str) {
    if value.contains([',', '"', '\n', '\r']) {
        out.push('"');
        for ch in value.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
    } else {
        out.push_str(value);
    }
}

fn read_problem(error: &DbErr, operation: &'static str) -> AuthProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}

fn write_problem(error: WriteError<ExportWriteError>) -> AuthProblem {
    match error {
        WriteError::Timeout(error) => {
            tracing::warn!(%error, "record audit export event timed out");
            server_timeout().into()
        }
        WriteError::Database(error) => {
            tracing::error!(%error, "record audit export event failed");
            server_internal().into()
        }
        WriteError::Operation(ExportWriteError::Access(error)) => space_problem(error),
        WriteError::Operation(error) => {
            tracing::error!(%error, "record audit export event failed");
            server_internal().into()
        }
    }
}
