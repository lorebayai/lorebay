use std::collections::{BTreeSet, HashMap, HashSet};

use lorebay_types::Reference;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind, is_key_shaped};
use super::knowledge::readable_entries;
use super::knowledge_links::{LinkContext, LinkTarget, entry_candidates};
use super::space_access::{READ_ROLES, readable_space_roles};
use super::tenants::{tenants_by_id, tenants_by_slug};
use crate::entity::space_knowledge as entry;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, SpaceSlugRepository};
use crate::{Caller, LibraryState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RefMatch {
    Found(Uuid),
    Missing,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TargetResolution {
    Broken,
    Ignored,
    SameSpace(Uuid),
}

pub(super) struct SpaceEntryIndex {
    pub by_id: HashMap<Uuid, entry::Model>,
    by_number: HashMap<i64, Uuid>,
    by_path_key: HashMap<String, Uuid>,
    left_paths: HashMap<String, Option<Uuid>>,
}

impl SpaceEntryIndex {
    pub fn from_entries(
        entries: &[entry::Model],
        left_paths: HashMap<String, Option<Uuid>>,
    ) -> Self {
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

    pub fn resolve_ref(&self, reference: &str) -> RefMatch {
        if let Reference::Id(id) = Reference::parse(reference) {
            return if self.by_id.contains_key(&id) {
                RefMatch::Found(id)
            } else {
                RefMatch::Missing
            };
        }
        if is_key_shaped(KeyKind::Knowledge, reference) {
            return match ItemRef::parse(KeyKind::Knowledge, reference) {
                ItemRef::Key(number) => self
                    .by_number
                    .get(&number)
                    .copied()
                    .map_or(RefMatch::Missing, RefMatch::Found),
                ItemRef::Id(id) => match Reference::parse(id) {
                    Reference::Id(uuid) if self.by_id.contains_key(&uuid) => RefMatch::Found(uuid),
                    _ => RefMatch::Missing,
                },
            };
        }
        let key = reference.to_lowercase();
        if let Some(&id) = self.by_path_key.get(&key) {
            return RefMatch::Found(id);
        }
        match self.left_paths.get(&key) {
            Some(Some(id)) => RefMatch::Found(*id),
            Some(None) => RefMatch::Unavailable,
            None => RefMatch::Missing,
        }
    }
}

pub(super) struct ExternalLinkResolver {
    allowed_spaces: HashSet<Uuid>,
    current_namespaces: HashSet<String>,
    short_targets: HashMap<String, entry::Model>,
    space_id: Uuid,
    space_ids: HashMap<String, Uuid>,
    tenant_id: Uuid,
}

impl ExternalLinkResolver {
    pub async fn load(
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        context: &LinkContext,
        targets: &[&LinkTarget],
    ) -> anyhow::Result<Self> {
        let (tokens, ns_names, space_refs) = collect_external_refs(targets);
        let current_namespaces = current_namespaces(tx, context.tenant_id, &ns_names).await?;
        let space_ids = resolve_space_ids(tx, context.tenant_id, &space_refs).await?;
        let short_rows = if tokens.is_empty() {
            Vec::new()
        } else {
            let repo = KnowledgeRepository::builder().connection(tx).build();
            repo.by_link_tokens(&tokens).await?
        };
        let mut candidates: BTreeSet<_> = short_rows
            .iter()
            .filter(|row| row.tenant_id == context.tenant_id)
            .map(|row| row.space_id)
            .collect();
        candidates.remove(&context.space_id);
        let allowed_spaces = allowed_space_set(tx, caller, candidates).await?;
        let short_targets =
            filter_readable_shorts((state, tx, caller), context, &allowed_spaces, short_rows)
                .await?;
        Ok(Self {
            allowed_spaces,
            current_namespaces,
            short_targets,
            space_id: context.space_id,
            space_ids,
            tenant_id: context.tenant_id,
        })
    }

    pub fn resolve(&self, target: &LinkTarget, local: &SpaceEntryIndex) -> TargetResolution {
        match target {
            LinkTarget::Entry(raw) => {
                for candidate in entry_candidates(raw) {
                    match local.resolve_ref(&candidate) {
                        RefMatch::Found(id) => return TargetResolution::SameSpace(id),
                        RefMatch::Unavailable => return TargetResolution::Broken,
                        RefMatch::Missing => {}
                    }
                }
                TargetResolution::Broken
            }
            LinkTarget::Short(token) => self.resolve_short(token, Some(local)),
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => self.resolve_page((namespace, space, &rest.join("/")), local),
        }
    }

    pub fn resolve_short(&self, token: &str, local: Option<&SpaceEntryIndex>) -> TargetResolution {
        let Some(row) = self.short_targets.get(token) else {
            return TargetResolution::Broken;
        };
        if row.tenant_id != self.tenant_id {
            return TargetResolution::Ignored;
        }
        if row.space_id == self.space_id {
            let live = local.is_none_or(|idx| idx.by_id.contains_key(&row.id));
            if live {
                TargetResolution::SameSpace(row.id)
            } else {
                TargetResolution::Broken
            }
        } else if self.allowed_spaces.contains(&row.space_id) {
            TargetResolution::Ignored
        } else {
            TargetResolution::Broken
        }
    }

    fn resolve_page(
        &self,
        (namespace, space, path): (&str, &str, &str),
        local: &SpaceEntryIndex,
    ) -> TargetResolution {
        if !self.current_namespaces.contains(namespace)
            || self.space_ids.get(space) != Some(&self.space_id)
        {
            return TargetResolution::Ignored;
        }
        match local.resolve_ref(path) {
            RefMatch::Found(id) => TargetResolution::SameSpace(id),
            RefMatch::Missing | RefMatch::Unavailable => TargetResolution::Ignored,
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

async fn current_namespaces(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    names: &[String],
) -> anyhow::Result<HashSet<String>> {
    let (mut ids, mut slugs) = (Vec::new(), Vec::new());
    for name in names {
        if name.contains('\0') {
            continue;
        }
        match Reference::parse(name) {
            Reference::Id(_) => ids.push(name.clone()),
            Reference::Name(_) => slugs.push(name.clone()),
        }
    }
    let tenant_text = tenant_id.to_string();
    let mut current = HashSet::new();
    if !ids.is_empty() {
        for (name, tenant) in tenants_by_id(tx, &ids).await? {
            if tenant.id == tenant_text {
                current.insert(name);
            }
        }
    }
    if !slugs.is_empty() {
        for (name, tenant) in tenants_by_slug(tx, &slugs).await? {
            if tenant.id == tenant_text {
                current.insert(name);
            }
        }
    }
    Ok(current)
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
    let (mut out, mut live) = (HashMap::new(), Vec::new());
    for row in rows {
        if row.tenant_id != context.tenant_id {
            out.insert(row.link_token.clone(), row);
        } else if row.latest_version.is_some()
            && row.deleted_at.is_none()
            && (row.space_id == context.space_id || allowed_spaces.contains(&row.space_id))
        {
            live.push(row);
        }
    }
    if !live.is_empty() {
        for row in readable_entries(state, tx, Some(caller), live).await? {
            out.insert(row.link_token.clone(), row);
        }
    }
    Ok(out)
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
