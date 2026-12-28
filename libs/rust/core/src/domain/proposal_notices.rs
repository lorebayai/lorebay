use std::collections::{BTreeSet, HashMap};

use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::knowledge::display_name_or_derived;
use super::notification_reads::{READ_BATCH, TOMBSTONE_BATCH};
use super::person_request_list::format_decline_reason;
use super::{DeclineReason, ProposalFacts};
use crate::entity::{space_knowledge as entry, space_knowledge_proposal as proposal};
use crate::events::tombstone_read_error;
use crate::repository::RequestRelayRepository;

/// What a proposal's notice is about, as its event names it.
#[derive(Clone, Copy)]
pub(super) enum ProposalSource {
    Approved {
        tenant: Uuid,
        request: Uuid,
        entry: Uuid,
        decision: Uuid,
    },
    Declined {
        request: Uuid,
        decision: Uuid,
    },
    OutOfDate {
        request: Option<Uuid>,
        entry: Uuid,
        proposal: Option<Uuid>,
    },
}

struct Entry {
    path: String,
    removed: bool,
    title: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ProposalWords {
    pub(super) title: (Uuid, String),
    #[builder(default = None)]
    pub(super) facts: Option<ProposalFacts>,
}

type TakenBackApprovals = HashMap<(Uuid, Uuid, Uuid, Uuid), Uuid>;

/// Each proposal notice's entry title and current facts, by event ID.
/// A notice whose proposal, request or entry is erased or deleted says nothing of it.
pub(super) async fn load_proposal_words(
    connection: &impl ConnectionTrait,
    sources: &[(Uuid, ProposalSource)],
) -> Result<HashMap<Uuid, ProposalWords>, DbErr> {
    let proposals = load_proposals(connection, sources).await?;
    let taken_back = taken_back_approvals(connection, sources).await?;
    let mut entry_ids = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for (_, source) in sources {
        ids.extend(source.request());
        match *source {
            ProposalSource::Approved { entry, .. } | ProposalSource::OutOfDate { entry, .. } => {
                entry_ids.insert(entry);
            }
            ProposalSource::Declined { .. } => {}
        }
    }
    for row in proposals.values().flatten() {
        ids.insert(row.id);
        entry_ids.insert(row.knowledge_id);
        entry_ids.extend(row.decline_duplicate_of);
    }
    ids.extend(&entry_ids);
    let gone = load_tombstoned(connection, &ids.into_iter().collect::<Vec<_>>()).await?;
    entry_ids.retain(|id| !gone.contains(id));
    let entries = load_entries(connection, &entry_ids.into_iter().collect::<Vec<_>>()).await?;
    let words = sources.iter().filter_map(|(event, source)| {
        let reopened = match source {
            ProposalSource::Approved {
                tenant,
                request,
                entry,
                decision,
            } => taken_back
                .get(&(*tenant, *request, *entry, *decision))
                .copied(),
            _ => None,
        };
        let rows: Vec<_> = source.proposals(&proposals, reopened).collect();
        // A request whose proposal is no longer stored says nothing either.
        if source.request().is_some() && rows.is_empty() {
            return None;
        }
        let mut ids = source
            .request()
            .into_iter()
            .chain(rows.iter().map(|row| row.id));
        if ids.any(|id| gone.contains(&id)) {
            return None;
        }
        let mut words = source.words(rows.first().copied(), &entries)?;
        if reopened.is_some() {
            words.facts = Some(ProposalFacts::TakenBack);
        }
        Some((*event, words))
    });
    Ok(words.collect())
}

impl ProposalSource {
    fn request(&self) -> Option<Uuid> {
        match *self {
            Self::Approved { request, .. } | Self::Declined { request, .. } => Some(request),
            Self::OutOfDate { request, .. } => request,
        }
    }

    /// The proposals the notice may be about: one, or each on the entry for an out-of-date event
    /// recorded without its proposal's ID.
    fn proposals(
        self,
        proposals: &HashMap<Uuid, Vec<proposal::Model>>,
        reopened: Option<Uuid>,
    ) -> impl Iterator<Item = &proposal::Model> {
        let rows = self.request().and_then(|request| proposals.get(&request));
        rows.into_iter().flatten().filter(move |row| match self {
            Self::Approved { decision, .. } | Self::Declined { decision, .. } => {
                row.decision_id == Some(decision) || reopened == Some(row.id)
            }
            Self::OutOfDate {
                proposal: Some(id), ..
            } => row.id == id,
            Self::OutOfDate { entry, .. } => row.knowledge_id == entry,
        })
    }

    fn words(
        &self,
        row: Option<&proposal::Model>,
        entries: &HashMap<Uuid, Entry>,
    ) -> Option<ProposalWords> {
        match *self {
            Self::Approved { entry, .. } => {
                let found = entries.get(&entry)?;
                Some(
                    ProposalWords::builder()
                        .title((entry, found.title.clone()))
                        .facts((!found.removed).then(|| ProposalFacts::Approved {
                            path: found.path.clone(),
                        }))
                        .build(),
                )
            }
            Self::OutOfDate { entry, .. } => Some(
                ProposalWords::builder()
                    .title((entry, entries.get(&entry)?.title.clone()))
                    .build(),
            ),
            Self::Declined { decision, .. } => {
                let row = row?;
                let title = entries.get(&row.knowledge_id)?.title.clone();
                Some(
                    ProposalWords::builder()
                        .title((decision, title))
                        .facts(why(row, entries).map(|why| ProposalFacts::Declined { why }))
                        .build(),
                )
            }
        }
    }
}

async fn taken_back_approvals(
    connection: &impl ConnectionTrait,
    sources: &[(Uuid, ProposalSource)],
) -> Result<TakenBackApprovals, DbErr> {
    let mut decisions_by_tenant: HashMap<_, BTreeSet<_>> = HashMap::new();
    for (_, source) in sources {
        if let ProposalSource::Approved {
            tenant, decision, ..
        } = *source
        {
            decisions_by_tenant
                .entry(tenant)
                .or_default()
                .insert(decision);
        }
    }
    let repository = RequestRelayRepository::builder()
        .connection(connection)
        .build();
    let mut taken_back = HashMap::new();
    for (tenant, decisions) in decisions_by_tenant {
        let relays = repository
            .by_ids(tenant, &decisions.into_iter().collect::<Vec<_>>())
            .await?;
        taken_back.extend(
            relays
                .into_iter()
                .filter(|relay| relay.operation == "approve_knowledge" && relay.voided_at.is_some())
                .filter_map(|relay| {
                    Some((
                        (tenant, relay.request_id?, relay.knowledge_id?, relay.id),
                        relay.proposal_id?,
                    ))
                }),
        );
    }
    Ok(taken_back)
}

fn why(row: &proposal::Model, entries: &HashMap<Uuid, Entry>) -> Option<String> {
    let reason = row
        .decline_reason
        .as_deref()
        .and_then(|code| DeclineReason::try_from(code).ok());
    let duplicate = row
        .decline_duplicate_of
        .and_then(|id| entries.get(&id))
        .filter(|entry| !entry.removed);
    format_decline_reason(
        reason,
        duplicate.map(|entry| entry.path.as_str()),
        row.reject_reason.as_deref(),
    )
}

/// The proposals of the requests that the notices name, by request, found through its index.
async fn load_proposals(
    connection: &impl ConnectionTrait,
    sources: &[(Uuid, ProposalSource)],
) -> Result<HashMap<Uuid, Vec<proposal::Model>>, DbErr> {
    let requests: BTreeSet<_> = sources
        .iter()
        .filter_map(|(_, source)| source.request())
        .collect();
    let mut proposals: HashMap<_, Vec<_>> = HashMap::new();
    for batch in requests.into_iter().collect::<Vec<_>>().chunks(READ_BATCH) {
        let rows = proposal::Entity::find()
            .filter(proposal::Column::RequestId.is_in(batch.iter().copied()))
            .all(connection)
            .await?;
        for row in rows {
            proposals.entry(row.request_id).or_default().push(row);
        }
    }
    Ok(proposals)
}

/// The records among these that an erasure or deletion covers; what was only removed keeps its name.
async fn load_tombstoned(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeSet<Uuid>, DbErr> {
    let mut gone = BTreeSet::new();
    for batch in ids.chunks(TOMBSTONE_BATCH) {
        let scopes: Vec<_> = batch
            .iter()
            .map(|&id| Scope::builder().kind(ScopeKind::Record).id(id).build())
            .collect();
        let rows = covering_tombstones(connection, &scopes)
            .await
            .map_err(tombstone_read_error)?;
        let gone_rows = rows
            .into_iter()
            .filter(|row| row.cause != ErasureCause::Removal);
        gone.extend(gone_rows.map(|row| row.scope.id));
    }
    Ok(gone)
}

/// The entries' current titles, soft-removed ones too.
async fn load_entries(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Entry>, DbErr> {
    let mut entries = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        let rows = entry::Entity::find()
            .select_only()
            .columns([
                entry::Column::Id,
                entry::Column::Path,
                entry::Column::DisplayName,
                entry::Column::DerivedDisplayName,
                entry::Column::DeletedAt,
            ])
            .filter(entry::Column::Id.is_in(batch.iter().copied()))
            .into_tuple::<(
                Uuid,
                String,
                Option<String>,
                Option<String>,
                Option<DateTimeWithTimeZone>,
            )>()
            .all(connection)
            .await?;
        entries.extend(rows.into_iter().map(
            |(id, path, display_name, derived_display_name, deleted_at)| {
                let title = display_name_or_derived(
                    &path,
                    display_name.as_deref(),
                    derived_display_name.as_deref(),
                );
                let removed = deleted_at.is_some();
                let entry = Entry {
                    path,
                    removed,
                    title,
                };
                (id, entry)
            },
        ));
    }
    Ok(entries)
}
