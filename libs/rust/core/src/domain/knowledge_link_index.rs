use std::collections::{BTreeSet, HashMap, HashSet};

use lorebay_types::Reference;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::KnowledgeTarget;
use super::key::{ItemRef, KeyKind, is_key_shaped};
use super::knowledge::{readable_entries, readable_entry};
use super::knowledge_links::{LinkContext, LinkTarget, entry_candidates};
use super::space_access::{READ_ROLES, readable_space_roles};
use super::tenants::resolve_tenant;
use crate::entity::space_knowledge as entry;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, SpaceSlugRepository};
use crate::{Caller, LibraryState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NamespaceMatch {
    Current,
    Foreign,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TargetResolution {
    Broken,
    ForeignNamespace,
    OtherSpaceLive,
    SameSpace(Uuid),
}

pub(super) struct SpaceEntryIndex {
    pub by_id: HashMap<Uuid, entry::Model>,
    by_number: HashMap<i64, Uuid>,
    by_path_key: HashMap<String, Uuid>,
    left_paths: HashMap<String, Uuid>,
}

impl SpaceEntryIndex {
    pub fn from_entries(entries: &[entry::Model], left_paths: HashMap<String, Uuid>) -> Self {
        let mut index = Self {
            by_id: HashMap::with_capacity(entries.len()),
            by_number: HashMap::with_capacity(entries.len()),
            by_path_key: HashMap::with_capacity(entries.len()),
            left_paths,
        };
        for row in entries {
            index.by_id.insert(row.id, row.clone());
            index.by_number.insert(row.number, row.id);
            if let Some(key) = &row.path_key {
                index.by_path_key.insert(key.clone(), row.id);
            }
        }
        index
    }

    pub fn resolve_ref(&self, reference: &str) -> Option<Uuid> {
        if let Reference::Id(id) = Reference::parse(reference) {
            return self.by_id.contains_key(&id).then_some(id);
        }
        if is_key_shaped(KeyKind::Knowledge, reference) {
            return match ItemRef::parse(KeyKind::Knowledge, reference) {
                ItemRef::Key(number) => self.by_number.get(&number).copied(),
                ItemRef::Id(id) => match Reference::parse(id) {
                    Reference::Id(uuid) => self.by_id.contains_key(&uuid).then_some(uuid),
                    Reference::Name(_) => None,
                },
            };
        }
        let key = reference.to_lowercase();
        self.by_path_key
            .get(&key)
            .or_else(|| self.left_paths.get(&key))
            .copied()
    }
}

pub(super) struct ExternalLinkResolver {
    space_id: Uuid,
    namespaces: HashMap<String, NamespaceMatch>,
    space_ids: HashMap<String, Uuid>,
    allowed_spaces: HashSet<Uuid>,
    short_targets: HashMap<String, entry::Model>,
    other_spaces: HashMap<Uuid, SpaceEntryIndex>,
}

impl ExternalLinkResolver {
    pub async fn load(
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        context: &LinkContext,
        targets: &[&LinkTarget],
    ) -> anyhow::Result<Self> {
        let (tokens, ns_names, space_refs) = collect_external_refs(targets);
        let namespaces = resolve_namespaces(tx, context.tenant_id, &ns_names).await?;
        let space_ids = resolve_space_ids(tx, context.tenant_id, &space_refs).await?;
        let short_rows = if tokens.is_empty() {
            Vec::new()
        } else {
            let repo = KnowledgeRepository::builder().connection(tx).build();
            repo.by_link_tokens_in_tenant(context.tenant_id, &tokens)
                .await?
        };
        let mut candidates: BTreeSet<_> = space_ids.values().copied().collect();
        candidates.extend(short_rows.iter().map(|row| row.space_id));
        candidates.remove(&context.space_id);
        let allowed_spaces = allowed_space_set(tx, caller, candidates).await?;
        let short_targets =
            filter_readable_shorts((state, tx, caller), context, &allowed_spaces, short_rows)
                .await?;
        let other_spaces =
            load_other_spaces((state, tx, caller), context.tenant_id, &allowed_spaces).await?;
        Ok(Self {
            space_id: context.space_id,
            namespaces,
            space_ids,
            allowed_spaces,
            short_targets,
            other_spaces,
        })
    }

    pub fn resolve(&self, target: &LinkTarget, local: &SpaceEntryIndex) -> TargetResolution {
        match target {
            LinkTarget::Entry(raw) => entry_candidates(raw)
                .into_iter()
                .find_map(|c| local.resolve_ref(&c))
                .map_or(TargetResolution::Broken, TargetResolution::SameSpace),
            LinkTarget::Short(token) => self.resolve_short(token, Some(local)),
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => self.resolve_page((namespace, space, &rest.join("/")), Some(local)),
        }
    }

    pub fn resolve_short(&self, token: &str, local: Option<&SpaceEntryIndex>) -> TargetResolution {
        let Some(row) = self.short_targets.get(token) else {
            return TargetResolution::Broken;
        };
        if row.space_id == self.space_id {
            let live = local.is_none_or(|idx| idx.by_id.contains_key(&row.id));
            if live {
                TargetResolution::SameSpace(row.id)
            } else {
                TargetResolution::Broken
            }
        } else if self.allowed_spaces.contains(&row.space_id) {
            TargetResolution::OtherSpaceLive
        } else {
            TargetResolution::Broken
        }
    }

    pub fn resolve_page(
        &self,
        (namespace, space, path): (&str, &str, &str),
        local: Option<&SpaceEntryIndex>,
    ) -> TargetResolution {
        match self.namespaces.get(namespace).copied() {
            Some(NamespaceMatch::Foreign) => return TargetResolution::ForeignNamespace,
            Some(NamespaceMatch::Current) => {}
            Some(NamespaceMatch::Unknown) | None => return TargetResolution::Broken,
        }
        let Some(&space_id) = self.space_ids.get(space) else {
            return TargetResolution::Broken;
        };
        if space_id == self.space_id {
            return match local {
                Some(idx) => idx
                    .resolve_ref(path)
                    .map_or(TargetResolution::Broken, TargetResolution::SameSpace),
                None => TargetResolution::SameSpace(space_id),
            };
        }
        let live = self
            .allowed_spaces
            .contains(&space_id)
            .then(|| self.other_spaces.get(&space_id))
            .flatten()
            .and_then(|idx| idx.resolve_ref(path));
        if live.is_some() {
            TargetResolution::OtherSpaceLive
        } else {
            TargetResolution::Broken
        }
    }
}

fn collect_external_refs(targets: &[&LinkTarget]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut tokens, mut ns, mut spaces) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for target in targets {
        match target {
            LinkTarget::Short(token) => {
                tokens.insert(token.clone());
            }
            LinkTarget::Page {
                namespace, space, ..
            } => {
                ns.insert(namespace.clone());
                spaces.insert(space.clone());
            }
            LinkTarget::Entry(_) => {}
        }
    }
    (
        tokens.into_iter().collect(),
        ns.into_iter().collect(),
        spaces.into_iter().collect(),
    )
}

async fn resolve_namespaces(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    names: &[String],
) -> anyhow::Result<HashMap<String, NamespaceMatch>> {
    let tenant_text = tenant_id.to_string();
    let mut out = HashMap::new();
    for name in names {
        let matched = match resolve_tenant(tx, name).await {
            Ok(tenant) if tenant.id == tenant_text => NamespaceMatch::Current,
            Ok(_) => NamespaceMatch::Foreign,
            Err(_) => NamespaceMatch::Unknown,
        };
        out.insert(name.clone(), matched);
    }
    Ok(out)
}

async fn resolve_space_ids(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    refs: &[String],
) -> anyhow::Result<HashMap<String, Uuid>> {
    let (mut ids, mut slugs) = (HashMap::new(), Vec::new());
    for r in refs {
        match Reference::parse(r) {
            Reference::Id(id) => {
                ids.insert(r.clone(), id);
            }
            Reference::Name(_) => slugs.push(r.clone()),
        }
    }
    if !slugs.is_empty() {
        let repo = SpaceSlugRepository::builder().connection(tx).build();
        for row in repo.by_slugs(&tenant_id.to_string(), &slugs).await? {
            ids.insert(row.slug, row.space_id);
        }
    }
    Ok(ids)
}

async fn allowed_space_set(
    tx: &DatabaseTransaction,
    caller: &Caller,
    candidates: BTreeSet<Uuid>,
) -> anyhow::Result<HashSet<Uuid>> {
    if candidates.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: Vec<_> = candidates.into_iter().collect();
    let roles = readable_space_roles(tx, caller, &ids).await?;
    Ok(roles
        .into_iter()
        .filter(|(_, role)| READ_ROLES.contains(role))
        .map(|(id, _)| id)
        .collect())
}

async fn filter_readable_shorts(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    allowed_spaces: &HashSet<Uuid>,
    rows: Vec<entry::Model>,
) -> anyhow::Result<HashMap<String, entry::Model>> {
    let live: Vec<_> = rows
        .into_iter()
        .filter(|r| r.latest_version.is_some() && r.deleted_at.is_none())
        .filter(|r| r.space_id == context.space_id || allowed_spaces.contains(&r.space_id))
        .collect();
    if live.is_empty() {
        return Ok(HashMap::new());
    }
    let readable = readable_entries(state, tx, Some(caller), live).await?;
    Ok(readable
        .into_iter()
        .map(|r| (r.link_token.clone(), r))
        .collect())
}

pub(super) async fn load_left_paths(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, HashMap<String, Uuid>>> {
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let mut occupied: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for (sid, key) in repo
        .occupied_path_keys_in_spaces(tenant_id, space_ids)
        .await?
    {
        occupied.entry(sid).or_default().insert(key);
    }
    let vrepo = KnowledgeVersionRepository::builder().connection(tx).build();
    let mut grouped: HashMap<Uuid, HashMap<String, Uuid>> = HashMap::new();
    for (sid, key, kid) in vrepo.left_paths_in_spaces(tenant_id, space_ids).await? {
        if !occupied.get(&sid).is_some_and(|keys| keys.contains(&key)) {
            grouped.entry(sid).or_default().entry(key).or_insert(kid);
        }
    }
    Ok(grouped)
}

async fn load_other_spaces(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    tenant_id: Uuid,
    allowed_spaces: &HashSet<Uuid>,
) -> anyhow::Result<HashMap<Uuid, SpaceEntryIndex>> {
    if allowed_spaces.is_empty() {
        return Ok(HashMap::new());
    }
    let space_ids: Vec<_> = allowed_spaces.iter().copied().collect();
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let rows = repo.live_in_spaces(tenant_id, &space_ids).await?;
    let readable = readable_entries(state, tx, Some(caller), rows).await?;
    let mut left_by_space = load_left_paths(tx, tenant_id, &space_ids).await?;
    let mut grouped: HashMap<Uuid, Vec<entry::Model>> = HashMap::new();
    for row in readable {
        grouped.entry(row.space_id).or_default().push(row);
    }
    Ok(grouped
        .into_iter()
        .map(|(sid, rows)| {
            let live_ids: HashSet<_> = rows.iter().map(|r| r.id).collect();
            let left = left_by_space
                .remove(&sid)
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, id)| live_ids.contains(id))
                .collect();
            (sid, SpaceEntryIndex::from_entries(&rows, left))
        })
        .collect())
}

pub(super) async fn lookup_readable_ref(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    reference: &str,
) -> anyhow::Result<Option<Uuid>> {
    let Ok(target) = KnowledgeTarget::from_reference(reference.to_owned()) else {
        return Ok(None);
    };
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let Some(row) = readable_entry(
        &repo,
        &context.tenant_id.to_string(),
        &context.space_id.to_string(),
        &target,
        caller,
    )
    .await?
    .filter(|row| row.latest_version.is_some() && row.deleted_at.is_none()) else {
        return Ok(None);
    };
    let readable = readable_entries(state, tx, Some(caller), vec![row]).await?;
    Ok(readable.into_iter().next().map(|row| row.id))
}
