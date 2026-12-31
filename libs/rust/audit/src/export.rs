use std::collections::BTreeMap;
use std::io;

use axum::body::Body;
use axum::http::header;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::stream::unfold;
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_config::Group;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AuditContext, Caller, Event, EventError, FactName, Refs,
    SpaceAccessError, active_member_space_subquery, check_audit_export_write, check_audit_read,
    keep_moment_facts,
};
use lorebay_database::begin_read;
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::DbErr;
use sea_orm::sea_query::SelectStatement;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::present::{
    AuditActor, AuditEventItem, AuditPerson, hydrate_audit_items, item_occurred_at_string,
};
use crate::routes::{internal, space_problem};
use crate::{
    AuditCursor, AuditQuery, AuditUpperBound, HiddenAuditCounts, count_hidden_audit_entries,
    list_audit_entries,
};

/// Event kind emitted when a caller exports an organization's audit log as CSV.
pub const AUDIT_LOG_EXPORTED_KIND: &str = "audit_log.exported";
/// Schema version for `audit_log.exported`.
pub const AUDIT_LOG_EXPORTED_VERSION: i16 = 1;

/// Rows per audit export read, from the server capacity tables.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuditExportBatch(pub u64);

impl AuditExportBatch {
    /// Checks `audit_export` through the `capacity.advanced.batches` group.
    pub fn check(written: Option<i64>, group: &mut Group<'_>) -> Self {
        Self(
            group
                .count("audit_export", written, Self::default().0, 10..=1_000)
                .value,
        )
    }
}

impl Default for AuditExportBatch {
    fn default() -> Self {
        Self(100)
    }
}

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
    batch: AuditExportBatch,
) -> Result<Response, AuthProblem> {
    let (refreshed, exported_at, pinned_person) =
        record_export_event(auth, caller, namespace, filter.person.as_deref()).await?;
    let to = effective_upper_bound(filter.to, exported_at);
    let tx = begin_read(auth.database.connection())
        .await
        .map_err(|error| internal(&error, "begin audit CSV export read"))?;
    let mut context = match check_audit_read(&auth.library, &tx, &refreshed, namespace, None).await
    {
        Ok(context) => context,
        Err(error) => {
            let _ = tx.rollback().await;
            return Err(space_problem(error));
        }
    };
    context.filter_person_id = pinned_person;
    let visible = active_member_space_subquery(
        context.tenant_id,
        context.caller_person_id,
        context.token_space,
    );
    let query = csv_audit_query(&context, &filter, to, &visible, (None, 0));
    let hidden = match count_hidden_audit_entries(&tx, &query).await {
        Ok(hidden) => hidden,
        Err(error) => {
            let _ = tx.rollback().await;
            return Err(internal(&error, "count hidden audit entries"));
        }
    };
    tx.commit()
        .await
        .map_err(|error| internal(&error, "finish audit CSV export authorization"))?;
    Ok(build_csv_response(
        auth.clone(),
        refreshed,
        namespace.to_owned(),
        filter,
        (to, hidden, pinned_person, batch),
    ))
}

async fn record_export_event(
    auth: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    person_filter: Option<&str>,
) -> Result<(Caller, DateTime<Utc>, Option<Option<Uuid>>), AuthProblem> {
    let raw_caller = caller.library_caller();
    let tx = auth
        .database
        .begin_write()
        .await
        .map_err(|error| internal(&error, "begin audit export write"))?;
    let result = async {
        let (refreshed, context) =
            check_audit_export_write(&auth.library, &tx, &raw_caller, namespace, person_filter)
                .await
                .map_err(ExportError::Access)?;
        let channel = refreshed.channel.unwrap_or(ActorChannel::WebApi);
        let exported_at = Utc::now();
        let event = Event::builder()
            .id(Uuid::now_v7())
            .kind(AUDIT_LOG_EXPORTED_KIND)
            .schema_version(AUDIT_LOG_EXPORTED_VERSION)
            .operation("ExportAuditEvents")
            .occurred_at(exported_at)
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
        let pinned_person = context.filter_person_id;
        let names = export_fact_names(context);
        keep_moment_facts(&tx, &event, &names).await?;
        auth.library.events().append(&tx, &[event]).await?;
        Ok::<_, ExportError>((refreshed, exported_at, pinned_person))
    }
    .await;
    match result {
        Ok(refreshed) => {
            auth.library
                .finish_write(tx, &[], None)
                .await
                .map_err(|error| internal(error.as_ref(), "commit audit export write"))?;
            Ok(refreshed)
        }
        Err(error) => {
            if let Err(cause) = tx.rollback().await {
                tracing::warn!(%cause, "could not roll back audit export write");
            }
            Err(write_problem(error))
        }
    }
}

fn build_csv_response(
    auth: AuthState,
    caller: Caller,
    namespace: String,
    filter: CsvFilter,
    (to, hidden, pinned_person, batch): (
        AuditUpperBound,
        HiddenAuditCounts,
        Option<Option<Uuid>>,
        AuditExportBatch,
    ),
) -> Response {
    let state = CsvStreamState {
        batch,
        auth,
        caller,
        namespace,
        filter,
        pinned_person,
        to,
        cursor: None,
        header_sent: false,
        finished: false,
    };
    let stream = unfold(state, next_csv_chunk);
    let mut headers = HeaderMap::new();
    headers.insert(HIDDEN_EVENTS_HEADER, HeaderValue::from(hidden.events));
    headers.insert(
        HIDDEN_PRIVATE_SPACES_HEADER,
        HeaderValue::from(hidden.private_spaces),
    );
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

const HIDDEN_EVENTS_HEADER: HeaderName = HeaderName::from_static("lorebay-hidden-events");
const HIDDEN_PRIVATE_SPACES_HEADER: HeaderName =
    HeaderName::from_static("lorebay-hidden-private-spaces");

const CSV_HEADER: &str = "event_id,occurred_at,kind,actor_kind,actor_person_id,actor_person_name,actor_person_former,actor_agent_id,actor_agent_name,actor_token_id,actor_token_name,target_kind,target_id,target_key,target_name,target_former,target_short_link,space_id,space_slug,space_name,actor_operator_name,actor_operator_reason\r\n";

#[derive(Debug, Error)]
enum ExportError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Event(#[from] EventError),
}

struct CsvStreamState {
    batch: AuditExportBatch,
    auth: AuthState,
    caller: Caller,
    namespace: String,
    filter: CsvFilter,
    pinned_person: Option<Option<Uuid>>,
    to: AuditUpperBound,
    cursor: Option<AuditCursor>,
    header_sent: bool,
    finished: bool,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CsvActor<'a> {
    kind: &'static str,
    person_id: &'a str,
    person_name: &'a str,
    person_former: &'static str,
    agent_id: &'a str,
    agent_name: &'a str,
    token_id: &'a str,
    token_name: &'a str,
    operator_name: &'a str,
    operator_reason: &'a str,
}

fn export_fact_names(context: AuditContext) -> BTreeMap<Uuid, FactName> {
    BTreeMap::from([
        (
            context.tenant_id,
            FactName {
                name: context.tenant_name,
                scopes: Vec::new(),
            },
        ),
        (
            context.caller_person_id,
            FactName {
                name: context.caller_name,
                scopes: vec![Scope {
                    kind: ScopeKind::Record,
                    id: context.caller_person_id,
                }],
            },
        ),
    ])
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
    match read_csv_batch(&state).await {
        Ok((bytes, next)) => {
            state.finished = bytes.is_empty() || next.is_none();
            state.cursor = next;
            (!bytes.is_empty()).then_some((Ok(bytes), state))
        }
        Err(error) => {
            if matches!(&error, ExportError::Access(_)) {
                tracing::warn!(%error, "audit CSV export access lost");
            } else {
                tracing::error!(%error, "audit CSV export batch failed");
            }
            state.finished = true;
            Some((Err(io::Error::other(error)), state))
        }
    }
}

async fn read_csv_batch(
    state: &CsvStreamState,
) -> Result<(Bytes, Option<AuditCursor>), ExportError> {
    let tx = begin_read(state.auth.database.connection()).await?;
    let result = async {
        let mut context = check_audit_read(
            &state.auth.library,
            &tx,
            &state.caller,
            &state.namespace,
            None,
        )
        .await?;
        context.filter_person_id = state.pinned_person;
        let visible = active_member_space_subquery(
            context.tenant_id,
            context.caller_person_id,
            context.token_space,
        );
        let query = csv_audit_query(
            &context,
            &state.filter,
            state.to,
            &visible,
            (state.cursor.clone(), state.batch.0),
        );
        let page = list_audit_entries(&tx, &query).await?;
        let items = hydrate_audit_items(&tx, &context, &page.items).await?;
        let mut out = String::new();
        for item in &items {
            write_csv_row(&mut out, item);
        }
        Ok::<_, ExportError>((Bytes::from(out), page.next))
    }
    .await;
    tx.commit().await?;
    result
}

fn effective_upper_bound(to: Option<DateTime<Utc>>, exported_at: DateTime<Utc>) -> AuditUpperBound {
    match to.map(AuditUpperBound::inclusive_millisecond) {
        Some(AuditUpperBound::Exclusive(to)) if to <= exported_at => AuditUpperBound::Exclusive(to),
        Some(AuditUpperBound::Inclusive(to)) if to < exported_at => AuditUpperBound::Inclusive(to),
        _ => AuditUpperBound::Inclusive(exported_at),
    }
}

fn csv_audit_query<'a>(
    context: &AuditContext,
    filter: &'a CsvFilter,
    to: AuditUpperBound,
    visible: &'a SelectStatement,
    (after, limit): (Option<AuditCursor>, u64),
) -> AuditQuery<'a> {
    AuditQuery {
        tenant_id: context.tenant_id,
        actor_kind: filter.actor_kind.clone(),
        actor_person_id: context.filter_person_id,
        kinds: filter.kinds.as_deref(),
        from: filter.from,
        to: Some(to),
        visible_spaces: Some(visible),
        after,
        limit,
    }
}

fn write_csv_row(out: &mut String, item: &AuditEventItem) {
    let occurred_at = item_occurred_at_string(item);
    let actor = csv_actor(&item.actor);
    let (target_kind, target_id, target_key, target_name, target_former, target_short_link) =
        match &item.target {
            Some(target) => (
                target.kind.as_str(),
                target.id.as_str(),
                target.key.as_deref().unwrap_or(""),
                target.name.as_deref().unwrap_or(""),
                csv_former(target.former),
                target.short_link.as_deref().unwrap_or(""),
            ),
            None => ("", "", "", "", "", ""),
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
        actor.kind,
        actor.person_id,
        actor.person_name,
        actor.person_former,
        actor.agent_id,
        actor.agent_name,
        actor.token_id,
        actor.token_name,
        target_kind,
        target_id,
        target_key,
        target_name,
        target_former,
        target_short_link,
        space_id,
        space_slug,
        space_name,
        actor.operator_name,
        actor.operator_reason,
    ];
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_csv_field(out, field);
    }
    out.push_str("\r\n");
}

fn csv_actor(actor: &AuditActor) -> CsvActor<'_> {
    match actor {
        AuditActor::Person { person } => csv_person("person", person),
        AuditActor::Agent { agent, sponsor } => CsvActor {
            agent_id: &agent.id,
            agent_name: agent.name.as_deref().unwrap_or(""),
            ..csv_person("agent", sponsor)
        },
        AuditActor::Token { person, token } => CsvActor {
            token_id: &token.id,
            token_name: token.name.as_deref().unwrap_or(""),
            ..csv_person("token", person)
        },
        AuditActor::Lorebay => CsvActor {
            kind: "lorebay",
            ..CsvActor::default()
        },
        AuditActor::Operator { name, reason } => CsvActor {
            kind: "operator",
            operator_name: name,
            operator_reason: reason,
            ..CsvActor::default()
        },
    }
}

fn csv_person<'a>(kind: &'static str, person: &'a AuditPerson) -> CsvActor<'a> {
    CsvActor {
        kind,
        person_id: &person.id,
        person_name: person.name.as_deref().unwrap_or(""),
        person_former: csv_former(person.former),
        ..CsvActor::default()
    }
}

fn csv_former(former: Option<bool>) -> &'static str {
    if former == Some(true) { "true" } else { "" }
}

fn push_csv_field(out: &mut String, value: &str) {
    let quoted = value.contains([',', '"', '\n', '\r']);
    if quoted {
        out.push('"');
    }
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        out.push('\'');
    }
    for ch in value.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    if quoted {
        out.push('"');
    }
}

fn write_problem(error: ExportError) -> AuthProblem {
    match error {
        ExportError::Access(error) => space_problem(error),
        error => internal(&error, "record audit export event"),
    }
}
