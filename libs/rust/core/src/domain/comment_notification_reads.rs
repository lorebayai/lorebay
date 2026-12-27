use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use lorebay_storage::{
    ErasureCause, Scope,
    ScopeKind::{File, Record, Space, Tenant, Version},
    covering_tombstones,
};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, ExprTrait, QueryFilter, QuerySelect};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::agent_files::file_display_name;
use super::comments::mentions::{decode_mentions, expand_quote};
use super::key::{KeyKind, format_key};
use super::knowledge::display_name_or_derived;
use super::knowledge_proposals::proposal_visible;
use super::notification_reads::{
    erased_fact, format_month_day, inbox_knowledge_state, inbox_spaces, inbox_task_state,
    read_command, removed_fact,
};
use super::short_links::{LinkKind, short_link_address};
use super::space_access::{SpaceRole, readable_space_roles};
use crate::entity::{
    event, space_agent_file as file, space_agent_file_version as file_version,
    space_comment as comment, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version, space_person, space_person_request as request,
    space_task as task, space_task_result as result, space_tenant as tenant,
};
use crate::repository::PersonRepository;
use crate::{
    Actor, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy,
    InboxRecordFact, InboxSpace, NotificationReadCandidate, Refs, encode_task_id,
    namespace_slugs_in,
};

/// An authorized mention's current render facts. An absent candidate is denied.
#[derive(Clone)]
pub struct CommentNotificationRead {
    pub names: BTreeMap<Uuid, String>,
    pub quote: Option<String>,
    pub erased: bool,
    pub removal: Option<CommentNoticeRemoval>,
    pub link: Option<Url>,
    pub records: Vec<InboxRecordFact>,
}

/// Who removed a comment or the record it is on, and when, as far as both are kept.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CommentNoticeRemoval {
    /// The remover's current name; only a removal with a time names one.
    pub by: Option<String>,
    pub at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Entry,
    File,
    Proposal,
    Result,
}

#[derive(Deserialize)]
struct Target {
    record_kind: Kind,
    record_id: Uuid,
    record_key: String,
    proposal_request_key: Option<String>,
    version_id: Option<Uuid>,
}

struct Source {
    comment: Uuid,
    space: Uuid,
    outer: Uuid,
    version: Option<i64>,
    author: Uuid,
    target: Target,
}

type RecordRoute<'a> = (&'static str, &'a str);

struct Open<'a> {
    source: &'a Source,
    place: &'a InboxSpace,
    erased: bool,
    removal: Option<CommentNoticeRemoval>,
    route: Option<RecordRoute<'a>>,
    records: Vec<InboxRecordFact>,
}

macro_rules! batch {
    ($tx:expr, $entity:ident, $column:ident, $ids:expr, $query:expr $(, $tuple:ty)?) => {{
        let base = $query;
        let mut rows = Vec::new();
        for ids in $ids.chunks(500) {
            rows.extend(base.clone()
                .filter($entity::Column::$column.is_in(ids.iter().copied()))
                $(.into_tuple::<$tuple>())?
                .all($tx).await?);
        }
        rows
    }};
}

macro_rules! scoped {
    ($tx:expr, $entity:ident, $tenant:expr, $ids:expr $(, $query:expr)?) => {{
        let query = $entity::Entity::find();
        $(let query = query.filter($query);)?
        batch!($tx, $entity, Id, $ids, query.filter($entity::Column::TenantId.eq($tenant)))
            .into_iter().map(|row| (row.id, row)).collect::<HashMap<_, _>>()
    }};
}

macro_rules! properties {
    ($tx:expr, $entity:ident, $tenant:expr, $ids:expr, [$($column:ident),+], $row:ty) => {{
        let query = $entity::Entity::find().select_only()
            .columns([$entity::Column::Id, $($entity::Column::$column),+])
            .filter($entity::Column::TenantId.eq($tenant));
        batch!($tx, $entity, Id, $ids, query, $row)
    }};
}

/// Reads mention updates in the caller's snapshot, authorizing sources before loading quotes.
pub async fn read_comment_notifications_in(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    (web_base, short_links_released): (&Url, bool),
    candidates: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, CommentNotificationRead>> {
    caller.person()?;
    let tenant_id = caller.tenant_id.parse()?;
    let sources = load_sources(tx, tenant_id, candidates).await?;
    if sources.is_empty() || !live_reader(tx, caller, tenant_id).await? {
        return Ok(HashMap::new());
    }
    let tombstones = tombstones(tx, tenant_id, &sources).await?;
    let hidden: HashSet<_> = tombstones
        .iter()
        .filter(|(scope, _)| scope.kind == Space)
        .map(|(scope, _)| scope.id)
        .collect();
    let spaces = ids(sources
        .values()
        .map(|s| s.space)
        .filter(|id| !hidden.contains(id)));
    let mut roles = HashMap::new();
    let mut places = HashMap::new();
    let person = caller.person_id().parse()?;
    for chunk in spaces.chunks(500) {
        roles.extend(readable_space_roles(tx, caller, chunk).await?);
        places.extend(inbox_spaces(tx, tenant_id, person, Some(chunk)).await?);
    }
    let namespace = namespace_slugs_in(tx, &[tenant_id]).await?;
    let Some(namespace) = namespace.get(&tenant_id) else {
        return Ok(HashMap::new());
    };
    let link_base = short_links_released.then_some(web_base);
    let records = Records::load(tx, tenant_id, &sources, link_base).await?;
    let mut opened = sources
        .iter()
        .filter_map(|(id, source)| {
            let place = places.get(&source.space)?;
            let open = records.open(
                source,
                (place, *roles.get(&source.space)?),
                &tombstones,
                namespace,
            )?;
            Some((*id, open))
        })
        .collect();
    authorize(tx, caller, policy, &records, &mut opened).await?;
    finish(tx, &records, (web_base, namespace), opened).await
}

fn ids(iter: impl Iterator<Item = Uuid>) -> Vec<Uuid> {
    iter.collect::<BTreeSet<_>>().into_iter().collect()
}

async fn live_reader(tx: &DatabaseTransaction, caller: &Caller, id: Uuid) -> Result<bool> {
    let people = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&caller.tenant_id, from_ref(&caller.person_id))
        .await?;
    Ok(people
        .iter()
        .any(|person| person.removed_at.is_none() && !person.left)
        && tenant::Entity::find_by_id(id)
            .filter(tenant::Column::DeletedAt.is_null())
            .one(tx)
            .await?
            .is_some())
}

async fn load_sources(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    candidates: &[NotificationReadCandidate],
) -> Result<HashMap<Uuid, Source>> {
    let ids = ids(candidates.iter().filter_map(|c| c.event_id));
    let events = scoped!(
        tx,
        event,
        tenant,
        ids,
        event::Column::Kind
            .is_in(["comment.added", "comment.edited"])
            .and(event::Column::SchemaVersion.eq(1))
    );
    Ok(candidates
        .iter()
        .filter_map(|candidate| {
            let row = events.get(&candidate.event_id?)?;
            let refs: Refs = serde_json::from_value(row.refs.clone()).ok()?;
            let target: Target = serde_json::from_value(row.metadata.clone()).ok()?;
            let space = row.space_id?;
            let record = refs.record?;
            let outer = refs.outermost?;
            let outer_kind = match target.record_kind {
                Kind::Entry | Kind::Proposal => "knowledge",
                Kind::File | Kind::Result => "task",
            };
            if record.kind != "comment"
                || outer.kind != outer_kind
                || refs.space_id != Some(space)
                || candidate.space_id != Some(space)
                || candidate.refs.as_slice() != [(record.kind, record.id), (outer.kind, outer.id)]
            {
                return None;
            }
            let author = serde_json::from_value::<Actor>(row.actor.clone()?)
                .ok()?
                .person_id;
            Some((
                candidate.id,
                Source {
                    comment: record.id,
                    space,
                    outer: outer.id,
                    version: refs.version,
                    author,
                    target,
                },
            ))
        })
        .collect())
}

impl Source {
    fn record_scopes(&self) -> impl Iterator<Item = Scope> {
        [
            Some(Scope {
                kind: Record,
                id: self.outer,
            }),
            Some(Scope {
                kind: if self.target.record_kind == Kind::File {
                    File
                } else {
                    Record
                },
                id: self.target.record_id,
            }),
            self.target.version_id.map(|id| Scope { kind: Version, id }),
        ]
        .into_iter()
        .flatten()
    }

    fn key(&self) -> &str {
        &self.target.record_key
    }

    fn kind(&self) -> &'static str {
        match self.target.record_kind {
            Kind::Entry | Kind::Proposal => "knowledge",
            Kind::File => "file",
            Kind::Result => "task",
        }
    }
}

type Tombstones = HashSet<(Scope, ErasureCause)>;

async fn tombstones(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    sources: &HashMap<Uuid, Source>,
) -> Result<Tombstones> {
    let scopes: HashSet<_> = sources
        .values()
        .flat_map(|source| {
            source.record_scopes().chain([Scope {
                kind: Space,
                id: source.space,
            }])
        })
        .chain([Scope {
            kind: Tenant,
            id: tenant,
        }])
        .collect();
    let mut found = HashSet::new();
    for chunk in Vec::from_iter(scopes).chunks(250) {
        found.extend(
            covering_tombstones(tx, chunk)
                .await?
                .into_iter()
                .map(|t| (t.scope, t.cause)),
        );
    }
    Ok(found)
}

struct Records {
    entries: HashMap<Uuid, entry::Model>,
    file_versions: Versions,
    files: HashMap<Uuid, file::Model>,
    people: People,
    proposals: Proposals,
    requests: Requests,
    results: Versions,
    tasks: HashMap<Uuid, task::Model>,
    versions: Versions,
    removals: CommentRemovals,
    tenant: Uuid,
    link_base: Option<String>,
}

struct ProposalTarget {
    space: Uuid,
    entry: Uuid,
    request: Uuid,
    pending: bool,
    new_rule: Option<bool>,
}

impl Records {
    async fn load(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        sources: &HashMap<Uuid, Source>,
        link_base: Option<&Url>,
    ) -> Result<Self> {
        let outer_ids = |kinds: &[Kind]| {
            ids(sources
                .values()
                .filter(|s| kinds.contains(&s.target.record_kind))
                .map(|s| s.outer))
        };
        let entries = scoped!(tx, entry, tenant, outer_ids(&[Kind::Entry, Kind::Proposal]));
        let file_ids = ids(sources
            .values()
            .filter(|s| s.target.record_kind == Kind::File)
            .map(|s| s.target.record_id));
        let files = scoped!(tx, file, tenant, file_ids);
        let file_versions = file_versions(tx, tenant, sources).await?;
        let tasks = scoped!(tx, task, tenant, outer_ids(&[Kind::Result, Kind::File]));
        let (proposals, requests) = proposal_targets(tx, tenant, sources, link_base).await?;
        let (versions, results) = versions(tx, tenant, sources).await?;
        let (people, removals) = people_and_removals(tx, tenant, sources, &entries).await?;
        Ok(Self {
            entries,
            file_versions,
            files,
            people,
            proposals,
            requests,
            results,
            tasks,
            versions,
            removals,
            tenant,
            link_base: link_base.map(|base| base.as_str().to_owned()),
        })
    }

    fn open<'a>(
        &'a self,
        source: &'a Source,
        (place, role): (&'a InboxSpace, SpaceRole),
        marks: &Tombstones,
        namespace: &str,
    ) -> Option<Open<'a>> {
        use ErasureCause::{Deletion, Erasure, Removal};
        let covered = |cause| {
            source
                .record_scopes()
                .any(|scope| marks.contains(&(scope, cause)))
        };
        if marks.iter().any(|(scope, _)| scope.kind == Tenant) || covered(Deletion) {
            return None;
        }
        let erased = covered(Erasure);
        if source.target.record_kind == Kind::Proposal
            && self
                .pending_rule(source)
                .is_some_and(|rule| !proposal_visible(role, rule))
        {
            return None;
        }
        if erased {
            return Some(Open {
                source,
                place,
                erased,
                removal: None,
                route: None,
                records: vec![erased_fact(source.kind(), source.key().to_owned())],
            });
        }
        let (route, mut records) = self.target_records(source, (namespace, &place.slug))?;
        let deleted_at = self.entry(source).and_then(|e| e.deleted_at);
        let removal = (covered(Removal) || deleted_at.is_some()).then(|| {
            self.removals
                .get(&source.outer)
                .cloned()
                .unwrap_or_else(|| CommentNoticeRemoval {
                    by: None,
                    at: deleted_at.map(|at| at.to_utc()),
                })
        });
        if let Some(removal) = &removal {
            let title = removal_title(removal);
            records[0] = removed_fact(source.kind(), source.key().to_owned(), title);
        }
        Some(Open {
            source,
            place,
            erased,
            removal,
            route: Some(route),
            records,
        })
    }

    fn entry(&self, source: &Source) -> Option<&entry::Model> {
        self.entries
            .get(&source.outer)
            .filter(|row| row.space_id == source.space)
    }

    fn pending_rule(&self, source: &Source) -> Option<bool> {
        let Some(proposal) = self.proposals.get(&source.target.record_id) else {
            // A purged proposal has no Rule status to authorize a broader audience.
            return Some(true);
        };
        proposal
            .pending
            .then(|| proposal.new_rule.is_some() || self.entry(source).is_none_or(|e| e.rule))
    }

    fn target_records<'a>(
        &'a self,
        s: &'a Source,
        (namespace, space): (&str, &str),
    ) -> Option<(RecordRoute<'a>, Vec<InboxRecordFact>)> {
        let target = &s.target;
        let mut fact = InboxRecordFact::builder()
            .key(s.key())
            .kind(Some(s.kind().into()))
            .build();
        fact.id = Some(target.record_id.to_string());
        fact.read_command = Some(read_command(s.kind(), s.key(), namespace, space));
        let link = |kind, token: &str| {
            self.link_base
                .as_deref()
                .map(|base| short_link_address(base, kind, token))
        };
        let route = match target.record_kind {
            Kind::Entry => {
                let entry = self
                    .entry(s)
                    .filter(|e| e.id == target.record_id && e.latest_version.is_some())?;
                if !valid_version(&self.versions, s, s.outer) {
                    return None;
                }
                fact.title = Some(display_name_or_derived(
                    &entry.path,
                    entry.display_name.as_deref(),
                    entry.derived_display_name.as_deref(),
                ));
                fact.state = Some(inbox_knowledge_state(entry.latest_version));
                fact.short_link = entry
                    .deleted_at
                    .is_none()
                    .then(|| link(LinkKind::Knowledge, &entry.link_token))
                    .flatten();
                ("knowledge", entry.path.as_str())
            }
            Kind::File => {
                let file = self.file(s)?;
                fact.title = Some(file_display_name(file));
                fact.short_link = link(LinkKind::File, &file.link_token);
                ("files", s.key())
            }
            Kind::Proposal => {
                let (path, request) = self.proposal_record(s, &mut fact, (namespace, space))?;
                return Some((path, vec![fact, request]));
            }
            Kind::Result => {
                let task = self
                    .tasks
                    .get(&s.outer)
                    .filter(|t| t.space_id == s.space && t.id == target.record_id)?;
                if !valid_version(&self.results, s, s.outer) {
                    return None;
                }
                fact.id = Some(encode_task_id(task.random_id));
                fact.short_link = link(LinkKind::Task, &task.link_token);
                fact.title = Some(task.title.clone());
                fact.state = Some(inbox_task_state(&task.state));
                ("tasks", s.key())
            }
        };
        Some((route, vec![fact]))
    }

    fn file(&self, source: &Source) -> Option<&file::Model> {
        self.tasks
            .get(&source.outer)
            .filter(|task| task.space_id == source.space)?;
        let file = self
            .files
            .get(&source.target.record_id)
            .filter(|file| file.space_id == source.space && file.task_id == Some(source.outer))?;
        let visible = if file.link_address.is_some() {
            file.completed_at.is_some()
                && source.target.version_id.is_none()
                && source.version.is_none()
        } else {
            valid_version(&self.file_versions, source, file.id)
        };
        visible.then_some(file)
    }

    fn proposal_record<'a>(
        &'a self,
        s: &'a Source,
        fact: &mut InboxRecordFact,
        (namespace, space): (&str, &str),
    ) -> Option<(RecordRoute<'a>, InboxRecordFact)> {
        let proposal = self.proposals.get(&s.target.record_id)?;
        let entry = self.entry(s)?;
        let key = s.target.proposal_request_key.as_deref()?;
        let (request_space, number, status, short_link) = self.requests.get(&proposal.request)?;
        if proposal.space != s.space
            || proposal.entry != entry.id
            || *request_space != s.space
            || format_key(KeyKind::Request, *number) != key
        {
            return None;
        }
        fact.id = Some(entry.id.to_string());
        fact.short_link = entry
            .deleted_at
            .is_none()
            .then(|| {
                self.link_base
                    .as_deref()
                    .map(|base| short_link_address(base, LinkKind::Knowledge, &entry.link_token))
            })
            .flatten();
        fact.title = Some(display_name_or_derived(
            &entry.path,
            entry.display_name.as_deref(),
            entry.derived_display_name.as_deref(),
        ));
        fact.state = Some(inbox_knowledge_state(entry.latest_version));
        let request = InboxRecordFact::builder()
            .id(Some(proposal.request.to_string()))
            .kind(Some("request".into()))
            .key(key)
            .read_command(Some(read_command("request", key, namespace, space)))
            .title(Some(format!("Knowledge proposal for {}", s.key())))
            .state(Some(request_state(status)))
            .short_link(short_link.clone())
            .build();
        Some((("requests", key), request))
    }
}

type Proposals = HashMap<Uuid, ProposalTarget>;
type Requests = HashMap<Uuid, (Uuid, i64, String, Option<String>)>;
type Versions = HashMap<Uuid, (Uuid, i64)>;
type People = HashMap<Uuid, space_person::Model>;
type CommentRemovals = HashMap<Uuid, CommentNoticeRemoval>;

async fn proposal_targets(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    sources: &HashMap<Uuid, Source>,
    link_base: Option<&Url>,
) -> Result<(Proposals, Requests)> {
    let ids = ids(sources
        .values()
        .filter(|s| s.target.record_kind == Kind::Proposal)
        .map(|s| s.target.record_id));
    let proposals: Proposals = properties!(
        tx,
        proposal,
        tenant,
        ids,
        [SpaceId, KnowledgeId, RequestId, Status, NewRule],
        (Uuid, Uuid, Uuid, Uuid, String, Option<bool>)
    )
    .into_iter()
    .map(|(id, space, entry, request, status, new_rule)| {
        (
            id,
            ProposalTarget {
                space,
                entry,
                request,
                pending: status == "pending",
                new_rule,
            },
        )
    })
    .collect();
    let mut keys: Vec<_> = proposals.values().map(|p| p.request).collect();
    keys.sort_unstable();
    keys.dedup();
    let requests = properties!(
        tx,
        request,
        tenant,
        keys,
        [SpaceId, Number, Status, LinkToken],
        (Uuid, Option<Uuid>, Option<i64>, String, String)
    )
    .into_iter()
    .filter_map(|(id, space, number, status, token)| {
        let link =
            link_base.map(|base| short_link_address(base.as_str(), LinkKind::Request, &token));
        Some((id, (space?, number?, status, link)))
    })
    .collect();
    Ok((proposals, requests))
}

fn request_state(status: &str) -> String {
    match status {
        "approved" => "Approved",
        "pending" => "Pending",
        "rejected" => "Rejected",
        "resolved" => "Resolved",
        "stale" => "Stale",
        "withdrawn" => "Withdrawn",
        _ => status,
    }
    .into()
}

async fn versions(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    sources: &HashMap<Uuid, Source>,
) -> Result<(Versions, Versions)> {
    let entries = properties!(
        tx,
        version,
        tenant,
        version_ids(sources, Kind::Entry),
        [KnowledgeId, Version],
        (Uuid, Uuid, i64)
    );
    let results = properties!(
        tx,
        result,
        tenant,
        version_ids(sources, Kind::Result),
        [TaskId, Version],
        (Uuid, Uuid, i64)
    );
    Ok((version_map(entries), version_map(results)))
}

async fn file_versions(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    sources: &HashMap<Uuid, Source>,
) -> Result<Versions> {
    use file_version::Column as V;
    let query = file_version::Entity::find()
        .select_only()
        .columns([V::Id, V::FileId, V::VersionNumber])
        .filter(V::TenantId.eq(tenant))
        .filter(V::CompletedAt.is_not_null())
        .filter(V::RefusedAt.is_null())
        .filter(V::ErasedAt.is_null());
    Ok(version_map(batch!(
        tx,
        file_version,
        Id,
        version_ids(sources, Kind::File),
        query,
        (Uuid, Uuid, i64)
    )))
}

fn version_ids(sources: &HashMap<Uuid, Source>, kind: Kind) -> Vec<Uuid> {
    ids(sources
        .values()
        .filter(|s| s.target.record_kind == kind)
        .filter_map(|s| s.target.version_id))
}

fn version_map(rows: Vec<(Uuid, Uuid, i64)>) -> Versions {
    rows.into_iter()
        .map(|(id, parent, number)| (id, (parent, number)))
        .collect()
}

fn removal_title(removal: &CommentNoticeRemoval) -> String {
    let date = removal.at.map(|at| format_month_day(at.fixed_offset()));
    match (&removal.by, date) {
        (Some(name), Some(date)) => format!("Removed by {name} · {date}"),
        (None, Some(date)) => format!("Removed · {date}"),
        (_, None) => "Removed".into(),
    }
}

async fn people_and_removals(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    sources: &HashMap<Uuid, Source>,
    entries: &HashMap<Uuid, entry::Model>,
) -> Result<(People, CommentRemovals)> {
    let deletions = load_removals(tx, tenant, entries).await?;
    let ids = ids(sources
        .values()
        .map(|s| s.author)
        .chain(deletions.values().map(|(by, _)| *by)));
    let people: People = people_by_ids(tx, tenant, &ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let removals = deletions
        .into_iter()
        .map(|(id, (by, date))| {
            let name = people
                .get(&by)
                .map(|p| p.name.clone())
                .filter(|name| !name.trim().is_empty());
            let removal = CommentNoticeRemoval {
                by: name,
                at: Some(date.to_utc()),
            };
            (id, removal)
        })
        .collect();
    Ok((people, removals))
}

async fn people_by_ids(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<Vec<space_person::Model>> {
    Ok(PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(
            &tenant.to_string(),
            &ids.iter().map(Uuid::to_string).collect::<Vec<_>>(),
        )
        .await?)
}

type Removals = HashMap<Uuid, (Uuid, DateTime<FixedOffset>)>;

async fn load_removals(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    entries: &HashMap<Uuid, entry::Model>,
) -> Result<Removals> {
    let ids = ids(entries
        .values()
        .filter(|e| e.deleted_at.is_some())
        .map(|e| e.id));
    use sea_orm::QueryOrder;
    Ok(batch!(
        tx,
        version,
        KnowledgeId,
        ids,
        version::Entity::find()
            .select_only()
            .columns([
                version::Column::KnowledgeId,
                version::Column::AppliedBy,
                version::Column::CreatedAt
            ])
            .filter(version::Column::TenantId.eq(tenant))
            .filter(version::Column::Kind.eq("deletion"))
            .order_by_asc(version::Column::Version),
        (Uuid, Uuid, DateTime<FixedOffset>)
    )
    .into_iter()
    .map(|(id, by, date)| (id, (by, date)))
    .collect())
}

fn valid_version(versions: &Versions, s: &Source, parent: Uuid) -> bool {
    s.target
        .version_id
        .and_then(|id| versions.get(&id))
        .is_some_and(|(id, number)| *id == parent && Some(*number) == s.version)
}

async fn authorize(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    records: &Records,
    open: &mut HashMap<Uuid, Open<'_>>,
) -> Result<()> {
    let ops = |s: &Source| {
        let (read, extra) = match s.target.record_kind {
            Kind::Entry => (
                "get_knowledge",
                (records.entry(s).and_then(|e| e.latest_version) != s.version)
                    .then_some("get_knowledge_history"),
            ),
            Kind::File => ("get_file", None),
            Kind::Proposal => (
                "get_request",
                records.pending_rule(s).map(|_| "list_knowledge_proposals"),
            ),
            Kind::Result => ("get_task", None),
        };
        ["list_comments", read].into_iter().chain(extra)
    };
    let keys: BTreeSet<_> = open
        .values()
        .flat_map(|open| ops(open.source).map(|op| (open.source.space, op)))
        .collect();
    let targets: Vec<_> = keys.iter().map(|(space, _)| space.to_string()).collect();
    let calls: Vec<_> = keys
        .iter()
        .zip(&targets)
        .map(|((_, op), target)| CallContext {
            caller,
            operation: CallOperation::Read(op),
            target: CallTarget::Space(target),
            space: None,
            person_add: None,
            new_agent: false,
            host_kind: None,
        })
        .collect();
    let allowed: HashSet<_> = keys
        .into_iter()
        .zip(policy.allow_batch(tx, &calls).await?)
        .filter_map(|(key, allowance)| (allowance == Allowance::Allowed).then_some(key))
        .collect();
    open.retain(|_, open| ops(open.source).all(|op| allowed.contains(&(open.source.space, op))));
    Ok(())
}

async fn finish(
    tx: &DatabaseTransaction,
    records: &Records,
    (web_base, namespace): (&Url, &str),
    open: HashMap<Uuid, Open<'_>>,
) -> Result<HashMap<Uuid, CommentNotificationRead>> {
    let tenant = records.tenant;
    let ids = ids(open
        .values()
        .filter(|open| !open.erased)
        .map(|open| open.source.comment));
    let comments = scoped!(
        tx,
        comment,
        tenant,
        ids,
        comment::Column::State.is_in(["live", "text_removed"])
    );
    let mentions = comment_mentions(tx, tenant, &comments).await?;
    let removals = comment_removals(tx, tenant, &comments).await?;
    let mut out = HashMap::new();
    for (id, open) in open {
        let s = open.source;
        let mut names = BTreeMap::from([(open.place.id, open.place.name.clone())]);
        names.extend(
            records
                .people
                .get(&s.author)
                .map(|p| (p.id, p.name.clone())),
        );
        let quote = if open.erased {
            None
        } else {
            let Some(row) = comments.get(&s.comment).filter(|row| {
                row.space_id == s.space
                    && row.outer_id == s.outer
                    && row.record_id == s.target.record_id
                    && row.version_id == s.target.version_id
                    && row.author_id == s.author
            }) else {
                continue;
            };
            row.body
                .as_ref()
                .map(|body| expand_quote(body, &mentions[&row.id]))
        };
        let link = open.route.and_then(|(route, path)| {
            record_url(web_base, [namespace, &open.place.slug, route], path)
        });
        out.insert(
            id,
            CommentNotificationRead {
                names,
                quote,
                erased: open.erased,
                removal: removals.get(&s.comment).cloned().or(open.removal),
                link,
                records: open.records,
            },
        );
    }
    Ok(out)
}

async fn comment_removals(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    comments: &HashMap<Uuid, comment::Model>,
) -> Result<CommentRemovals> {
    let ids = ids(comments.values().filter_map(|row| row.removed_by));
    let names: HashMap<_, _> = people_by_ids(tx, tenant, &ids)
        .await?
        .into_iter()
        .map(|person| (person.id, person.name))
        .collect();
    Ok(comments
        .values()
        .filter_map(|row| {
            let at = row.removed_at?.to_utc();
            let by = row.removed_by.and_then(|id| names.get(&id)).cloned();
            Some((row.id, CommentNoticeRemoval { by, at: Some(at) }))
        })
        .collect())
}

async fn comment_mentions(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    comments: &HashMap<Uuid, comment::Model>,
) -> Result<HashMap<Uuid, HashMap<Uuid, String>>> {
    let by_comment = comments
        .values()
        .map(|row| Ok((row.id, decode_mentions(row.mentions.as_ref())?)))
        .collect::<Result<HashMap<_, _>>>()?;
    let ids = ids(by_comment.values().flatten().copied());
    let people: HashMap<_, _> = people_by_ids(tx, tenant, &ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row.username))
        .collect();
    Ok(by_comment
        .into_iter()
        .map(|(comment, ids)| {
            (
                comment,
                ids.into_iter()
                    .filter_map(|id| Some((id, people.get(&id)?.clone())))
                    .collect(),
            )
        })
        .collect())
}

fn record_url(base: &Url, [namespace, space, route]: [&str; 3], path: &str) -> Option<Url> {
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend([namespace, space, route])
        .extend(path.split('/'));
    Some(url)
}
