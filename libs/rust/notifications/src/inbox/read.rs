use std::collections::{BTreeMap, HashSet};

use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{InboxRecordRef, InboxScope, read_inbox_record};
use lorebay_types::{
    CursorBinding, CursorError, KeysetPosition, SortKey, decode_keyset_cursor,
    encode_keyset_cursor, sha256_hex,
};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use super::render::{
    InboxListItemResponse, InboxPageResponse, InboxRecordResponse, InboxSpaceResponse,
    InboxUpdateResponse, build_list_item, build_update_detail, record_key, record_response,
    render_context_for, render_text,
};
use crate::repository::notification::{InboxBatchQuery, NotificationRows, StoredUpdate};
use crate::{
    CurrentNotification, Fields, KindGroup, NotificationCandidate, NotificationReadKind,
    NotificationReader, NotificationRefs, NotificationSource, NotificationsState, RenderContext,
    RenderedText, UPDATE_RETENTION, UpdateKind, parse_update_code,
};

const MAX_SQL_SPACES: usize = 400;
const SCAN_BATCH: u64 = 100;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum InboxOrder {
    #[default]
    Newest,
    Oldest,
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

pub(crate) struct InboxListOptions {
    pub(crate) account_id: Uuid,
    pub(crate) after: Option<String>,
    pub(crate) agent: Option<Uuid>,
    pub(crate) cursor: Option<String>,
    pub(crate) include_read: bool,
    pub(crate) kind: Option<KindGroup>,
    pub(crate) limit: u8,
    pub(crate) order: InboxOrder,
    pub(crate) space: Option<Uuid>,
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
) -> Result<InboxPageResponse, InboxReadError> {
    let reader = InboxReader::new(state, scope, options.account_id)?;
    let list_b = binding(
        &format!("inbox:{}", filter_hash(options, scope)),
        options.account_id,
    );
    let pos_b = binding(
        &format!("inbox-pos:{}", scope.tenant_id),
        options.account_id,
    );
    let after_id = reader.start_id(options, &list_b, &pos_b).await?;
    let base = render_context_for(state, scope, options.account_id).await?;
    let filter = reader.filter(
        options.kind,
        options.space,
        options.agent,
        options.unread.unwrap_or(false),
    );
    let (items, last, more, scanned) = reader
        .scan(
            &filter,
            (options.order, after_id),
            Some(&base),
            Some((&pos_b, options.include_read, usize::from(options.limit))),
        )
        .await?;
    let total = if after_id.is_none() {
        scanned
    } else {
        reader
            .scan(&filter, (InboxOrder::Newest, None), Some(&base), None)
            .await?
            .3
    };
    let next_cursor = more
        .then_some(last)
        .flatten()
        .map(|(at, id)| encode_pos(&list_b, at, id));
    Ok(InboxPageResponse {
        items,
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
) -> Result<InboxUpdateResponse, InboxReadError> {
    let canonical = parse_inbox_code(raw_code).ok_or(InboxReadError::InvalidCode)?;
    let reader = InboxReader::new(state, scope, account_id)?;
    let resolved = reader
        .visible_code(&canonical)
        .await?
        .ok_or_else(|| InboxReadError::NotFound(raw_code.to_owned()))?;
    let base = render_context_for(state, scope, account_id).await?;
    let kept = state
        .directory
        .moment_facts(&reader.reader, &[resolved.update.row.event_id])
        .await?;
    let (names, rendered) = render_text(
        (state, &base),
        &resolved.update,
        &resolved.fields,
        resolved.names,
        &kept,
    )
    .ok_or_else(|| InboxReadError::NotFound(raw_code.to_owned()))?;
    let records = reader.records(&resolved.update, &resolved.fields).await?;
    Ok(build_update_detail(
        (&resolved.update, scope),
        (&resolved.fields, &resolved.kind),
        (&names, &rendered),
        (records, state.web_base.as_ref()),
    ))
}

pub(crate) async fn inbox_unread_for_scope(
    state: &NotificationsState,
    scope: &InboxScope,
    account_id: Uuid,
) -> Result<u64, InboxReadError> {
    let reader = InboxReader::new(state, scope, account_id)?;
    let filter = reader.filter(None, None, None, true);
    Ok(reader
        .scan(&filter, (InboxOrder::Newest, None), None, None)
        .await?
        .3)
}

struct InboxReader<'a> {
    account_id: Uuid,
    cutoff: DateTime<Utc>,
    reader: NotificationReader,
    scope: &'a InboxScope,
    state: &'a NotificationsState,
    visible: Vec<Uuid>,
}

struct ScanFilter {
    agent: Option<Uuid>,
    kind: Option<KindGroup>,
    space: Option<Uuid>,
    type_keys: Vec<String>,
    unread_only: bool,
}

struct Resolved {
    fields: Fields,
    kind: UpdateKind,
    names: BTreeMap<Uuid, String>,
    update: StoredUpdate,
}

type Scanned = (
    Vec<InboxListItemResponse>,
    Option<(DateTime<Utc>, Uuid)>,
    bool,
    u64,
);

impl<'a> InboxReader<'a> {
    fn new(state: &'a NotificationsState, scope: &'a InboxScope, account_id: Uuid) -> Result<Self> {
        let now = DateTime::<Utc>::from(state.clock.now());
        let cutoff = now - TimeDelta::from_std(UPDATE_RETENTION)?;
        Ok(Self {
            account_id,
            cutoff,
            reader: NotificationReader {
                account_id,
                tenant_id: Some(scope.tenant_id),
                person_id: Some(scope.person_id),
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
        list_b: &CursorBinding,
        pos_b: &CursorBinding,
    ) -> Result<Option<Uuid>, InboxReadError> {
        if opts.cursor.is_some() && opts.after.is_some() {
            return Err(InboxReadError::InvalidAfter);
        }
        if let Some(c) = opts.cursor.as_deref() {
            return decode_keyset_cursor(list_b, c)
                .map(|p| Some(p.id))
                .map_err(|_| InboxReadError::InvalidCursor);
        }
        let Some(raw) = opts.after.as_deref() else {
            return Ok(None);
        };
        match decode_keyset_cursor(pos_b, raw) {
            Ok(pos) => Ok(Some(pos.id)),
            Err(CursorError::OtherBinding) => Err(InboxReadError::InvalidAfter),
            Err(CursorError::Malformed) => {
                let code = parse_inbox_code(raw).ok_or(InboxReadError::InvalidAfter)?;
                Ok(Some(
                    self.visible_code(&code)
                        .await?
                        .ok_or_else(|| InboxReadError::NotFound(raw.to_owned()))?
                        .update
                        .row
                        .id,
                ))
            }
        }
    }

    async fn scan(
        &self,
        filter: &ScanFilter,
        (order, after_id): (InboxOrder, Option<Uuid>),
        base: Option<&RenderContext>,
        page: Option<(&CursorBinding, bool, usize)>,
    ) -> Result<Scanned, InboxReadError> {
        let mut out = ScanState::new(page.map_or(0, |(_, _, l)| l));
        let (mut scan_after, vis_sql) = (
            after_id,
            (self.visible.len() <= MAX_SQL_SPACES).then_some(self.visible.as_slice()),
        );
        loop {
            let batch = NotificationRows::new(self.state.database.connection())
                .inbox_batch(&InboxBatchQuery {
                    account_id: self.account_id,
                    after: scan_after,
                    agent_id: filter.agent,
                    limit: SCAN_BATCH,
                    newest_first: order == InboxOrder::Newest,
                    since: self.cutoff.fixed_offset(),
                    space_id: filter.space,
                    tenant_id: self.scope.tenant_id,
                    type_keys: Some(&filter.type_keys),
                    unread_only: filter.unread_only,
                    visible_spaces: vis_sql,
                })
                .await
                .map_err(anyhow::Error::from)?;
            let done = (batch.len() as u64) < SCAN_BATCH;
            scan_after = batch.last().map(|u| u.row.id);
            let ready = self.evaluate_batch(batch, filter.kind).await?;
            self.collect_batch(ready, base, page, &mut out).await?;
            if done {
                return Ok((out.items, out.last, out.more, out.total));
            }
        }
    }

    async fn collect_batch(
        &self,
        ready: Vec<Resolved>,
        base: Option<&RenderContext>,
        page: Option<(&CursorBinding, bool, usize)>,
        out: &mut ScanState,
    ) -> Result<(), InboxReadError> {
        let Some(ctx) = base else {
            out.total += ready.len() as u64;
            return Ok(());
        };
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
            .state
            .directory
            .moment_facts(&self.reader, &evs)
            .await?;
        for r in ready {
            let Some((names, text)) =
                render_text((self.state, ctx), &r.update, &r.fields, r.names, &kept)
            else {
                continue;
            };
            out.push_rendered(
                (&r.update, self.scope),
                (&r.fields, &r.kind),
                (&names, &text),
                page,
            );
        }
        Ok(())
    }

    async fn visible_code(&self, code: &str) -> Result<Option<Resolved>, InboxReadError> {
        let Some(u) = NotificationRows::new(self.state.database.connection())
            .find_code(self.account_id, code)
            .await
            .map_err(anyhow::Error::from)?
        else {
            return Ok(None);
        };
        if u.row.tenant_id.is_some_and(|t| t != self.scope.tenant_id) {
            return Ok(None);
        }
        Ok(self.evaluate_batch(vec![u], None).await?.pop())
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
            .state
            .directory
            .read_notifications(&self.reader, &cands)
            .await?;
        Ok(pending
            .into_iter()
            .filter_map(|(update, fields, kind)| match cur.get(&update.row.id) {
                Some(CurrentNotification::Ready(f)) => Some(Resolved {
                    fields,
                    kind,
                    names: f.names.clone(),
                    update,
                }),
                _ => None,
            })
            .collect())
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
                kind: NotificationReadKind::DigestUpdate,
                refs,
                space_id: row.space_id,
                agent_id: row.agent_id,
            },
        ))
    }

    async fn records(&self, u: &StoredUpdate, fields: &Fields) -> Result<Vec<InboxRecordResponse>> {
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

fn parse_refs(value: &Value) -> Option<NotificationRefs> {
    if value.is_null() {
        Some(NotificationRefs::default())
    } else {
        serde_json::from_value(value.clone()).ok()
    }
}

struct ScanState {
    items: Vec<InboxListItemResponse>,
    last: Option<(DateTime<Utc>, Uuid)>,
    more: bool,
    total: u64,
}

impl ScanState {
    fn new(cap: usize) -> Self {
        Self {
            items: Vec::with_capacity(cap),
            last: None,
            more: false,
            total: 0,
        }
    }

    fn push_rendered(
        &mut self,
        (update, scope): (&StoredUpdate, &InboxScope),
        meta: (&Fields, &UpdateKind),
        text: (&BTreeMap<Uuid, String>, &RenderedText),
        page: Option<(&CursorBinding, bool, usize)>,
    ) {
        self.total += 1;
        let Some((pos_b, inc_read, limit)) = page else {
            return;
        };
        if self.items.len() < limit {
            let (at, id) = (update.row.occurred_at.to_utc(), update.row.id);
            let pos = encode_pos(pos_b, at, id);
            self.items.push(build_list_item(
                (update, scope),
                meta,
                text,
                (pos, inc_read),
            ));
            self.last = Some((at, id));
        } else {
            self.more = true;
        }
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
            opts.unread,
        ))
        .unwrap_or_default(),
    )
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
