use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, anyhow};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    CallTarget, Caller, CallerError, DecisionTarget, InboxRecordFact, InboxRecordRef, InboxRecords,
    InboxScope, LibraryState, NotMe, NotMeRead, ProposalFacts, SpaceAccessError, SpaceError, Write,
    WriteCall, WriteOperation, Written, inbox_scope_in, inbox_task_record,
    read_authorized_inbox_record, read_inbox_record_links, read_inbox_records_in,
    read_not_me_states_within, write_once,
};
use lorebay_database::{begin_read, cursor_timestamp};
use lorebay_http::{IdempotencyError, KeyedWrite, RecordedOutcome};
use lorebay_messages::{Locale, Value as MessageValue};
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
    InboxListItemResponse, InboxPageResponse, InboxRecordResponse, InboxUpdateResponse,
    RenderCandidate, RenderedUpdate, build_list_item, build_update_detail, record_id, record_key,
    record_response, render_context_for, render_context_in, render_text,
};
use super::{MarkWork, ReadState, mark_in};
use crate::directory::RecipientDirectory;
use crate::pipeline::BusPublish;
use crate::repository::notification::{InboxBatchQuery, NotificationRows, StoredUpdate};
use crate::types::{
    PROPOSAL_ID, PROPOSAL_KEY, TASKS_FINISHED, decision_target, delivered_result, is_erased,
    readable_fields,
};
use crate::{
    CommentNoticeFacts, CurrentNotification, DecisionFacts, Fields, GoalNoticeFacts, KindGroup,
    NotificationCandidate, NotificationReadKind, NotificationReader, NotificationRefs,
    NotificationSource, NotificationsState, RenderContext, RenderedText, UpdateKind,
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
    pub(crate) limit: u16,
    /// The language of each item's words.
    pub(crate) locale: Locale,
    /// Lists New for you in place of the updates.
    #[builder(default = false)]
    pub(crate) new_work: bool,
    pub(crate) order: InboxOrder,
    #[builder(default = None)]
    pub(crate) space: Option<Uuid>,
    #[builder(default = None)]
    pub(crate) unread: Option<bool>,
}

#[derive(Debug, Error)]
pub(crate) enum InboxReadError {
    #[error(transparent)]
    Caller(#[from] CallerError),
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
    Task {
        id: String,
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
    let base = render_context_for(state, options.account_id).await?;
    let hash = filter_hash(options, scope);
    let list_b = binding(&format!("inbox:{hash}"), options.account_id);
    let pos_b = binding(&format!("inbox-pos:{hash}"), options.account_id);
    let after = reader.start_id(options, &base, &list_b, &pos_b).await?;
    let request = PageRequest {
        after,
        base: &base,
        options,
        pos_binding: &pos_b,
    };
    let (items, more, total) = if options.new_work {
        reader.new_work_page(&request).await?
    } else {
        reader.updates_page(&request).await?
    };
    let next_cursor = more
        .then(|| items.last())
        .flatten()
        .map(|&((at, id), _)| encode_pos(&list_b, at, id));
    Ok(InboxPageResponse {
        items: items.into_iter().map(|(_, item)| item).collect(),
        namespace: scope.namespace.clone(),
        next_cursor,
        total,
    })
}

pub(crate) async fn show_inbox_update(
    (state, library): (&NotificationsState, &LibraryState),
    scope: &InboxScope,
    account_id: Uuid,
    (raw_code, locale): (&str, Locale),
    caller: &Caller,
) -> Result<InboxUpdateResponse, InboxReadError> {
    let canonical = parse_inbox_code(raw_code).ok_or(InboxReadError::InvalidCode)?;
    let reader = InboxReader::new(state, scope, account_id, caller)?;
    let base = render_context_for(state, account_id).await?;
    if caller.token_space().is_some() {
        check_token_update_space(
            (&reader, library, scope, caller),
            (account_id, &canonical, raw_code),
        )
        .await?;
    }

    let resolved = reader
        .visible_code(&canonical, &base)
        .await?
        .ok_or_else(|| InboxReadError::NotFound(raw_code.to_owned()))?;
    let stored = resolved.update.row.record_id;
    let referenced = parse_refs(&resolved.update.row.object_refs)
        .and_then(|refs| refs.record)
        .map(|record| record.id);
    let ids: Vec<_> = [stored, referenced].into_iter().flatten().collect();
    let named = reader.inbox_records(&ids).await?;
    let record_id = record_id(
        &resolved.fields,
        stored,
        resolved.comment.as_deref(),
        &named,
    );
    let records = reader
        .records(&resolved.update, &resolved.fields, resolved.comment, &named)
        .await?;
    let item = RenderedUpdate {
        agent_sponsor: resolved.agent_sponsor.as_ref(),
        context: &resolved.context,
        fields: &resolved.fields,
        kind: &resolved.kind,
        record_id,
        record_title: None,
        short_link: records.first().and_then(|r| r.short_link.clone()),
        rendered: &resolved.rendered,
        update: &resolved.update,
    };
    let mut detail = build_update_detail(scope, &item, records, state.web_base.as_ref(), &locale);
    (detail.not_me, detail.not_me_command) =
        inbox_not_me(state, scope, caller.token_space(), &resolved.fields).await?;
    Ok(detail)
}

async fn check_token_update_space(
    (reader, library, scope, caller): (&InboxReader<'_>, &LibraryState, &InboxScope, &Caller),
    (account_id, canonical, raw_code): (Uuid, &str, &str),
) -> Result<(), InboxReadError> {
    let Some(update) = reader
        .db
        .find_code(account_id, canonical)
        .await
        .map_err(anyhow::Error::from)?
    else {
        return Ok(());
    };
    if update.row.tenant_id.is_some_and(|id| id != scope.tenant_id) {
        return Ok(());
    }
    reader.check_token_security(&update)?;
    if let Some(space) = update.row.space_id {
        lorebay_core::read_space(library, caller, &space.to_string())
            .await
            .map_err(|error| match error {
                SpaceError::Caller(error) | SpaceError::Access(SpaceAccessError::Caller(error)) => {
                    InboxReadError::Caller(error)
                }
                SpaceError::Access(SpaceAccessError::NotFound) | SpaceError::Tenant(_) => {
                    InboxReadError::NotFound(raw_code.into())
                }
                error => InboxReadError::Unavailable(error.into()),
            })?;
    }
    Ok(())
}

async fn attach_held_not_me(
    state: &NotificationsState,
    scope: &InboxScope,
    token_space: Option<Uuid>,
    items: &mut [(Place, InboxListItemResponse)],
    targets: Vec<(usize, DecisionTarget)>,
) -> Result<(), InboxReadError> {
    if targets.is_empty() {
        return Ok(());
    }
    let unique: Vec<_> = targets
        .iter()
        .map(|(_, target)| *target)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let tx = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let states = read_not_me_states_within(
        &tx,
        (scope.tenant_id, scope.person_id, token_space),
        &unique,
        state.library.settings(),
    )
    .await
    .map_err(anyhow::Error::from)?;
    tx.commit().await.map_err(anyhow::Error::from)?;
    for (index, target) in targets {
        if let Some(NotMeRead::State(not_me)) = states.get(&target)
            && not_me.state == "held"
        {
            items[index].1.not_me =
                Some(serde_json::to_value(not_me).map_err(anyhow::Error::from)?);
        }
    }
    Ok(())
}

async fn inbox_not_me(
    state: &NotificationsState,
    scope: &InboxScope,
    token_space: Option<Uuid>,
    fields: &Fields,
) -> Result<(Option<Value>, Option<String>), InboxReadError> {
    let Some(target) = decision_target(fields) else {
        return Ok((None, None));
    };
    let tx = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let mut states = read_not_me_states_within(
        &tx,
        (scope.tenant_id, scope.person_id, token_space),
        &[target],
        state.library.settings(),
    )
    .await
    .map_err(anyhow::Error::from)?;
    tx.commit().await.map_err(anyhow::Error::from)?;
    let Some(NotMeRead::State(not_me)) = states.remove(&target) else {
        return Ok((None, None));
    };
    let command = (not_me.state == "available")
        .then(|| not_me_command(scope, fields, target, &not_me))
        .flatten();
    Ok((
        Some(serde_json::to_value(not_me).map_err(anyhow::Error::from)?),
        command,
    ))
}

fn not_me_command(
    scope: &InboxScope,
    fields: &Fields,
    target: DecisionTarget,
    not_me: &NotMe,
) -> Option<String> {
    let space = scope.spaces.get(&fields.uuid("space_id")?)?;
    let address = format!("{}/{}", scope.namespace.slug, space.slug);
    Some(match target {
        DecisionTarget::Knowledge { version, .. } => format!(
            "lorebay knowledge not-me {} --version {version} --space {address}",
            not_me.entry.as_ref()?.key
        ),
        DecisionTarget::KnowledgeMark { mark_id } => format!(
            "lorebay knowledge not-me {} --mark {mark_id} --space {address}",
            not_me.entry.as_ref()?.key
        ),
        DecisionTarget::Request { decision_id, .. } => format!(
            "lorebay request not-me {} --decision {decision_id} --space {address}",
            not_me.request.as_ref()?.key
        ),
        DecisionTarget::Task { .. } => return None,
    })
}

/// The unread updates the caller may see, and the tasks New for you holds.
pub(crate) async fn inbox_counts(
    state: &NotificationsState,
    scope: &InboxScope,
    account_id: Uuid,
    caller: &Caller,
) -> Result<(u64, u64), InboxReadError> {
    let reader = InboxReader::new(state, scope, account_id, caller)?;
    let base = render_context_for(state, account_id).await?;
    let unread = reader.filter(None, None, None, true);
    let new_work = reader
        .filter(None, None, None, true)
        .delivered(Delivered::NewWork);
    Ok((
        reader.count(&base, &unread).await?,
        reader.count(&base, &new_work).await?,
    ))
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
    let base = render_context_in(tx, state, call.account_id).await?;
    let now = DateTime::<Utc>::from(state.clock.now());
    let (ids, read_state) = match call.target {
        InboxMarkTarget::Single { code, raw, read } => {
            let update = reader.marked_update(&base, code, raw).await?;
            let read_state = if *read {
                ReadState::Read(now)
            } else {
                ReadState::Unread
            };
            (vec![update.row.id], read_state)
        }
        InboxMarkTarget::Task { id } => {
            let ids = match inbox_task_record(tx, scope.tenant_id, id).await? {
                Some(task) => reader.unread_results(&base, task).await?,
                None => Vec::new(),
            };
            (ids, ReadState::Read(now))
        }
        InboxMarkTarget::Through { code, raw } => {
            let anchor = reader.marked_update(&base, code, raw).await?;
            let ids = collect_through_ids(&reader, &base, &anchor).await?;
            (ids, ReadState::Read(now))
        }
    };
    let changed = mark_in(tx, state.bus.as_ref(), call.account_id, &ids, read_state).await?;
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
    ) -> Result<HashMap<Uuid, BTreeMap<Uuid, MessageValue>>> {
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

/// An update's place in the list: its time, then its ID.
type Place = (DateTime<Utc>, Uuid);

/// The page's items with their places, whether more follow, and the total.
type PageParts = (Vec<(Place, InboxListItemResponse)>, bool, u64);

/// Narrows a scan to updates for delivered results.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Delivered {
    /// The newest of each task that is new for the reader.
    NewWork,
    /// Every one of the task with this stored ID.
    OfTask(Uuid),
}

struct InboxReader<'a> {
    account_id: Uuid,
    cutoff: DateTime<Utc>,
    db: InboxDb<'a>,
    reader: NotificationReader,
    scope: &'a InboxScope,
    state: &'a NotificationsState,
    visible: Vec<Uuid>,
}

struct PageRequest<'a> {
    after: Option<Place>,
    base: &'a RenderContext,
    options: &'a InboxListOptions,
    pos_binding: &'a CursorBinding,
}

#[derive(Clone, Copy)]
struct PageWindow<'a> {
    include_read: bool,
    locale: Locale,
    limit: usize,
    pos_binding: &'a CursorBinding,
}

struct RenderedResolved {
    agent_sponsor: Option<(Uuid, String)>,
    comment: Option<Box<CommentNoticeFacts>>,
    context: RenderContext,
    fields: Fields,
    kind: UpdateKind,
    rendered: RenderedText,
    update: StoredUpdate,
}

struct BatchRender<'a, 'b> {
    links: &'a HashMap<Uuid, String>,
    kept: &'a HashMap<Uuid, BTreeMap<Uuid, MessageValue>>,
    named: &'a InboxRecords,
    req: &'a ScanRequest<'b>,
}

struct Resolved {
    agent_person: Option<String>,
    agent_sponsor: Option<(Uuid, String)>,
    comment: Option<Box<CommentNoticeFacts>>,
    decision: Option<Box<DecisionFacts>>,
    fields: Fields,
    goal: Option<Box<GoalNoticeFacts>>,
    kind: UpdateKind,
    names: BTreeMap<Uuid, MessageValue>,
    operator_reason: Option<String>,
    proposal: Option<ProposalFacts>,
    update: StoredUpdate,
}

struct ScanFilter {
    agent: Option<Uuid>,
    delivered: Option<Delivered>,
    kind: Option<KindGroup>,
    space: Option<Uuid>,
    type_keys: Vec<String>,
    unread_only: bool,
}

struct ScanOutcome {
    ids: Vec<Uuid>,
    items: Vec<(Place, InboxListItemResponse)>,
    more: bool,
    targets: Vec<(usize, DecisionTarget)>,
    total: u64,
}

struct ScanRequest<'a> {
    after: Option<Place>,
    base: &'a RenderContext,
    filter: &'a ScanFilter,
    order: InboxOrder,
    page: Option<PageWindow<'a>>,
}

#[derive(Default)]
struct ScanState {
    ids: Vec<Uuid>,
    items: Vec<(Place, InboxListItemResponse)>,
    more: bool,
    /// The tasks New for you has taken.
    seen: HashSet<Uuid>,
    targets: Vec<(usize, DecisionTarget)>,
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
        let cutoff = now - TimeDelta::from_std(state.history.changes)?;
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
                    p.update_kind.as_ref().is_some_and(|k| {
                        (self
                            .reader
                            .caller
                            .as_ref()
                            .is_none_or(|c| c.token.is_none())
                            || !matches!(k, UpdateKind::Security))
                            && kind.is_none_or(|g| k.group() == g)
                    })
                })
            })
            .map(|n| n.key.clone())
            .collect();
        ScanFilter {
            agent,
            delivered: None,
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

    async fn updates_page(&self, request: &PageRequest<'_>) -> Result<PageParts, InboxReadError> {
        let options = request.options;
        let filter = self.filter(
            options.kind,
            options.space,
            options.agent,
            options.unread.unwrap_or(false),
        );
        let mut page = self
            .scan(&ScanRequest {
                after: request.after,
                base: request.base,
                filter: &filter,
                order: options.order,
                page: Some(PageWindow {
                    include_read: options.include_read,
                    locale: options.locale,
                    limit: usize::from(options.limit),
                    pos_binding: request.pos_binding,
                }),
            })
            .await?;
        attach_held_not_me(
            self.state,
            self.scope,
            self.reader.caller.as_ref().and_then(Caller::token_space),
            &mut page.items,
            page.targets,
        )
        .await?;
        let total = if request.after.is_none() {
            page.total
        } else {
            self.count(request.base, &filter).await?
        };
        Ok((page.items, page.more, total))
    }

    async fn new_work_page(&self, request: &PageRequest<'_>) -> Result<PageParts, InboxReadError> {
        let options = request.options;
        let filter = self
            .filter(options.kind, options.space, options.agent, true)
            .delivered(Delivered::NewWork);
        // A task's newest update gives its place, so every match is read before the page is cut.
        let every = ScanRequest {
            after: None,
            base: request.base,
            filter: &filter,
            order: InboxOrder::Newest,
            page: Some(PageWindow {
                include_read: options.include_read,
                locale: options.locale,
                limit: usize::MAX,
                pos_binding: request.pos_binding,
            }),
        };
        let mut items = self.scan(&every).await?.items;
        if options.order == InboxOrder::Oldest {
            items.reverse();
        }
        let total = items.len() as u64;
        if let Some(after) = request.after {
            items.retain(|&(place, _)| match options.order {
                InboxOrder::Newest => place < after,
                InboxOrder::Oldest => place > after,
            });
        }
        let limit = usize::from(options.limit);
        let more = items.len() > limit;
        items.truncate(limit);
        Ok((items, more, total))
    }

    async fn count(
        &self,
        base: &RenderContext,
        filter: &ScanFilter,
    ) -> Result<u64, InboxReadError> {
        let every = ScanRequest {
            after: None,
            base,
            filter,
            order: InboxOrder::Newest,
            page: None,
        };
        Ok(self.scan(&every).await?.total)
    }

    /// The caller's own update a mark names by code.
    async fn marked_update(
        &self,
        base: &RenderContext,
        code: &str,
        raw: &str,
    ) -> Result<StoredUpdate, InboxMarkError> {
        Ok(self
            .visible_code(code, base)
            .await?
            .ok_or_else(|| InboxMarkError::NotFound(raw.to_owned()))?
            .update)
    }

    async fn unread_results(
        &self,
        base: &RenderContext,
        task: Uuid,
    ) -> Result<Vec<Uuid>, InboxReadError> {
        let filter = self
            .filter(None, None, None, true)
            .delivered(Delivered::OfTask(task));
        let every = ScanRequest {
            after: None,
            base,
            filter: &filter,
            order: InboxOrder::Newest,
            page: None,
        };
        Ok(self.scan(&every).await?.ids)
    }

    async fn scan(&self, req: &ScanRequest<'_>) -> Result<ScanOutcome, InboxReadError> {
        let mut out = ScanState::default();
        let (mut scan_after, vis_sql) = (
            req.after,
            (self.visible.len() <= MAX_SQL_SPACES).then_some(self.visible.as_slice()),
        );
        loop {
            let mut batch = self
                .db
                .inbox_batch(&InboxBatchQuery {
                    account_id: self.account_id,
                    after: scan_after.map(|(at, id)| (at.fixed_offset(), id)),
                    agent_id: req.filter.agent,
                    limit: self.state.emails.inbox_scan,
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
            let done = (batch.len() as u64) < self.state.emails.inbox_scan;
            scan_after = batch.last().map(|u| (u.row.occurred_at.to_utc(), u.row.id));
            if let Some(delivered) = req.filter.delivered {
                batch.retain(|update| delivered.holds(update));
            }
            let ready = self.evaluate_batch(batch, req.filter.kind).await?;
            self.collect_batch(ready, req, &mut out).await?;
            if done || (req.page.is_some() && req.after.is_some() && out.more) {
                return Ok(ScanOutcome {
                    ids: out.ids,
                    items: out.items,
                    more: out.more,
                    targets: out.targets,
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
        let named = self.records_of(&ready, req).await?;
        let refs: Vec<_> = ready
            .iter()
            .filter_map(|r| first_record_ref(&r.update, &r.fields))
            .collect();
        let links = if req.page.is_some() {
            self.record_links(&refs, &named).await?
        } else {
            HashMap::new()
        };
        let batch = BatchRender {
            links: &links,
            kept: &kept,
            named: &named,
            req,
        };
        for r in ready {
            self.push_resolved(r, &batch, out);
            if req.page.is_some() && req.after.is_some() && out.more {
                break;
            }
        }
        Ok(())
    }

    fn push_resolved(&self, r: Resolved, batch: &BatchRender<'_, '_>, out: &mut ScanState) {
        if !out.takes(
            batch.req.filter.delivered,
            r.update.row.record_id,
            batch.named,
        ) {
            return;
        }
        let record_id = record_id(
            &r.fields,
            r.update.row.record_id,
            r.comment.as_deref(),
            batch.named,
        );
        let short_link = if let Some(comment) = r.comment.as_ref() {
            comment.records.first().and_then(|r| r.short_link.clone())
        } else if is_erased(&r.fields) {
            None
        } else {
            first_record_ref(&r.update, &r.fields).and_then(|rec| batch.links.get(&rec.id).cloned())
        };
        let Some((context, rendered)) = render_text(
            self.state,
            batch.req.base,
            RenderCandidate {
                agent_person: r.agent_person,
                comment: r.comment,
                current: r.names,
                decision: r.decision,
                fields: &r.fields,
                goal: r.goal,
                kept: batch.kept,
                operator_reason: r.operator_reason,
                proposal: r.proposal,
                update: &r.update,
            },
        ) else {
            return;
        };
        out.seen.extend(r.update.row.record_id);
        let item = RenderedUpdate {
            agent_sponsor: r.agent_sponsor.as_ref(),
            context: &context,
            fields: &r.fields,
            kind: &r.kind,
            record_id,
            record_title: task_title(r.update.row.record_id, batch.named),
            short_link,
            rendered: &rendered,
            update: &r.update,
        };
        out.push_rendered(self.scope, &item, batch.req.page);
    }

    /// The records a batch names, when its items show them or New for you picks by them.
    async fn records_of(
        &self,
        ready: &[Resolved],
        req: &ScanRequest<'_>,
    ) -> Result<InboxRecords, InboxReadError> {
        let shown = req.page.is_some() || req.filter.delivered == Some(Delivered::NewWork);
        let ids: Vec<_> = ready
            .iter()
            .flat_map(|update| {
                [
                    update.update.row.record_id.filter(|_| shown),
                    first_record_ref(&update.update, &update.fields)
                        .map(|r| r.id)
                        .filter(|_| req.page.is_some()),
                ]
                .into_iter()
                .flatten()
            })
            .collect();
        Ok(self.inbox_records(&ids).await?)
    }

    async fn inbox_records(&self, ids: &[Uuid]) -> Result<InboxRecords> {
        if ids.is_empty() {
            return Ok(InboxRecords::default());
        }
        let caller = self
            .reader
            .caller
            .as_ref()
            .ok_or_else(|| anyhow!("missing Inbox reader"))?;
        let access = (&self.state.library, caller);
        match self.db {
            InboxDb::Pool(conn) => {
                let tx = begin_read(conn).await?;
                let records = read_inbox_records_in(&tx, access, self.scope, ids).await?;
                tx.commit().await?;
                Ok(records)
            }
            InboxDb::Tx(tx) => read_inbox_records_in(tx, access, self.scope, ids).await,
        }
    }

    async fn record_links(
        &self,
        refs: &[InboxRecordRef],
        named: &InboxRecords,
    ) -> Result<HashMap<Uuid, String>> {
        let settings = self.state.library.settings();
        match self.db {
            InboxDb::Pool(conn) => {
                let tx = begin_read(conn).await?;
                let links = read_inbox_record_links(&tx, settings, self.scope, refs, named).await?;
                tx.commit().await?;
                Ok(links)
            }
            InboxDb::Tx(tx) => {
                Ok(read_inbox_record_links(tx, settings, self.scope, refs, named).await?)
            }
        }
    }

    fn check_token_security(&self, update: &StoredUpdate) -> Result<(), InboxReadError> {
        let Some(token) = self
            .reader
            .caller
            .as_ref()
            .and_then(|caller| caller.token.as_ref())
        else {
            return Ok(());
        };
        let fields: Fields =
            serde_json::from_value(update.row.fields.clone()).map_err(anyhow::Error::from)?;
        if self
            .state
            .registry
            .get(&update.row.type_key)
            .and_then(|notice| notice.policy_for(&fields))
            .and_then(|policy| policy.update_kind)
            .is_some_and(|kind| matches!(kind, UpdateKind::Security))
        {
            return Err(CallerError::Refused(token.security()).into());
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
        self.check_token_security(&u)?;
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
        let Some((context, rendered)) = render_text(
            self.state,
            base,
            RenderCandidate {
                agent_person: resolved.agent_person,
                comment: resolved.comment.clone(),
                current: resolved.names,
                decision: resolved.decision,
                fields: &resolved.fields,
                goal: resolved.goal.clone(),
                kept: &kept,
                operator_reason: resolved.operator_reason,
                proposal: resolved.proposal,
                update: &resolved.update,
            },
        ) else {
            return Ok(None);
        };
        Ok(Some(RenderedResolved {
            agent_sponsor: resolved.agent_sponsor,
            comment: resolved.comment,
            context,
            fields: resolved.fields,
            kind: resolved.kind,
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
                    agent_person: f.agent_person(Some(self.scope.person_id)),
                    agent_sponsor: f.agent_sponsor.clone(),
                    comment: f.comment.clone(),
                    decision: f.decision.clone(),
                    fields: readable_fields(
                        (&update.row.type_key, update.row.record_id),
                        fields,
                        &f.names,
                    ),
                    goal: f.goal.clone(),
                    kind,
                    names: f.names.clone(),
                    operator_reason: f.operator_reason.clone(),
                    proposal: f.proposal.clone(),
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
        if self
            .reader
            .caller
            .as_ref()
            .and_then(Caller::token_space)
            .is_some_and(|id| row.space_id != Some(id))
        {
            return None;
        }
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
        if self
            .reader
            .caller
            .as_ref()
            .is_some_and(|c| c.token.is_some())
            && matches!(kind, UpdateKind::Security)
        {
            return None;
        }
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
        named: &InboxRecords,
    ) -> Result<Vec<InboxRecordResponse>> {
        if let Some(comment) = comment {
            return Ok(comment.records.into_iter().map(record_response).collect());
        }
        if is_erased(fields) {
            return Ok(Vec::new());
        }
        let (mut records, mut seen) = (Vec::new(), HashSet::new());
        let proposal = fields.uuid(PROPOSAL_ID).zip(fields.text(PROPOSAL_KEY));
        if let Some(target) = first_record_ref(u, fields)
            && let Some(fact) = read_authorized_inbox_record(
                self.state.database.connection(),
                self.state.library.settings(),
                self.scope,
                &target,
                named,
            )
            .await?
        {
            seen.insert(fact.key.clone());
            records.push(record_response(fact));
        }
        // A proposal that is not the entry's next version opens as its request.
        if let Some((id, key)) = proposal {
            records.push(record_response(InboxRecordFact {
                id: Some(id.to_string()),
                key: key.to_owned(),
                kind: Some("request".into()),
                ..InboxRecordFact::default()
            }));
        }
        if let Some(canceled) = fields.0.get("canceled_tasks").and_then(Value::as_array) {
            for key in canceled
                .iter()
                .filter_map(Value::as_str)
                .filter(|t| !t.trim().is_empty())
            {
                if seen.insert(key.to_owned()) {
                    records.push(record_response(InboxRecordFact {
                        key: key.to_owned(),
                        ..InboxRecordFact::default()
                    }));
                }
            }
        }
        Ok(records)
    }
}

impl Delivered {
    fn holds(self, update: &StoredUpdate) -> bool {
        let row = &update.row;
        delivered_result(&row.type_key, &row.fields)
            && match self {
                Self::NewWork => row.record_id.is_some(),
                Self::OfTask(task) => row.record_id == Some(task),
            }
    }
}

impl ScanFilter {
    fn delivered(mut self, delivered: Delivered) -> Self {
        self.type_keys.retain(|key| key == TASKS_FINISHED);
        self.delivered = Some(delivered);
        self
    }
}

impl ScanState {
    /// Whether the scan keeps an update naming `record`; New for you keeps one a task.
    fn takes(
        &self,
        delivered: Option<Delivered>,
        record: Option<Uuid>,
        named: &InboxRecords,
    ) -> bool {
        delivered != Some(Delivered::NewWork)
            || record.is_some_and(|id| {
                named.tasks.get(&id).is_some_and(|task| task.new_for_reader)
                    && !self.seen.contains(&id)
            })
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
            let response = build_list_item(scope, item, pos, window.include_read, &window.locale);
            if let Some(target) = decision_target(item.fields) {
                self.targets.push((self.items.len(), target));
            }
            self.items.push(((at, id), response));
        } else {
            self.more = true;
        }
    }
}

fn first_record_ref(update: &StoredUpdate, fields: &Fields) -> Option<InboxRecordRef> {
    let proposal = fields.uuid(PROPOSAL_ID).zip(fields.text(PROPOSAL_KEY));
    // A declined proposal's own record is its request, listed separately.
    let record = parse_refs(&update.row.object_refs)?.record?;
    (record.kind != "operator_act" && proposal.is_none_or(|(request, _)| record.id != request))
        .then(|| InboxRecordRef {
            id: record.id,
            kind: record.kind,
            key: record_key(fields),
        })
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
            opts.new_work,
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

/// The title of the task an update is about; `record` is one the reader's update may name.
fn task_title(record: Option<Uuid>, named: &InboxRecords) -> Option<String> {
    record
        .and_then(|id| named.tasks.get(&id))
        .map(|task| task.title.clone())
}
