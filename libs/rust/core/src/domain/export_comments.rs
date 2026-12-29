use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use serde::Serialize;
use uuid::Uuid;

use super::comments::mentions::decode_mentions;
use super::export_build::{ExportPerson, build_export_people};
use super::id::encode_task_id;
use super::people::people_with_former;
use crate::entity::{space_comment, space_knowledge_version as knowledge_version};
use crate::repository::{CommentRepository, ExportContent, RESULT_BATCH};
use crate::{CommentRecordKind, CommentState, PersonRef};

pub(super) struct ExportCommentTarget {
    pub kind: CommentRecordKind,
    pub db_id: Uuid,
    pub id: Uuid,
    pub key: String,
    pub version_ids: Vec<Uuid>,
}

#[derive(Serialize)]
pub(super) struct ExportedRecordComments {
    #[serde(skip)]
    pub id: Uuid,
    pub record: ExportCommentRecord,
    pub comments: Vec<ExportedComment>,
    pub people: Vec<ExportPerson>,
}

#[derive(Clone, Serialize)]
pub(super) struct ExportCommentRecord {
    pub kind: CommentRecordKind,
    id: String,
    pub key: String,
}

#[derive(Serialize)]
struct ExportCommentVersion {
    id: Uuid,
    number: i64,
}

#[derive(Serialize)]
pub(super) struct ExportedComment {
    id: Uuid,
    #[serde(skip)]
    included_tombstone_id: Option<Uuid>,
    number: i64,
    thread: Option<i64>,
    record: ExportCommentRecord,
    version: Option<ExportCommentVersion>,
    author: PersonRef,
    state: CommentState,
    body: Option<String>,
    created_at: ApiTime,
    edited_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_by: Option<PersonRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_at: Option<ApiTime>,
}

impl ExportedComment {
    pub(super) fn people(&self) -> impl Iterator<Item = &PersonRef> {
        [Some(&self.author), self.removed_by.as_ref()]
            .into_iter()
            .flatten()
    }

    pub(super) fn contents(&self) -> impl Iterator<Item = ExportContent> {
        let record = ExportContent::builder()
            .scope_kind(ScopeKind::Record)
            .scope_id(self.id)
            .included_tombstone_id(self.included_tombstone_id)
            .build();
        [
            Some(record),
            self.version
                .as_ref()
                .map(|version| (ScopeKind::Version, version.id).into()),
        ]
        .into_iter()
        .flatten()
    }
}

pub(super) async fn read_record_comments(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_id: Uuid,
    targets: &[ExportCommentTarget],
) -> Result<Vec<ExportedRecordComments>> {
    let mut comments = Vec::new();
    for kind in ["entry", "file", "result"] {
        let targets = targets.iter().filter(|target| target.kind_name() == kind);
        comments.extend(read_kind(tx, tenant_id, space_id, kind, targets).await?);
    }
    Ok(comments)
}

impl ExportCommentTarget {
    const fn kind_name(&self) -> &'static str {
        match self.kind {
            CommentRecordKind::Entry => "entry",
            CommentRecordKind::File => "file",
            CommentRecordKind::Proposal => "proposal",
            CommentRecordKind::Result => "result",
        }
    }

    fn record(&self) -> ExportCommentRecord {
        ExportCommentRecord {
            kind: self.kind,
            id: match self.kind {
                CommentRecordKind::Result => encode_task_id(self.id),
                _ => self.id.to_string(),
            },
            key: self.key.clone(),
        }
    }
}

async fn read_kind<'a>(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_id: Uuid,
    kind: &str,
    targets: impl Iterator<Item = &'a ExportCommentTarget>,
) -> Result<Vec<ExportedRecordComments>> {
    let targets: Vec<_> = targets.collect();
    let record_ids = targets
        .iter()
        .map(|target| target.db_id)
        .collect::<Vec<_>>();
    let repo = CommentRepository::builder().connection(tx).build();
    let mut rows = repo
        .for_export_records(tenant_id, space_id, kind, &record_ids)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let versions = if kind == "entry" {
        knowledge_versions(tx, tenant_id, &record_ids, &rows).await?
    } else {
        targets
            .iter()
            .flat_map(|target| target.version_ids.iter().map(|id| (target.db_id, *id)))
            .collect()
    };
    rows.retain(|row| {
        row.version_id
            .is_some_and(|id| versions.contains(&(row.record_id, id)))
    });
    let removals = retain_visible(tx, tenant_id, space_id, kind, &mut rows).await?;
    let starters = thread_starters(&repo, tenant_id, space_id, kind, &rows).await?;
    let mut mention_ids = HashMap::new();
    for row in &rows {
        if row.state == "live" {
            let ids = decode_mentions(row.mentions.as_ref())?;
            mention_ids.insert(row.id, ids);
        }
    }
    let person_ids = rows
        .iter()
        .flat_map(|row| [Some(row.author_id), row.removed_by].into_iter().flatten())
        .chain(mention_ids.values().flatten().copied())
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let people = people_with_former(tx, &tenant_id.to_string(), &person_ids).await?;
    Ok(group_comments(
        targets,
        rows,
        &starters,
        (&people, &mention_ids),
        &removals,
    ))
}

async fn thread_starters(
    repo: &CommentRepository<'_, DatabaseTransaction>,
    tenant_id: Uuid,
    space_id: Uuid,
    kind: &str,
    rows: &[space_comment::Model],
) -> Result<HashMap<Uuid, i64>> {
    let mut starters: HashMap<_, _> = rows
        .iter()
        .filter(|row| row.thread_id.is_none())
        .map(|row| (row.id, row.number))
        .collect();
    let missing: HashSet<_> = rows
        .iter()
        .filter_map(|row| row.thread_id)
        .filter(|id| !starters.contains_key(id))
        .collect();
    starters.extend(
        repo.starter_numbers(
            tenant_id,
            space_id,
            kind,
            &missing.into_iter().collect::<Vec<_>>(),
        )
        .await?,
    );
    Ok(starters)
}

type CommentPeople = HashMap<String, (String, bool)>;
type CommentMentions = HashMap<Uuid, Vec<Uuid>>;

fn group_comments(
    targets: Vec<&ExportCommentTarget>,
    rows: Vec<space_comment::Model>,
    starters: &HashMap<Uuid, i64>,
    (people, mention_ids): (&CommentPeople, &CommentMentions),
    removals: &HashMap<Scope, Uuid>,
) -> Vec<ExportedRecordComments> {
    let mut by_record = HashMap::<_, Vec<_>>::new();
    for row in rows {
        by_record.entry(row.record_id).or_default().push(row);
    }
    targets
        .into_iter()
        .filter_map(|target| {
            let record = target.record();
            let record_rows = by_record.remove(&target.db_id)?;
            let listed = record_rows.iter().flat_map(|row| {
                [Some(row.author_id), row.removed_by]
                    .into_iter()
                    .flatten()
                    .chain(mention_ids.get(&row.id).into_iter().flatten().copied())
            });
            let people_list = build_export_people(listed, people);
            let mut comments: Vec<_> = record_rows
                .into_iter()
                .map(|row| {
                    let included = removals.get(&comment_scope(row.id)).copied();
                    export_comment(row, &record, starters, people, included)
                })
                .collect();
            comments.sort_unstable_by_key(|row| (row.thread.unwrap_or(row.number), row.number));
            Some(ExportedRecordComments {
                id: target.id,
                record,
                comments,
                people: people_list,
            })
        })
        .collect()
}

async fn knowledge_versions(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    record_ids: &[Uuid],
    rows: &[space_comment::Model],
) -> Result<HashSet<(Uuid, Uuid)>> {
    let ids: HashSet<_> = rows.iter().filter_map(|row| row.version_id).collect();
    let ids = ids.into_iter().collect::<Vec<_>>();
    let mut versions = HashSet::new();
    for chunk in ids.chunks(RESULT_BATCH) {
        versions.extend(
            knowledge_version::Entity::find()
                .filter(knowledge_version::Column::TenantId.eq(tenant_id))
                .filter(knowledge_version::Column::KnowledgeId.is_in(record_ids.iter().copied()))
                .filter(knowledge_version::Column::Id.is_in(chunk.iter().copied()))
                .select_only()
                .columns([
                    knowledge_version::Column::KnowledgeId,
                    knowledge_version::Column::Id,
                ])
                .into_tuple::<(Uuid, Uuid)>()
                .all(tx)
                .await?,
        );
    }
    Ok(versions)
}

async fn retain_visible(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_id: Uuid,
    kind: &str,
    rows: &mut Vec<space_comment::Model>,
) -> Result<HashMap<Scope, Uuid>> {
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let tenant = Scope {
        kind: ScopeKind::Tenant,
        id: tenant_id,
    };
    let space = Scope {
        kind: ScopeKind::Space,
        id: space_id,
    };
    let scopes: Vec<_> = [tenant, space]
        .into_iter()
        .chain(rows.iter().flat_map(|row| comment_scopes(kind, row)))
        .collect();
    let mut erased = HashSet::new();
    let mut removed = HashMap::new();
    for tombstone in covering_tombstones(tx, &scopes).await? {
        match tombstone.cause {
            ErasureCause::Deletion | ErasureCause::Erasure => {
                erased.insert(tombstone.scope);
            }
            ErasureCause::Removal => {
                removed.insert(tombstone.scope, tombstone.id);
            }
        }
    }
    rows.retain(|row| {
        !erased.contains(&tenant)
            && !erased.contains(&space)
            && comment_scopes(kind, row).all(|scope| {
                let checks_removal = match scope.kind {
                    ScopeKind::Record => scope.id == row.id && row.state == "live",
                    ScopeKind::File | ScopeKind::Version => kind == "file",
                    _ => false,
                };
                !erased.contains(&scope) && !(checks_removal && removed.contains_key(&scope))
            })
    });
    Ok(removed)
}

fn comment_scopes(kind: &str, row: &space_comment::Model) -> impl Iterator<Item = Scope> {
    [
        Some(Scope {
            kind: ScopeKind::Record,
            id: row.outer_id,
        }),
        Some(comment_scope(row.id)),
        (kind == "file").then_some(Scope {
            kind: ScopeKind::File,
            id: row.record_id,
        }),
        row.version_id.map(|id| Scope {
            kind: ScopeKind::Version,
            id,
        }),
    ]
    .into_iter()
    .flatten()
}

fn comment_scope(id: Uuid) -> Scope {
    Scope {
        kind: ScopeKind::Record,
        id,
    }
}

fn export_comment(
    row: space_comment::Model,
    record: &ExportCommentRecord,
    starters: &HashMap<Uuid, i64>,
    people: &HashMap<String, (String, bool)>,
    included_tombstone_id: Option<Uuid>,
) -> ExportedComment {
    let live = row.state == "live";
    ExportedComment {
        id: row.id,
        included_tombstone_id,
        number: row.number,
        thread: row.thread_id.and_then(|id| starters.get(&id).copied()),
        record: record.clone(),
        version: row
            .version_id
            .zip(row.version_number)
            .map(|(id, number)| ExportCommentVersion { id, number }),
        author: export_person(row.author_id, people),
        state: if live {
            CommentState::Live
        } else {
            CommentState::TextRemoved
        },
        body: if live { row.body } else { None },
        created_at: ApiTime(row.created_at.with_timezone(&Utc)),
        edited_at: row.edited_at.map(|time| ApiTime(time.with_timezone(&Utc))),
        removed_by: row.removed_by.map(|id| export_person(id, people)),
        removed_at: row.removed_at.map(|time| ApiTime(time.with_timezone(&Utc))),
    }
}

fn export_person(id: Uuid, people: &HashMap<String, (String, bool)>) -> PersonRef {
    match people.get(&id.to_string()) {
        Some((name, former)) => PersonRef {
            id,
            name: name.clone(),
            former: *former,
        },
        None => PersonRef {
            id,
            name: "a former member".to_owned(),
            former: true,
        },
    }
}
