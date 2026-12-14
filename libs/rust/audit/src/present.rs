use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::SecondsFormat;
use lorebay_auth::audit_agent_names;
use lorebay_core::{ActorKind, AuditNames, AuditNamesRequest, read_audit_names};
use lorebay_http::ApiTime;
use sea_orm::{ConnectionTrait, DbErr};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AuditEntry;

/// Paginated JSON response for `GET /v1/namespaces/{namespace}/audit-events`.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditEventsPage {
    pub items: Vec<AuditEventItem>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub hidden: Option<HiddenAuditEvents>,
}

/// Counts of matching events in spaces the caller is not an active member of.
#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HiddenAuditEvents {
    pub events: u64,
    pub private_spaces: u64,
}

/// One visible audit event with resolved actor, target, and space details.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditEventItem {
    pub event_id: String,
    pub occurred_at: ApiTime,
    pub kind: String,
    pub actor: AuditActor,
    #[schema(required = true)]
    pub target: Option<AuditTarget>,
    #[schema(required = true)]
    pub space: Option<AuditSpace>,
}

/// Resolved identity carrying an ID and optional display name.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditNamedId {
    pub id: String,
    #[schema(required = true)]
    pub name: Option<String>,
}

/// Who performed the audited action.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AuditActor {
    Agent {
        agent: AuditNamedId,
        sponsor: AuditNamedId,
    },
    Lorebay,
    Person {
        person: AuditNamedId,
    },
    Token {
        person: AuditNamedId,
        token: AuditNamedId,
    },
}

/// Primary object referenced by an audit event.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditTarget {
    pub kind: String,
    pub id: String,
    #[schema(required = true)]
    pub key: Option<String>,
    #[schema(required = true)]
    pub name: Option<String>,
    #[schema(required = true)]
    pub short_link: Option<String>,
}

/// Space associated with an audit event.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditSpace {
    pub id: String,
    #[schema(required = true)]
    pub slug: Option<String>,
    #[schema(required = true)]
    pub name: Option<String>,
}

/// Batch-hydrates actors, targets, and spaces for one page or CSV chunk of entries.
pub(crate) async fn hydrate_audit_items(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    web_base: &str,
    entries: &[AuditEntry],
) -> Result<Vec<AuditEventItem>, DbErr> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let ids = LookupIds::collect(entries);
    let request = AuditNamesRequest {
        tenant_id,
        event_ids: &ids.events,
        person_ids: &ids.people,
        space_ids: &ids.spaces,
        task_ids: &ids.tasks,
        knowledge_ids: &ids.knowledge,
        file_ids: &ids.files,
        request_ids: &ids.requests,
        tenant_ids: &ids.tenants,
    };
    let core_names = read_audit_names(connection, &request).await?;
    let agent_names = audit_agent_names(connection, tenant_id, &ids.agents).await?;
    Ok(entries
        .iter()
        .map(|entry| present_item(entry, &core_names, &agent_names, web_base))
        .collect())
}

pub(crate) fn item_occurred_at_string(item: &AuditEventItem) -> String {
    item.occurred_at
        .0
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Default)]
struct LookupIds {
    events: Vec<Uuid>,
    people: Vec<Uuid>,
    agents: Vec<Uuid>,
    spaces: Vec<Uuid>,
    tasks: Vec<Uuid>,
    knowledge: Vec<Uuid>,
    files: Vec<Uuid>,
    requests: Vec<Uuid>,
    tenants: Vec<Uuid>,
}

impl LookupIds {
    fn collect(entries: &[AuditEntry]) -> Self {
        let mut events = BTreeSet::new();
        let mut people = BTreeSet::new();
        let mut agents = BTreeSet::new();
        let mut spaces = BTreeSet::new();
        let mut tasks = BTreeSet::new();
        let mut knowledge = BTreeSet::new();
        let mut files = BTreeSet::new();
        let mut requests = BTreeSet::new();
        let mut tenants = BTreeSet::new();
        for entry in entries {
            events.insert(entry.event_id);
            people.extend(entry.actor_person_id);
            agents.extend(entry.actor_agent_id);
            spaces.extend(entry.space_id);
            if let (Some(kind), Some(id)) = (entry.target_kind.as_deref(), entry.target_id) {
                match kind {
                    "person" => {
                        people.insert(id);
                    }
                    "agent" => {
                        agents.insert(id);
                    }
                    "space" => {
                        spaces.insert(id);
                    }
                    "task" => {
                        tasks.insert(id);
                    }
                    "knowledge" => {
                        knowledge.insert(id);
                    }
                    "file" => {
                        files.insert(id);
                    }
                    "request" => {
                        requests.insert(id);
                    }
                    "tenant" => {
                        tenants.insert(id);
                    }
                    _ => {}
                }
            }
        }
        Self {
            events: events.into_iter().collect(),
            people: people.into_iter().collect(),
            agents: agents.into_iter().collect(),
            spaces: spaces.into_iter().collect(),
            tasks: tasks.into_iter().collect(),
            knowledge: knowledge.into_iter().collect(),
            files: files.into_iter().collect(),
            requests: requests.into_iter().collect(),
            tenants: tenants.into_iter().collect(),
        }
    }
}

fn present_item(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    web_base: &str,
) -> AuditEventItem {
    let facts = core_names.facts.get(&entry.event_id);
    AuditEventItem {
        event_id: entry.event_id.to_string(),
        occurred_at: ApiTime(entry.occurred_at),
        kind: entry.kind.clone(),
        actor: present_actor(entry, core_names, agent_names, facts),
        target: present_target(entry, core_names, agent_names, facts, web_base),
        space: present_space(entry, core_names, facts),
    }
}

fn present_actor(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    facts: Option<&BTreeMap<Uuid, String>>,
) -> AuditActor {
    match entry.actor_kind {
        Some(ActorKind::Person) => match (entry.actor_person_id, entry.actor_token_id) {
            (Some(person_id), Some(token_id)) => AuditActor::Token {
                person: named_person(person_id, core_names, facts),
                token: AuditNamedId {
                    id: token_id.to_string(),
                    name: fact_name(facts, token_id),
                },
            },
            (Some(person_id), None) => AuditActor::Person {
                person: named_person(person_id, core_names, facts),
            },
            _ => AuditActor::Lorebay,
        },
        Some(ActorKind::Agent) => match (entry.actor_agent_id, entry.actor_person_id) {
            (Some(agent_id), Some(person_id)) => AuditActor::Agent {
                agent: named_agent(agent_id, agent_names, facts),
                sponsor: named_person(person_id, core_names, facts),
            },
            _ => AuditActor::Lorebay,
        },
        None => AuditActor::Lorebay,
    }
}

fn present_target(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    facts: Option<&BTreeMap<Uuid, String>>,
    web_base: &str,
) -> Option<AuditTarget> {
    let (Some(kind), Some(id)) = (&entry.target_kind, entry.target_id) else {
        return None;
    };
    let live = core_names.targets.get(&id);
    let public_id = live
        .and_then(|target| target.public_id.clone())
        .unwrap_or_else(|| id.to_string());
    let key = entry
        .target_key
        .clone()
        .or_else(|| live.and_then(|target| target.key.clone()));
    let name = match kind.as_str() {
        "person" => named_person(id, core_names, facts).name,
        "agent" => named_agent(id, agent_names, facts).name,
        "space" => core_names
            .spaces
            .get(&id)
            .map(|(_, name)| name.clone())
            .or_else(|| fact_name(facts, id)),
        "tenant" => core_names
            .tenants
            .get(&id)
            .cloned()
            .or_else(|| fact_name(facts, id)),
        _ => live
            .and_then(|target| target.name.clone())
            .or_else(|| fact_name(facts, id)),
    };
    let short_link = entry
        .target_token
        .as_deref()
        .and_then(|token| target_short_link(web_base, kind, token));
    Some(AuditTarget {
        kind: kind.clone(),
        id: public_id,
        key,
        name,
        short_link,
    })
}

fn target_short_link(web_base: &str, kind: &str, token: &str) -> Option<String> {
    let prefix = match kind {
        "consent" => "c",
        "file" => "f",
        "goal" => "g",
        "knowledge" => "k",
        "suggestion" => "n",
        "request" => "r",
        "space" => "s",
        "task" => "t",
        "step_up" => "u",
        _ => return None,
    };
    Some(format!(
        "{}/{prefix}/{token}",
        web_base.trim_end_matches('/')
    ))
}

fn present_space(
    entry: &AuditEntry,
    core_names: &AuditNames,
    facts: Option<&BTreeMap<Uuid, String>>,
) -> Option<AuditSpace> {
    let space_id = entry.space_id?;
    let (slug, name) = match core_names.spaces.get(&space_id) {
        Some((slug, name)) => (Some(slug.clone()), Some(name.clone())),
        None => (None, fact_name(facts, space_id)),
    };
    Some(AuditSpace {
        id: space_id.to_string(),
        slug,
        name,
    })
}

fn named_person(
    id: Uuid,
    core_names: &AuditNames,
    facts: Option<&BTreeMap<Uuid, String>>,
) -> AuditNamedId {
    AuditNamedId {
        id: id.to_string(),
        name: core_names
            .people
            .get(&id)
            .cloned()
            .or_else(|| fact_name(facts, id)),
    }
}

fn named_agent(
    id: Uuid,
    agent_names: &HashMap<Uuid, String>,
    facts: Option<&BTreeMap<Uuid, String>>,
) -> AuditNamedId {
    AuditNamedId {
        id: id.to_string(),
        name: agent_names
            .get(&id)
            .cloned()
            .or_else(|| fact_name(facts, id)),
    }
}

fn fact_name(facts: Option<&BTreeMap<Uuid, String>>, id: Uuid) -> Option<String> {
    facts.and_then(|names| names.get(&id)).cloned()
}
