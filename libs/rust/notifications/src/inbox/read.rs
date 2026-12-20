use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, anyhow};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_auth::raise_display_revision_in;
use lorebay_core::{
    CallTarget, Caller, CallerError, InboxRecordRef, InboxScope, LibraryState, SpaceAccessError,
    SpaceError, Write, WriteCall, WriteOperation, Written, inbox_scope_in, read_inbox_record,
    write_once,
};
use lorebay_database::cursor_timestamp;
use lorebay_http::{IdempotencyError, KeyedWrite, RecordedOutcome};
use lorebay_types::{
    CursorBinding, CursorError, KeysetPosition, SortKey, decode_keyset_cursor,
    encode_keyset_cursor, sha256_hex,
};
use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr};
use serde_json::Value;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::render::{
    InboxListItemResponse, InboxPageResponse, InboxRecordResponse, InboxSpaceResponse,
    InboxUpdateResponse, RenderCandidate, RenderedUpdate, build_list_item, build_update_detail,
    record_key, record_response, render_context_for, render_context_in, render_text,
};
use super::{MarkWork, ReadState, mark_in};
use crate::directory::RecipientDirectory;
use crate::pipeline::BusPublish;
use crate::repository::notification::{InboxBatchQuery, NotificationRows, StoredUpdate};
use crate::{
    CommentNoticeFacts, CurrentNotification, Fields, KindGroup, NotificationCandidate,
    NotificationReadKind, NotificationReader, NotificationRefs, NotificationSource,
    NotificationsState, RenderContext, RenderedText, UPDATE_RETENTION, UpdateKind,
    parse_update_code,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum InboxOrder {
    #[default]
    Newest,
    Oldest,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxListOptions {
    pub(crate) account_id: Uuid,
    #[builder(default = None)]
    pub(crate) after: Option<String>,
    #[builder(default = None)]
    pub(crate) agent: Option<Uuid>,
    #[builder(default = None)]
    pub(crate) cursor: Option<String>,
    pub(crate) include_read: bool,
    #[builder(default = None)]
    pub(crate) kind: Option<KindGroup>,
    pub(crate) limit: u8,
    pub(crate) order: InboxOrder,
    #[builder(default = None)]
    pub(crate) space: Option<Uuid>,
    #[builder(default = None)]
    pub(crate) unread: Option<bool>,
}

#[derive(Debug, Error)]
pub(crate) enum InboxReadError {
    #[error("invalid after cursor")]
    InvalidAfter,
    #[error("invalid update code")]
    InvalidCode,
    #[error("invalid list cursor")]
    InvalidCursor,
    #[error("update {0} not found")]
    NotFound(String),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum InboxMarkTarget {
    Single {
        code: String,
        raw: String,
        read: bool,
    },
    Through {
        code: String,
        raw: String,
    },
}

#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MarkInboxCall<'a> {
    pub(crate) account_id: Uuid,
    pub(crate) caller: &'a Caller,
    #[builder(default = None)]
    pub(crate) keyed: Option<&'a KeyedWrite>,
    pub(crate) library: &'a LibraryState,
    pub(crate) namespace: &'a str,
    pub(crate) target: &'a InboxMarkTarget,
}

#[derive(Debug, Error)]
pub(crate) enum InboxMarkError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("update {0} not found")]
    NotFound(String),
    #[error(transparent)]
    Scope(#[from] SpaceAccessError),
    #[error(transparent)]
    Space(#[from] SpaceError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl From<MarkWork> for InboxMarkError {
    fn from(error: MarkWork) -> Self {
        match error {
            MarkWork::Database(error) => Self::Database(error),
            MarkWork::Publish(BusPublish(error)) => Self::Unavailable(error),
        }
    }
}

impl From<InboxReadError> for InboxMarkError {
    fn from(error: InboxReadError) -> Self {
        match error {
            InboxReadError::NotFound(id) => Self::NotFound(id),
            InboxReadError::Unavailable(error) => Self::Unavailable(error),
            other => Self::Unavailable(other.into()),
        }
    }
}

impl InboxOrder {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Newest => "newest",
            Self::Oldest => "oldest",
        }
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "newest" => Some(Self::Newest),
            "oldest" => Some(Self::Oldest),
            _ => None,
        }
    }
}

pub(crate) fn parse_inbox_code(raw: &str) -> Option<String> {
    if raw.trim() != raw
        || !(7..=11).contains(&raw.len())
        || !raw.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("up_"))
    {
        return None;
    }
    parse_update_code(raw)
}

pub(crate) async fn list_inbox_page(
    state: &NotificationsState,
    scope: &InboxScope,
    options: &InboxListOptions,
    caller: &Caller,
) -> Result<InboxPageResponse, InboxReadError> {
    let reader = InboxReader::new(state, scope, options.account_id, caller)?;
    let base = render_context_for(state, scope, options.account_id).await?;
    let hash = filter_hash(options, scope);
    let list_b = binding(&format!("inbox:{hash}"), options.account_id);
    let pos_b = binding(&format!("inbox-pos:{hash}"), options.account_id);
    let after_id = reader.start_id(options, &base, &list_b, &pos_b).await?;
    let filter = reader.filter(
        options.kind,
        options.space,
        options.agent,
        options.unread.unwrap_or(false),
    );
    let page_window = PageWindow {
        include_read: options.include_read,
        limit: usize::from(options.limit),
        pos_binding: &pos_b,
    };
    let page = reader
        .scan(&ScanRequest {
            after: after_id,
            base: &base,
            filter: &filter,
            order: options.order,
            page: Some(page_window),
        })
        .await?;
    let total = if after_id.is_none() {
        page.total
    } else {
        reader
            .scan(&ScanRequest {
                after: None,
                base: &base,
                filter: &filter,
                order: InboxOrder::Newest,
                page: None,
            })
            .await?
            .total
    };
    let next_cursor = page
        .more
        .then_some(page.last)
        .flatten()
        .map(|(at, id)| encode_pos(&list_b, at, id));
    Ok(InboxPageResponse {
        items: page.items,
        namespace: InboxSpaceResponse {
            id: scope.tenant_id.to_string(),
            name: scope.tenant_name.clone(),
            slug: scope.tenant_slug.clone(),
        },
        next_cursor,
        total,
    })
}

pub(crate) async fn show_inbox_update(
    state: &NotificationsState,
    scope: &InboxScope,
    account_id: Uuid,
    raw_code: &str,
    caller: &Caller,
) -> Result<InboxUpdateResponse, InboxReadError> {
    let canonical = parse_inbox_code(raw_code).ok_or(InboxReadError::InvalidCode)?;
    let reader = InboxReader::new(state, scope, account_id, caller)?;
    let base = render_context_for(state, scope, account_id).await?;
    let resolved = reader
        .visible_code(&canonical, &base)
        .await?
        .ok_or_else(|| InboxReadError::NotFound(raw_code.to_owned()))?;
    let records = reader
        .records(&resolved.update, &resolved.fields, resolved.comment)
        .await?;
    let item = RenderedUpdate {
        fields: &resolved.fields,
        kind: &resolved.kind,
        names: &resolved.names,
        rendered: &resolved.rendered,
        update: &resolved.update,
    };
    Ok(build_update_detail(
        scope,
        &item,
        records,
        state.web_base.as_ref(),
    ))
}

pub(crate) async fn inbox_unread_for_scope(
    state: &NotificationsState,
    scope: &InboxScope,
    account_id: Uuid,
    caller: &Caller,
) -> Result<u64, InboxReadError> {
    let reader = InboxReader::new(state, scope, account_id, caller)?;
    let base = render_context_for(state, scope, account_id).await?;
    let filter = reader.filter(None, None, None, true);
    Ok(reader
        .scan(&ScanRequest {
            after: None,
            base: &base,
            filter: &filter,
            order: InboxOrder::Newest,
            page: None,
        })
        .await?
        .total)
}

pub(crate) async fn mark_inbox_read(
    state: &NotificationsState,
    call: MarkInboxCall<'_>,
) -> Result<usize, InboxMarkError> {
    let write_call = WriteCall {
        caller: call.caller,
        keyed: call.keyed,
        operation: WriteOperation::MarkInboxRead,
        target: CallTarget::None,
    };
    let written = write_once(call.library, write_call, async |write| {
        mark_inbox_in_tx(write, state, &call).await
    })
    .await?;
    let (marked, should_drain) = match written {
        Written::First(marked) => (marked, marked > 0),
        Written::Repeated(outcome) => (outcome.result_ids.len(), !outcome.result_ids.is_empty()),
    };
    if should_drain && let Err(error) = state.bus.drain(&state.database, Duration::ZERO).await {
        tracing::warn!(%error, "Inbox mark-read committed, but draining hints failed");
    }
    Ok(marked)
}

async fn mark_inbox_in_tx(
    write: &mut Write<'_>,
    state: &NotificationsState,
    call: &MarkInboxCall<'_>,
) -> Result<(usize, RecordedOutcome), InboxMarkError> {
    write
        .begin_operation(call.caller, WriteOperation::MarkInboxRead, CallTarget::None)
        .await??;
    let tx = write.transaction();
    let scope = inbox_scope_in(tx, call.caller, call.namespace).await?;
    let reader = InboxReader::in_tx(tx, state, &scope, call.account_id, call.caller)?;
    let base = render_context_in(tx, state, &scope, call.account_id).await?;
    let now = DateTime::<Utc>::from(state.clock.now());
    let (canonical, raw, read_state, through) = match call.target {
        InboxMarkTarget::Single { code, raw, read } => (
            code.as_str(),
            raw.as_str(),
            if *read {
                ReadState::Read(now)
            } else {
                ReadState::Unread
            },
            false,
        ),
        InboxMarkTarget::Through { code, raw } => {
            (code.as_str(), raw.as_str(), ReadState::Read(now), true)
        }
    };
    let anchor = reader
        .visible_code(canonical, &base)
        .await?
        .ok_or_else(|| InboxMarkError::NotFound(raw.to_owned()))?;
    let ids = if through {
        collect_through_ids(&reader, &base, &anchor.update).await?
    } else {
        vec![anchor.update.row.id]
    };
    let changed = mark_in(tx, state.bus.as_ref(), call.account_id, &ids, read_state).await?;
    if !changed.is_empty() {
        raise_display_revision_in(tx, call.account_id).await?;
    }
    write.finish_without_record();
    let marked = changed.len();
    Ok((
        marked,
        RecordedOutcome {
            status: 200_u16,
            result_ids: changed,
            erasure_entry_id: None,
        },
    ))
}

async fn collect_through_ids(
    reader: &InboxReader<'_>,
    base: &RenderContext,
    anchor: &StoredUpdate,
) -> Result<Vec<Uuid>, InboxMarkError> {
    let mut ids = Vec::new();
    if !anchor.read {
        ids.push(anchor.row.id);
    }
    let filter = reader.filter(None, None, None, true);
    let older = reader
        .scan(&ScanRequest {
            after: Some((anchor.row.occurred_at.to_utc(), anchor.row.id)),
            base,
            filter: &filter,
            order: InboxOrder::Newest,
            page: None,
        })
        .await?;
    ids.extend(older.ids);
    Ok(ids)
}

#[derive(Clone, Copy)]
enum InboxDb<'a> {
    Pool(&'a DatabaseConnection),
    Tx(&'a DatabaseTransaction),
}

impl InboxDb<'_> {
    async fn find_code(&self, account_id: Uuid, code: &str) -> Result<Option<StoredUpdate>, DbErr> {
        match self {
            Self::Pool(conn) => {
                NotificationRows::new(*conn)
                    .find_code(account_id, code)
                    .await
            }
            Self::Tx(tx) => NotificationRows::new(*tx).find_code(account_id, code).await,
        }
    }

    async fn inbox_batch(&self, query: &InboxBatchQuery<'_>) -> Result<Vec<StoredUpdate>, DbErr> {
        match self {
            Self::Pool(conn) => NotificationRows::new(*conn).inbox_batch(query).await,
            Self::Tx(tx) => NotificationRows::new(*tx).inbox_batch(query).await,
        }
    }

    async fn read_notifications(
        &self,
        directory: &dyn RecipientDirectory,
        reader: &NotificationReader,
        candidates: &[NotificationCandidate],
    ) -> Result<HashMap<Uuid, CurrentNotification>> {
        match self {
            Self::Pool(conn) => {
                let _ = conn;
                directory.read_notifications(reader, candidates).await
            }
            Self::Tx(tx) => {
                directory
                    .read_notifications_in(tx, reader, candidates)
                    .await
            }
        }
    }

    async fn moment_facts(
        &self,
        directory: &dyn RecipientDirectory,
        reader: &NotificationReader,
        event_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>> {
        match self {
            Self::Pool(conn) => {
                let _ = conn;
                directory.moment_facts(reader, event_ids).await
            }
            Self::Tx(tx) => directory.moment_facts_in(tx, reader, event_ids).await,
        }
    }
}

const MAX_SQL_SPACES: usize = 400;
const SCAN_BATCH: u64 = 100;

struct InboxReader<'a> {
    account_id: Uuid,
    cutoff: DateTime<Utc>,
    db: InboxDb<'a>,
    reader: NotificationReader,
    scope: &'a InboxScope,
    state: &'a NotificationsState,
    visible: Vec<Uuid>,
}

#[derive(Clone, Copy)]
struct PageWindow<'a> {
    include_read: bool,
    limit: usize,
    pos_binding: &'a CursorBinding,
}

struct RenderedResolved {
    comment: Option<Box<CommentNoticeFacts>>,
    fields: Fields,
    kind: UpdateKind,
    names: BTreeMap<Uuid, String>,
    rendered: RenderedText,
    update: StoredUpdate,
}

struct Resolved {
    comment: Option<Box<CommentNoticeFacts>>,
    fields: Fields,
    kind: UpdateKind,
    names: BTreeMap<Uuid, String>,
    update: StoredUpdate,
}

struct ScanFilter {
    agent: Option<Uuid>,
    kind: Option<KindGroup>,
    space: Option<Uuid>,
    type_keys: Vec<String>,
    unread_only: bool,
}

struct ScanOutcome {
    ids: Vec<Uuid>,
    items: Vec<InboxListItemResponse>,
    last: Option<(DateTime<Utc>, Uuid)>,
    more: bool,
    total: u64,
}

struct ScanRequest<'a> {
    after: Option<(DateTime<Utc>, Uuid)>,
    base: &'a RenderContext,
    filter: &'a ScanFilter,
    order: InboxOrder,
    page: Option<PageWindow<'a>>,
}

struct ScanState {
    ids: Vec<Uuid>,
    items: Vec<InboxListItemResponse>,
    last: Option<(DateTime<Utc>, Uuid)>,
    more: bool,
    total: u64,
}

impl<'a> InboxReader<'a> {
    fn new(
        state: &'a NotificationsState,
        scope: &'a InboxScope,
        account_id: Uuid,
        caller: &Caller,
    ) -> Result<Self> {
        Self::with_db(
            InboxDb::Pool(state.database.connection()),
            state,
            scope,
            account_id,
            caller,
        )
    }

    fn in_tx(
        tx: &'a DatabaseTransaction,
        state: &'a NotificationsState,
        scope: &'a InboxScope,
        account_id: Uuid,
        caller: &Caller,
    ) -> Result<Self> {
        Self::with_db(InboxDb::Tx(tx), state, scope, account_id, caller)
    }

    fn with_db(
        db: InboxDb<'a>,
        state: &'a NotificationsState,
        scope: &'a InboxScope,
        account_id: Uuid,
        caller: &Caller,
    ) -> Result<Self> {
        let now = DateTime::<Utc>::from(state.clock.now());
        let cutoff = now - TimeDelta::from_std(UPDATE_RETENTION)?;
        Ok(Self {
            account_id,
            cutoff,
            db,
            reader: NotificationReader {
                account_id,
                tenant_id: Some(scope.tenant_id),
                person_id: Some(scope.person_id),
                caller: Some(caller.clone()),
            },
            scope,
            state,
            visible: scope.visible_space_ids().into_iter().collect(),
        })
    }

    fn filter(
        &self,
        kind: Option<KindGroup>,
        space: Option<Uuid>,
        agent: Option<Uuid>,
        unread_only: bool,
    ) -> ScanFilter {
        let type_keys = self
            .state
            .registry
            .types()
            .filter(|n| n.surface.is_none_or(|s| self.state.released.contains(s)))
            .filter(|n| {
                n.all_policies().any(|p| {
                    p.update_kind
                        .as_ref()
                        .is_some_and(|k| kind.is_none_or(|g| k.group() == g))
                })
            })
            .map(|n| n.key.clone())
            .collect();
        ScanFilter {
            agent,
            kind,
            space,
            type_keys,
            unread_only,
        }
    }

    async fn start_id(
        &self,
        opts: &InboxListOptions,
        base: &RenderContext,
        list_b: &CursorBinding,
        pos_b: &CursorBinding,
    ) -> Result<Option<(DateTime<Utc>, Uuid)>, InboxReadError> {
        if opts.cursor.is_some() && opts.after.is_some() {
            return Err(InboxReadError::InvalidAfter);
        }
        if let Some(c) = opts.cursor.as_deref() {
            return decode_keyset_cursor(list_b, c)
                .ok()
                .and_then(position)
                .map(Some)
                .ok_or(InboxReadError::InvalidCursor);
        }
        let Some(raw) = opts.after.as_deref() else {
            return Ok(None);
        };
        match decode_keyset_cursor(pos_b, raw) {
            Ok(pos) => position(pos).map(Some).ok_or(InboxReadError::InvalidAfter),
            Err(CursorError::OtherBinding) => Err(InboxReadError::InvalidAfter),
            Err(CursorError::Malformed) => {
                let code = parse_inbox_code(raw).ok_or(InboxReadError::InvalidAfter)?;
                let row = self
                    .visible_code(&code, base)
                    .await?
                    .ok_or_else(|| InboxReadError::NotFound(raw.to_owned()))?
                    .update
                    .row;
                Ok(Some((row.occurred_at.to_utc(), row.id)))
            }
        }
    }

    async fn scan(&self, req: &ScanRequest<'_>) -> Result<ScanOutcome, InboxReadError> {
        let mut out = ScanState::new(req.page.map_or(0, |window| window.limit));
        let (mut scan_after, vis_sql) = (
            req.after,
            (self.visible.len() <= MAX_SQL_SPACES).then_some(self.visible.as_slice()),
        );
        loop {
            let batch = self
                .db
                .inbox_batch(&InboxBatchQuery {
                    account_id: self.account_id,
                    after: scan_after.map(|(at, id)| (at.fixed_offset(), id)),
                    agent_id: req.filter.agent,
                    limit: SCAN_BATCH,
                    newest_first: req.order == InboxOrder::Newest,
                    since: self.cutoff.fixed_offset(),
                    space_id: req.filter.space,
                    tenant_id: self.scope.tenant_id,
                    type_keys: Some(&req.filter.type_keys),
                    unread_only: req.filter.unread_only,
                    visible_spaces: vis_sql,
                })
                .await
                .map_err(anyhow::Error::from)?;
            let done = (batch.len() as u64) < SCAN_BATCH;
            scan_after = batch.last().map(|u| (u.row.occurred_at.to_utc(), u.row.id));
            let ready = self.evaluate_batch(batch, req.filter.kind).await?;
            self.collect_batch(ready, req, &mut out).await?;
            if done || (req.page.is_some() && req.after.is_some() && out.more) {
                return Ok(ScanOutcome {
                    ids: out.ids,
                    items: out.items,
                    last: out.last,
                    more: out.more,
                    total: out.total,
                });
            }
        }
    }

    async fn collect_batch(
        &self,
        ready: Vec<Resolved>,
        req: &ScanRequest<'_>,
        out: &mut ScanState,
    ) -> Result<(), InboxReadError> {
        if ready.is_empty() {
            return Ok(());
        }
        let evs: Vec<_> = ready
            .iter()
            .map(|i| i.update.row.event_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let kept = self
            .db
            .moment_facts(self.state.directory.as_ref(), &self.reader, &evs)
            .await?;
        for r in ready {
            let Some((names, rendered)) = render_text(
                self.state,
                req.base,
                RenderCandidate {
                    comment: r.comment,
                    current: r.names,
                    fields: &r.fields,
                    kept: &kept,
                    update: &r.update,
                },
            ) else {
                continue;
            };
            let item = RenderedUpdate {
                fields: &r.fields,
                kind: &r.kind,
                names: &names,
                rendered: &rendered,
                update: &r.update,
            };
            out.push_rendered(self.scope, &item, req.page);
            if req.page.is_some() && req.after.is_some() && out.more {
                break;
            }
        }
        Ok(())
    }

    async fn visible_code(
        &self,
        code: &str,
        base: &RenderContext,
    ) -> Result<Option<RenderedResolved>, InboxReadError> {
        let Some(u) = self
            .db
            .find_code(self.account_id, code)
            .await
            .map_err(anyhow::Error::from)?
        else {
            return Ok(None);
        };
        if u.row.tenant_id.is_some_and(|t| t != self.scope.tenant_id) {
            return Ok(None);
        }
        let Some(resolved) = self.evaluate_batch(vec![u], None).await?.pop() else {
            return Ok(None);
        };
        let kept = self
            .db
            .moment_facts(
                self.state.directory.as_ref(),
                &self.reader,
                &[resolved.update.row.event_id],
            )
            .await?;
        let Some((names, rendered)) = render_text(
            self.state,
            base,
            RenderCandidate {
                comment: resolved.comment.clone(),
                current: resolved.names,
                fields: &resolved.fields,
                kept: &kept,
                update: &resolved.update,
            },
        ) else {
            return Ok(None);
        };
        Ok(Some(RenderedResolved {
            comment: resolved.comment,
            fields: resolved.fields,
            kind: resolved.kind,
            names,
            rendered,
            update: resolved.update,
        }))
    }

    async fn evaluate_batch(
        &self,
        batch: Vec<StoredUpdate>,
        kind_filter: Option<KindGroup>,
    ) -> Result<Vec<Resolved>, InboxReadError> {
        let mut cands = Vec::new();
        let mut pending = Vec::new();
        for u in batch {
            if let Some((fields, kind, cand)) = self.prepare(&u, kind_filter) {
                cands.push(cand);
                pending.push((u, fields, kind));
            }
        }
        if cands.is_empty() {
            return Ok(Vec::new());
        }
        let cur = self
            .db
            .read_notifications(self.state.directory.as_ref(), &self.reader, &cands)
            .await?;
        let mut resolved = Vec::with_capacity(pending.len());
        for (update, fields, kind) in pending {
            match cur.get(&update.row.id) {
                Some(CurrentNotification::Ready(f)) => resolved.push(Resolved {
                    comment: f.comment.clone(),
                    fields,
                    kind,
                    names: f.names.clone(),
                    update,
                }),
                Some(CurrentNotification::Denied) => {}
                None | Some(CurrentNotification::Resolved) => {
                    return Err(InboxReadError::Unavailable(anyhow!(
                        "incomplete current notification state for {}",
                        update.row.id
                    )));
                }
            }
        }
        Ok(resolved)
    }

    fn prepare(
        &self,
        u: &StoredUpdate,
        kind_filter: Option<KindGroup>,
    ) -> Option<(Fields, UpdateKind, NotificationCandidate)> {
        let row = &u.row;
        if row.occurred_at.to_utc() < self.cutoff {
            return None;
        }
        let notice = self.state.registry.get(&row.type_key)?;
        if notice
            .surface
            .is_some_and(|s| !self.state.released.contains(s))
        {
            return None;
        }
        let fields: Fields = serde_json::from_value(row.fields.clone()).ok()?;
        let kind = notice.policy_for(&fields)?.update_kind?;
        if kind_filter.is_some_and(|g| kind.group() != g) {
            return None;
        }
        let refs = parse_refs(&row.object_refs)?;
        Some((
            fields,
            kind,
            NotificationCandidate {
                id: row.id,
                source: NotificationSource::Event {
                    id: row.event_id,
                    kind: None,
                    schema_version: None,
                },
                type_key: row.type_key.clone(),
                kind: NotificationReadKind::Notice,
                refs,
                space_id: row.space_id,
                agent_id: row.agent_id,
            },
        ))
    }

    async fn records(
        &self,
        u: &StoredUpdate,
        fields: &Fields,
        comment: Option<Box<CommentNoticeFacts>>,
    ) -> Result<Vec<InboxRecordResponse>> {
        if let Some(comment) = comment {
            return Ok(comment.records.into_iter().map(record_response).collect());
        }
        let (mut records, mut seen) = (Vec::new(), HashSet::new());
        if let Some(rec) = parse_refs(&u.row.object_refs).unwrap_or_default().record {
            let target = InboxRecordRef {
                id: rec.id,
                key: record_key(fields),
                kind: rec.kind,
            };
            if let Some(fact) =
                read_inbox_record(self.state.database.connection(), self.scope, &target).await?
            {
                seen.insert(fact.key.clone());
                records.push(record_response(fact));
            }
        }
        if let Some(canceled) = fields.0.get("canceled_tasks").and_then(Value::as_array) {
            for key in canceled
                .iter()
                .filter_map(Value::as_str)
                .filter(|t| !t.trim().is_empty())
            {
                if seen.insert(key.to_owned()) {
                    records.push(InboxRecordResponse {
                        id: None,
                        key: key.to_owned(),
                        kind: None,
                        read_command: None,
                        short_link: None,
                        state: None,
                        title: None,
                    });
                }
            }
        }
        Ok(records)
    }
}

impl ScanState {
    fn new(cap: usize) -> Self {
        Self {
            ids: Vec::new(),
            items: Vec::with_capacity(cap),
            last: None,
            more: false,
            total: 0,
        }
    }

    fn push_rendered(
        &mut self,
        scope: &InboxScope,
        item: &RenderedUpdate<'_>,
        page: Option<PageWindow<'_>>,
    ) {
        self.total += 1;
        let Some(window) = page else {
            self.ids.push(item.update.row.id);
            return;
        };
        if self.items.len() < window.limit {
            let (at, id) = (item.update.row.occurred_at.to_utc(), item.update.row.id);
            let pos = encode_pos(window.pos_binding, at, id);
            self.items
                .push(build_list_item(scope, item, pos, window.include_read));
            self.last = Some((at, id));
        } else {
            self.more = true;
        }
    }
}

fn parse_refs(value: &Value) -> Option<NotificationRefs> {
    if value.is_null() {
        Some(NotificationRefs::default())
    } else {
        serde_json::from_value(value.clone()).ok()
    }
}

fn filter_hash(opts: &InboxListOptions, scope: &InboxScope) -> String {
    sha256_hex(
        &serde_json::to_string(&(
            scope.tenant_id,
            opts.space,
            opts.kind.map(KindGroup::key),
            opts.agent,
            opts.order.as_str(),
            opts.unread.unwrap_or(false),
        ))
        .unwrap_or_default(),
    )
}

fn position(position: KeysetPosition) -> Option<(DateTime<Utc>, Uuid)> {
    match position.sort_key {
        SortKey::Time(at) => Some((cursor_timestamp(at)?, position.id)),
        _ => None,
    }
}

fn binding(list: &str, account: Uuid) -> CursorBinding {
    CursorBinding::builder()
        .list(list)
        .caller(account.to_string())
        .version(1_u16)
        .build()
}

fn encode_pos(binding: &CursorBinding, at: DateTime<Utc>, id: Uuid) -> String {
    encode_keyset_cursor(
        binding,
        &KeysetPosition {
            sort_key: SortKey::Time(at.into()),
            id,
        },
    )
}
