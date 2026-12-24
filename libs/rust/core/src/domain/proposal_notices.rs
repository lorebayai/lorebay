use std::collections::{BTreeSet, HashMap};

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use uuid::Uuid;

use super::DeclineReason;
use super::knowledge::display_name_or_derived;
use super::notification_reads::{READ_BATCH, TOMBSTONE_BATCH};
use super::person_request_list::format_decline_reason;
use crate::entity::{space_knowledge as entry, space_knowledge_proposal as proposal};

/// What a proposal's notice is about, as its event names it.
#[derive(Clone, Copy)]
pub(super) enum ProposalSource {
    Approved { request: Uuid, entry: Uuid },
    Declined { request: Uuid, decision: Uuid },
    OutOfDate { entry: Uuid },
}

struct Entry {
    path: String,
    removed: bool,
    title: String,
}

/// What each proposal notice says, by event ID: its entry's title, under the entry's ID or the
/// declining decision's, and under the request's ID why it was declined or the approved entry's path.
pub(super) async fn load_proposal_words(
    connection: &impl ConnectionTrait,
    sources: &[(Uuid, ProposalSource)],
) -> Result<HashMap<Uuid, Vec<(Uuid, String)>>, DbErr> {
    let declined = load_declined(connection, sources).await?;
    let mut ids = BTreeSet::new();
    ids.extend(sources.iter().filter_map(|(_, source)| match source {
        ProposalSource::Approved { entry, .. } | ProposalSource::OutOfDate { entry } => {
            Some(*entry)
        }
        ProposalSource::Declined { .. } => None,
    }));
    ids.extend(declined.values().map(|row| row.knowledge_id));
    ids.extend(declined.values().filter_map(|row| row.decline_duplicate_of));
    let entries = load_entries(connection, &ids.into_iter().collect::<Vec<_>>()).await?;
    let words = sources.iter().filter_map(|(event, source)| {
        let words = match *source {
            ProposalSource::Approved { request, entry } => {
                let found = entries.get(&entry)?;
                let mut words = vec![(entry, found.title.clone())];
                words.extend((!found.removed).then(|| (request, found.path.clone())));
                words
            }
            ProposalSource::OutOfDate { entry } => {
                vec![(entry, entries.get(&entry)?.title.clone())]
            }
            ProposalSource::Declined { request, decision } => {
                let row = declined.get(&decision)?;
                let title = entries.get(&row.knowledge_id)?.title.clone();
                let mut words = vec![(decision, title)];
                words.extend(why(row, &entries).map(|why| (request, why)));
                words
            }
        };
        Some((*event, words))
    });
    Ok(words.collect())
}

fn why(row: &proposal::Model, entries: &HashMap<Uuid, Entry>) -> Option<String> {
    let reason = row
        .decline_reason
        .as_deref()
        .and_then(|code| DeclineReason::try_from(code).ok());
    let duplicate = row.decline_duplicate_of.and_then(|id| entries.get(&id));
    format_decline_reason(
        reason,
        duplicate.map(|entry| entry.path.as_str()),
        row.reject_reason.as_deref(),
    )
}

/// The declined proposals by their decision ID, found through their requests' index.
async fn load_declined(
    connection: &impl ConnectionTrait,
    sources: &[(Uuid, ProposalSource)],
) -> Result<HashMap<Uuid, proposal::Model>, DbErr> {
    let (requests, decisions): (BTreeSet<_>, BTreeSet<_>) = sources
        .iter()
        .filter_map(|(_, source)| match source {
            ProposalSource::Declined { request, decision } => Some((*request, *decision)),
            ProposalSource::Approved { .. } | ProposalSource::OutOfDate { .. } => None,
        })
        .unzip();
    let mut declined = HashMap::new();
    for batch in requests.into_iter().collect::<Vec<_>>().chunks(READ_BATCH) {
        let rows = proposal::Entity::find()
            .filter(proposal::Column::RequestId.is_in(batch.iter().copied()))
            .all(connection)
            .await?;
        declined.extend(rows.into_iter().filter_map(|row| {
            let decision = row.decision_id.filter(|id| decisions.contains(id))?;
            Some((decision, row))
        }));
    }
    Ok(declined)
}

/// The entries' current titles, removed ones too; an erased entry has none.
async fn load_entries(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Entry>, DbErr> {
    let mut entries = HashMap::new();
    for batch in ids.chunks(TOMBSTONE_BATCH) {
        let scopes: Vec<_> = batch
            .iter()
            .map(|&id| Scope::builder().kind(ScopeKind::Record).id(id).build())
            .collect();
        let erased: BTreeSet<_> = covering_tombstones(connection, &scopes)
            .await
            .map_err(|error| DbErr::Custom(error.to_string()))?
            .into_iter()
            .filter(|row| row.cause == ErasureCause::Erasure)
            .map(|row| row.scope.id)
            .collect();
        let rows = entry::Entity::find()
            .select_only()
            .columns([
                entry::Column::Id,
                entry::Column::Path,
                entry::Column::DisplayName,
                entry::Column::DeletedAt,
            ])
            .filter(entry::Column::Id.is_in(batch.iter().copied()))
            .into_tuple::<(Uuid, String, Option<String>, Option<DateTimeWithTimeZone>)>()
            .all(connection)
            .await?;
        entries.extend(
            rows.into_iter()
                .filter(|(id, ..)| !erased.contains(id))
                .map(|(id, path, display_name, deleted_at)| {
                    let title = display_name_or_derived(&path, display_name.as_deref());
                    let removed = deleted_at.is_some();
                    let entry = Entry {
                        path,
                        removed,
                        title,
                    };
                    (id, entry)
                }),
        );
    }
    Ok(entries)
}
