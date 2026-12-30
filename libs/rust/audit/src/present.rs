use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::SecondsFormat;
use lorebay_auth::{
    AuthState, OPERATOR_ACT_METADATA_KEY, OperatorActActor, audit_agent_names,
    operator_act_actors_in,
};
use lorebay_core::{
    ActorKind, AuditContext, AuditNames, AuditNamesRequest, KnowledgeProposalVendor,
    TARGET_PUBLIC_ID, read_audit_names,
};
use lorebay_http::ApiTime;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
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

/// An agent in the audit log.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditAgent {
    pub id: String,
    #[schema(required = true)]
    pub name: Option<String>,
    /// The agent's tool, in the JSON log alone and only where `name` shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub vendor: Option<KnowledgeProposalVendor>,
}

/// A person in the audit log; `former` is present only once they have left or been removed.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuditPerson {
    pub id: String,
    #[schema(required = true)]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub former: Option<bool>,
}

/// Who performed the audited action.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AuditActor {
    Agent {
        agent: AuditAgent,
        sponsor: AuditPerson,
    },
    Lorebay,
    Operator {
        name: String,
        reason: String,
    },
    Person {
        person: AuditPerson,
    },
    Token {
        person: AuditPerson,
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
    /// Present only for a `person` target who has left or been removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub former: Option<bool>,
    #[schema(required = true)]
    pub short_link: Option<String>,
    /// Present only for an `agent` target, as on an agent actor.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub vendor: Option<KnowledgeProposalVendor>,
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
    context: &AuditContext,
    entries: &[AuditEntry],
) -> Result<Vec<AuditEventItem>, DbErr> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let ids = LookupIds::collect(entries);
    let tenant_id = context.tenant_id;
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
        agent_ids: &ids.agents,
        token_ids: &ids.tokens,
        extra_targets: &ids.extra_targets,
    };
    let mut core_names = read_audit_names(connection, &request).await?;
    if let Some(name) = core_names.tenants.get_mut(&tenant_id) {
        name.clone_from(&context.tenant_name);
    }
    let agent_names = if core_names.erased.contains(&tenant_id) {
        HashMap::new()
    } else {
        audit_agent_names(connection, tenant_id, &ids.agents).await?
    };
    let operator_acts = operator_act_actors_in(connection, &ids.operator_acts).await?;
    let link_base = context
        .short_links_released
        .then_some(context.web_base.as_str());
    Ok(entries
        .iter()
        .map(|entry| present_item(entry, &core_names, &agent_names, &operator_acts, link_base))
        .collect())
}

/// Adds each named agent's tool to `items`, which answer `entries` in order, from one read.
pub(crate) async fn add_agent_marks(
    auth: &AuthState,
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    entries: &[AuditEntry],
    items: &mut [AuditEventItem],
) -> anyhow::Result<()> {
    let mut slots = Vec::new();
    for (entry, item) in entries.iter().zip(items) {
        if let (Some(id), AuditActor::Agent { agent, .. }) = (entry.actor_agent_id, &mut item.actor)
            && agent.name.is_some()
        {
            slots.push((id, &mut agent.vendor));
        }
        if let (Some(id), Some(target)) = (entry.target_id, &mut item.target)
            && target.kind == "agent"
            && target.name.is_some()
        {
            slots.push((id, &mut target.vendor));
        }
    }
    let ids: BTreeSet<Uuid> = slots.iter().map(|(id, _)| *id).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let now = auth.clock.now().into();
    let marks = auth
        .library
        .agent_vendor_marks(tx, tenant_id, &ids, now)
        .await?;
    for (id, vendor) in slots {
        *vendor = marks.get(&id).map(Into::into);
    }
    Ok(())
}

pub(crate) fn item_occurred_at_string(item: &AuditEventItem) -> String {
    item.occurred_at
        .0
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Default)]
struct LookupIds<'a> {
    events: Vec<Uuid>,
    people: Vec<Uuid>,
    agents: Vec<Uuid>,
    tokens: Vec<Uuid>,
    spaces: Vec<Uuid>,
    tasks: Vec<Uuid>,
    knowledge: Vec<Uuid>,
    files: Vec<Uuid>,
    requests: Vec<Uuid>,
    tenants: Vec<Uuid>,
    operator_acts: Vec<Uuid>,
    extra_targets: Vec<(&'a str, Uuid)>,
}

struct LookupSets<'a> {
    events: BTreeSet<Uuid>,
    people: BTreeSet<Uuid>,
    agents: BTreeSet<Uuid>,
    tokens: BTreeSet<Uuid>,
    spaces: BTreeSet<Uuid>,
    tasks: BTreeSet<Uuid>,
    knowledge: BTreeSet<Uuid>,
    files: BTreeSet<Uuid>,
    requests: BTreeSet<Uuid>,
    tenants: BTreeSet<Uuid>,
    operator_acts: BTreeSet<Uuid>,
    extra_targets: BTreeSet<(&'a str, Uuid)>,
}

impl<'a> LookupSets<'a> {
    fn push_target(&mut self, kind: &'a str, id: Uuid) {
        let bucket = match kind {
            "person" => &mut self.people,
            "agent" => &mut self.agents,
            "space" => &mut self.spaces,
            "task" => &mut self.tasks,
            "knowledge" => &mut self.knowledge,
            "file" => &mut self.files,
            "request" => &mut self.requests,
            "tenant" => &mut self.tenants,
            other => {
                self.extra_targets.insert((other, id));
                return;
            }
        };
        bucket.insert(id);
    }
}

impl<'a> LookupIds<'a> {
    fn collect(entries: &'a [AuditEntry]) -> Self {
        let mut sets = LookupSets {
            events: BTreeSet::new(),
            people: BTreeSet::new(),
            agents: BTreeSet::new(),
            tokens: BTreeSet::new(),
            spaces: BTreeSet::new(),
            tasks: BTreeSet::new(),
            knowledge: BTreeSet::new(),
            files: BTreeSet::new(),
            requests: BTreeSet::new(),
            tenants: BTreeSet::new(),
            operator_acts: BTreeSet::new(),
            extra_targets: BTreeSet::new(),
        };
        for entry in entries {
            sets.events.insert(entry.event_id);
            sets.people.extend(entry.actor_person_id);
            sets.agents.extend(entry.actor_agent_id);
            sets.tokens.extend(entry.actor_token_id);
            sets.spaces.extend(entry.space_id);
            if entry.actor_kind.is_none()
                && let Some(id) = operator_act_id(entry)
            {
                sets.operator_acts.insert(id);
            }
            if let (Some(kind), Some(id)) = (entry.target_kind.as_deref(), entry.target_id) {
                sets.push_target(kind, id);
            }
        }
        Self {
            events: sets.events.into_iter().collect(),
            people: sets.people.into_iter().collect(),
            agents: sets.agents.into_iter().collect(),
            tokens: sets.tokens.into_iter().collect(),
            spaces: sets.spaces.into_iter().collect(),
            tasks: sets.tasks.into_iter().collect(),
            knowledge: sets.knowledge.into_iter().collect(),
            files: sets.files.into_iter().collect(),
            requests: sets.requests.into_iter().collect(),
            tenants: sets.tenants.into_iter().collect(),
            operator_acts: sets.operator_acts.into_iter().collect(),
            extra_targets: sets.extra_targets.into_iter().collect(),
        }
    }
}

fn is_space_erased(entry: &AuditEntry, core_names: &AuditNames) -> bool {
    entry
        .space_id
        .is_some_and(|space_id| core_names.erased.contains(&space_id))
}

fn operator_act_id(entry: &AuditEntry) -> Option<Uuid> {
    entry
        .codes
        .get(OPERATOR_ACT_METADATA_KEY)
        .and_then(|raw| Uuid::parse_str(raw).ok())
}

fn present_item(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    operator_acts: &HashMap<Uuid, OperatorActActor>,
    link_base: Option<&str>,
) -> AuditEventItem {
    let facts = core_names.facts.get(&entry.event_id);
    AuditEventItem {
        event_id: entry.event_id.to_string(),
        occurred_at: ApiTime(entry.occurred_at),
        kind: entry.kind.clone(),
        actor: present_actor(entry, core_names, agent_names, operator_acts, facts),
        target: present_target(entry, core_names, agent_names, facts, link_base),
        space: present_space(entry, core_names, facts),
    }
}

fn present_actor(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    operator_acts: &HashMap<Uuid, OperatorActActor>,
    facts: Option<&BTreeMap<Uuid, String>>,
) -> AuditActor {
    let space_erased = is_space_erased(entry, core_names);
    match entry.actor_kind {
        Some(ActorKind::Person) => match (entry.actor_person_id, entry.actor_token_id) {
            (Some(person_id), Some(token_id)) => AuditActor::Token {
                person: named_person(person_id, core_names, facts),
                token: AuditNamedId {
                    id: token_id.to_string(),
                    name: (!core_names.erased.contains(&token_id))
                        .then(|| fact_name(facts, token_id))
                        .flatten(),
                },
            },
            (Some(person_id), None) => AuditActor::Person {
                person: named_person(person_id, core_names, facts),
            },
            _ => AuditActor::Lorebay,
        },
        Some(ActorKind::Agent) => match (entry.actor_agent_id, entry.actor_person_id) {
            (Some(agent_id), Some(person_id)) => AuditActor::Agent {
                agent: named_agent(agent_id, core_names, agent_names, facts, space_erased),
                sponsor: named_person(person_id, core_names, facts),
            },
            _ => AuditActor::Lorebay,
        },
        None => operator_act_id(entry)
            .and_then(|id| operator_acts.get(&id))
            .map_or(AuditActor::Lorebay, |act| AuditActor::Operator {
                name: act.name.clone(),
                reason: act.reason.clone(),
            }),
    }
}

fn present_target(
    entry: &AuditEntry,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    facts: Option<&BTreeMap<Uuid, String>>,
    link_base: Option<&str>,
) -> Option<AuditTarget> {
    let (Some(kind), Some(id)) = (&entry.target_kind, entry.target_id) else {
        return None;
    };
    let space_erased = is_space_erased(entry, core_names);
    let live = core_names.targets.get(&id);
    let public_id = live
        .and_then(|target| target.public_id.clone())
        .or_else(|| {
            (kind == "task")
                .then(|| entry.codes.get(TARGET_PUBLIC_ID).cloned())
                .flatten()
        })
        .unwrap_or_else(|| id.to_string());
    let key = entry
        .target_key
        .clone()
        .or_else(|| live.and_then(|target| target.key.clone()));
    let erased = core_names.erased.contains(&id)
        || (space_erased && !matches!(kind.as_str(), "person" | "tenant"));
    let name = if erased {
        None
    } else {
        match kind.as_str() {
            "person" => named_person(id, core_names, facts).name,
            "agent" => named_agent(id, core_names, agent_names, facts, space_erased).name,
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
        }
    };
    let short_link = entry
        .target_token
        .as_deref()
        .or_else(|| live.and_then(|target| target.token.as_deref()))
        .zip(link_base.filter(|_| !erased))
        .and_then(|(token, web_base)| target_short_link(web_base, kind, token));
    Some(AuditTarget {
        kind: kind.clone(),
        id: public_id,
        key,
        name,
        former: (kind == "person")
            .then(|| former_mark(id, core_names))
            .flatten(),
        short_link,
        vendor: None,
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
    let (slug, name) = if is_space_erased(entry, core_names) {
        (None, None)
    } else {
        match core_names.spaces.get(&space_id) {
            Some((slug, name)) => (Some(slug.clone()), Some(name.clone())),
            None => (None, fact_name(facts, space_id)),
        }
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
) -> AuditPerson {
    AuditPerson {
        id: id.to_string(),
        name: (!core_names.erased.contains(&id))
            .then(|| {
                core_names
                    .people
                    .get(&id)
                    .cloned()
                    .or_else(|| fact_name(facts, id))
            })
            .flatten(),
        former: former_mark(id, core_names),
    }
}

fn former_mark(id: Uuid, core_names: &AuditNames) -> Option<bool> {
    core_names.former.contains(&id).then_some(true)
}

fn named_agent(
    id: Uuid,
    core_names: &AuditNames,
    agent_names: &HashMap<Uuid, String>,
    facts: Option<&BTreeMap<Uuid, String>>,
    space_erased: bool,
) -> AuditAgent {
    AuditAgent {
        id: id.to_string(),
        name: (!space_erased && !core_names.erased.contains(&id))
            .then(|| {
                agent_names
                    .get(&id)
                    .cloned()
                    .or_else(|| fact_name(facts, id))
            })
            .flatten(),
        vendor: None,
    }
}

fn fact_name(facts: Option<&BTreeMap<Uuid, String>>, id: Uuid) -> Option<String> {
    facts.and_then(|names| names.get(&id)).cloned()
}
