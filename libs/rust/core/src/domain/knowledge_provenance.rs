use std::collections::{BTreeSet, HashMap};

use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::Serialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_names, agent_names_for_caller, qualifies_for_caller};
use super::decision_channel::DecisionChannel;
use super::people::people_names;
use super::person_request_list::{own_party_approval_mark, person};
use super::task_marks::{MarkSlot, add_agent_marks};
use super::{AgentMark, KnowledgeError, PersonRequestError, PersonRequestPerson};
use crate::domain::stored::wire_time;
use crate::entity::{
    space_knowledge_version as version, space_person_request as request, space_request_relay,
};
use crate::repository::{
    KnowledgeProposalRepository, PersonRequestRepository, ProposalRequester, RequestRelayRepository,
};
use crate::{Caller, CallerError, LibraryState, OperationHandle, RequestAudience};

#[derive(Clone, Debug, Default)]
pub(super) struct VersionParty {
    pub authors: BTreeSet<Uuid>,
    pub author_agents: HashMap<Uuid, BTreeSet<Uuid>>,
    pub second_party: bool,
}

impl VersionParty {
    pub fn contains_person(&self, person_id: Uuid) -> bool {
        self.authors.contains(&person_id)
    }

    pub fn person_has_agent(&self, person_id: Uuid) -> bool {
        self.author_agents
            .get(&person_id)
            .is_some_and(|agents| !agents.is_empty())
    }
}

/// Who last marked the version in force up to date and when.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeMarkSummary {
    pub by: PersonRequestPerson,
    /// When the mark was recorded, in milliseconds since the epoch.
    pub at: i64,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_party_mark: Option<String>,
}

/// Who wrote a version, who approved it and how.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProvenance {
    /// None when Lorebay raised the change itself, as the reversal of a "Not me" does.
    pub written_by: Option<KnowledgeWriter>,
    /// None for a version written directly.
    pub approved_by: Option<PersonRequestPerson>,
    /// When the version took force, in milliseconds since the epoch.
    pub at: i64,
    /// How the approval arrived, such as "on the web"; None when it isn't known or may not be told.
    pub channel: Option<String>,
    /// Null, with no values, where `channel` is.
    pub channel_code: Option<String>,
    pub channel_values: Map<String, Value>,
    /// Says that the approver approved their own or their own agent's change.
    pub mark: Option<String>,
    /// Latest up-to-date mark on this version, populated on current-version entry reads.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marked_up_to_date: Option<KnowledgeMarkSummary>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeWriter {
    /// Who wrote it, or whom the writing agent works for.
    pub person: PersonRequestPerson,
    pub agent: Option<KnowledgeWriterAgent>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeWriterAgent {
    pub id: String,
    pub name: String,
    #[builder(default = None)]
    #[serde(skip)]
    pub mark: Option<Box<AgentMark>>,
}

/// What a version's row says about where it came from.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ProvenanceSource {
    pub knowledge_id: Uuid,
    pub version: i64,
    pub applied_by: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub takes_back: Option<i64>,
    pub request_id: Option<Uuid>,
}

impl From<&version::Model> for ProvenanceSource {
    fn from(version: &version::Model) -> Self {
        Self {
            knowledge_id: version.knowledge_id,
            version: version.version,
            applied_by: version.applied_by,
            created_at: version.created_at,
            takes_back: version.takes_back,
            request_id: version.person_request_id,
        }
    }
}

pub(super) async fn read_audience(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<RequestAudience, KnowledgeError> {
    if !caller.is_agent() {
        return Ok(RequestAudience::Direct);
    }
    state
        .request_audience(handle.transaction(), caller)
        .await
        .map_err(|error| match error.downcast::<CallerError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        })
}

/// Names who wrote and approved each version, in the order given, for entries of one space.
pub(super) async fn read_provenance(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    (space, audience): (Uuid, RequestAudience),
    sources: &[ProvenanceSource],
) -> anyhow::Result<Vec<KnowledgeProvenance>> {
    let transaction = handle.transaction();
    let tenant = caller.tenant_id.as_str();
    let lookups = read_lookups(transaction, caller, space, sources).await?;
    let mut read = sources
        .iter()
        .map(|source| lookups.provenance(source))
        .collect::<Result<Vec<_>, _>>()?;
    // What an agent reads here it may post where others read, so no channel goes to it.
    if audience == RequestAudience::SharedChannel {
        for provenance in &mut read {
            provenance.channel = None;
            provenance.channel_code = None;
            provenance.channel_values.clear();
        }
    }
    let slots = read
        .iter_mut()
        .filter_map(|provenance| provenance.written_by.as_mut()?.agent.as_mut())
        .map(mark_slot)
        .collect();
    add_agent_marks(state, transaction, tenant, slots).await?;
    Ok(read)
}

struct Lookups {
    requests: Vec<request::Model>,
    proposals: Vec<ProposalRequester>,
    relays: Vec<space_request_relay::Model>,
    people: HashMap<String, String>,
    agents: HashMap<Uuid, String>,
    bare_agents: HashMap<Uuid, String>,
}

impl Lookups {
    fn provenance(
        &self,
        source: &ProvenanceSource,
    ) -> Result<KnowledgeProvenance, PersonRequestError> {
        let applied_by = person(&self.people, source.applied_by)?;
        let at = wire_time(source.created_at);
        let request = source
            .request_id
            .and_then(|id| self.requests.iter().find(|row| row.id == id));
        // Whoever wrote directly, or took a change back, wrote the version themselves.
        let Some(request) = request.filter(|_| source.takes_back.is_none()) else {
            return Ok(KnowledgeProvenance {
                written_by: Some(KnowledgeWriter {
                    person: applied_by,
                    agent: None,
                }),
                approved_by: None,
                at,
                channel: None,
                channel_code: None,
                channel_values: Map::new(),
                mark: None,
                marked_up_to_date: None,
            });
        };
        let applied = self.applied(request.id, source);
        let written_by = if request.reverses_decision.is_some() {
            None
        } else {
            self.writer(&applied)?
        };
        let own = written_by
            .as_ref()
            .is_some_and(|writer| writer.person.id == applied_by.id);
        let mark = own.then(|| {
            let by_agent = applied.iter().any(|row| row.requester_agent_id.is_some());
            own_party_approval_mark(&applied_by.name, by_agent)
        });
        let (channel, decided) = self.channel(source, request).unzip();
        Ok(KnowledgeProvenance {
            written_by,
            approved_by: Some(applied_by),
            at,
            channel,
            channel_code: decided.as_ref().map(|channel| channel.code().to_owned()),
            channel_values: decided
                .as_ref()
                .map(DecisionChannel::values)
                .unwrap_or_default(),
            mark,
            marked_up_to_date: None,
        })
    }

    fn relay(&self, source: &ProvenanceSource) -> Option<&space_request_relay::Model> {
        find_relay(&self.relays, source)
    }

    /// The changes that made this version: the one its relay names, or else the approved ones.
    fn applied(&self, request: Uuid, source: &ProvenanceSource) -> Vec<&ProposalRequester> {
        applied_proposals(&self.proposals, &self.relays, request, source)
    }

    fn writer(
        &self,
        applied: &[&ProposalRequester],
    ) -> Result<Option<KnowledgeWriter>, PersonRequestError> {
        let Some(first) = applied.first() else {
            return Ok(None);
        };
        // Nothing tells which of two people's changes a version holds, so neither is named.
        if applied
            .iter()
            .any(|row| row.requested_by != first.requested_by)
        {
            return Ok(None);
        }
        // Two agents of one person leave no one agent to name.
        let agent = first
            .requester_agent_id
            .filter(|id| {
                applied
                    .iter()
                    .all(|row| row.requester_agent_id == Some(*id))
            })
            .and_then(|id| {
                self.agents.get(&id).map(|name| KnowledgeWriterAgent {
                    id: id.to_string(),
                    name: name.clone(),
                    mark: None,
                })
            });
        Ok(Some(KnowledgeWriter {
            person: person(&self.people, first.requested_by)?,
            agent,
        }))
    }

    /// The words Knowledge says beside the channel they are about.
    fn channel(
        &self,
        source: &ProvenanceSource,
        request: &request::Model,
    ) -> Option<(String, DecisionChannel)> {
        let worded = |channel: DecisionChannel| (channel.message().english(), channel);
        if let Some(relay) = self.relay(source) {
            let agent = self.bare_agents.get(&relay.agent_id);
            let agent = agent.map_or("an agent", String::as_str);
            return Some(worded(DecisionChannel::relayed(relay, agent)));
        }
        let applied = self.applied(request.id, source);
        let stored = applied.first().and_then(|first| {
            let channel = first.decided_channel.as_deref()?;
            let same = applied.iter().all(|row| {
                row.decided_channel.as_deref() == Some(channel)
                    && row.decided_tool == first.decided_tool
            });
            same.then_some((channel, first.decided_tool.as_deref()))
        });
        let (channel, tool) = if let Some(stored) = stored {
            stored
        } else {
            // Earlier rows only kept the request's last answer channel, which speaks for a lone change.
            let changes = self
                .proposals
                .iter()
                .filter(|row| row.request_id == request.id)
                .count();
            if request.status != "resolved" || changes != 1 {
                return None;
            }
            (
                request.decided_channel.as_deref()?,
                request.decided_tool.as_deref(),
            )
        };
        match channel {
            "web" | "step_up" => Some(worded(DecisionChannel::stored(Some(channel), None, tool))),
            // Knowledge names no computer.
            "cli" => Some((
                "on the CLI".to_owned(),
                DecisionChannel::CliSignIn { device: None },
            )),
            _ => None,
        }
    }
}

fn mark_slot(agent: &mut KnowledgeWriterAgent) -> MarkSlot<'_> {
    (&agent.id, &mut agent.mark)
}

async fn read_lookups(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: Uuid,
    sources: &[ProvenanceSource],
) -> anyhow::Result<Lookups> {
    let tenant = caller.tenant_id.as_str();
    let decided = sources.iter().filter_map(|source| {
        let request = source.request_id?;
        Some((request, (source.knowledge_id, source.version)))
    });
    let (request_ids, pairs): (Vec<_>, Vec<_>) = decided.unzip();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&request_ids)
        .await?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .requesters(&request_ids)
        .await?;
    let relays = RequestRelayRepository::builder()
        .connection(transaction)
        .build()
        .by_knowledge_pairs(&pairs)
        .await?;
    let people: BTreeSet<_> = sources
        .iter()
        .map(|source| source.applied_by)
        .chain(proposals.iter().map(|row| row.requested_by))
        .map(|id| id.to_string())
        .collect();
    let people = Vec::from_iter(people);
    let by_an_agent = proposals.iter().any(|row| row.requester_agent_id.is_some());
    let agents = if by_an_agent || !relays.is_empty() {
        agent_names_for_caller(transaction, &[space], caller).await?
    } else {
        HashMap::new()
    };
    let bare_agents = if qualifies_for_caller(caller) && !relays.is_empty() {
        agent_names(transaction, &[space]).await?
    } else {
        agents.clone()
    };
    Ok(Lookups {
        people: people_names(transaction, tenant, &people).await?,
        agents,
        bare_agents,
        requests,
        proposals,
        relays,
    })
}

fn find_relay<'a>(
    relays: &'a [space_request_relay::Model],
    source: &ProvenanceSource,
) -> Option<&'a space_request_relay::Model> {
    relays.iter().find(|relay| {
        relay.knowledge_id == Some(source.knowledge_id) && relay.version == Some(source.version)
    })
}

/// The changes that made this version: the one its relay names, or else the approved ones.
fn applied_proposals<'a>(
    proposals: &'a [ProposalRequester],
    relays: &[space_request_relay::Model],
    request: Uuid,
    source: &ProvenanceSource,
) -> Vec<&'a ProposalRequester> {
    let rows = proposals
        .iter()
        .filter(|row| row.request_id == request && row.knowledge_id == source.knowledge_id);
    if let Some(id) = find_relay(relays, source).and_then(|relay| relay.proposal_id) {
        return rows.filter(|row| row.id == id).collect();
    }
    // A change is approved only onto the version it was written for; a new entry has none.
    let (changes, creations): (Vec<_>, Vec<_>) = rows
        .filter(|row| row.status == "approved")
        .filter(|row| {
            row.base_version
                .is_none_or(|base| base.checked_add(1) == Some(source.version))
        })
        .partition(|row| row.base_version.is_some());
    if changes.is_empty() {
        creations
    } else {
        changes
    }
}

/// Computes each version's authoring party and whether a second party already approved it.
pub(super) async fn version_parties(
    transaction: &DatabaseTransaction,
    sources: &[ProvenanceSource],
) -> anyhow::Result<Vec<VersionParty>> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let decided = sources.iter().filter_map(|source| {
        let request = source.request_id?;
        Some((request, (source.knowledge_id, source.version)))
    });
    let (request_ids, pairs): (Vec<_>, Vec<_>) = decided.unzip();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&request_ids)
        .await?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .requesters(&request_ids)
        .await?;
    let relays = RequestRelayRepository::builder()
        .connection(transaction)
        .build()
        .by_knowledge_pairs(&pairs)
        .await?;
    let by_request: HashMap<Uuid, &request::Model> =
        requests.iter().map(|row| (row.id, row)).collect();
    Ok(sources
        .iter()
        .map(|source| party_for_source(&by_request, &proposals, &relays, source))
        .collect())
}

fn party_for_source(
    requests: &HashMap<Uuid, &request::Model>,
    proposals: &[ProposalRequester],
    relays: &[space_request_relay::Model],
    source: &ProvenanceSource,
) -> VersionParty {
    let request = source
        .request_id
        .and_then(|id| requests.get(&id).copied())
        .filter(|_| source.takes_back.is_none());
    let Some(request) = request else {
        return VersionParty {
            authors: BTreeSet::from([source.applied_by]),
            author_agents: HashMap::new(),
            second_party: false,
        };
    };
    if request.reverses_decision.is_some() {
        return VersionParty {
            authors: BTreeSet::new(),
            author_agents: HashMap::new(),
            second_party: true,
        };
    }
    let applied = applied_proposals(proposals, relays, request.id, source);
    let mut authors = BTreeSet::new();
    let mut author_agents: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
    for row in applied {
        authors.insert(row.requested_by);
        if let Some(agent_id) = row.requester_agent_id {
            author_agents
                .entry(row.requested_by)
                .or_default()
                .insert(agent_id);
        }
    }
    VersionParty {
        second_party: !authors.contains(&source.applied_by),
        authors,
        author_agents,
    }
}
