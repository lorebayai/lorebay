use std::collections::{BTreeSet, HashMap, HashSet};

use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Parser, Tag};
use sea_orm::DatabaseTransaction;
use url::Url;
use uuid::Uuid;

use lorebay_types::{ParsedAddress, ParsedLink, parse_link_on_server};

use super::KnowledgeTarget;
use super::key::{ItemRef, KeyKind, is_key_shaped};
use super::knowledge::readable_entries;
use super::space_access::{READ_ROLES, readable_space_roles};
use super::tenants::resolve_tenant;
use crate::entity::space_knowledge as entry;
use crate::repository::{KnowledgeRepository, SpaceSlugRepository};
use crate::{Caller, LibraryState};

/// A link destination extracted from an entry body that refers to a Knowledge entry.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum LinkTarget {
    Entry(String),
    Short(String),
    Page {
        namespace: String,
        space: String,
        rest: Vec<String>,
    },
}

/// The resolved link counts for one readable live entry.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EntryLinkStats {
    pub broken: u64,
    pub inbound: u64,
}

/// Loaded index of readable live entries inside one space for local link matching.
pub(super) struct SpaceEntryIndex {
    pub by_id: HashMap<Uuid, entry::Model>,
    by_number: HashMap<i64, Uuid>,
    by_path_key: HashMap<String, Uuid>,
}

impl SpaceEntryIndex {
    pub fn from_entries(entries: &[entry::Model]) -> Self {
        let mut by_id = HashMap::with_capacity(entries.len());
        let mut by_number = HashMap::with_capacity(entries.len());
        let mut by_path_key = HashMap::with_capacity(entries.len());
        for row in entries {
            by_id.insert(row.id, row.clone());
            by_number.insert(row.number, row.id);
            if let Some(path_key) = &row.path_key {
                by_path_key.insert(path_key.clone(), row.id);
            }
        }
        Self {
            by_id,
            by_number,
            by_path_key,
        }
    }

    pub fn resolve_ref(&self, reference: &str) -> Option<Uuid> {
        if let Ok(id) = Uuid::parse_str(reference) {
            // UUID misses are final and never fall back to a path match.
            return self.by_id.contains_key(&id).then_some(id);
        }
        if is_key_shaped(KeyKind::Knowledge, reference) {
            return match ItemRef::parse(KeyKind::Knowledge, reference) {
                ItemRef::Key(number) => self.by_number.get(&number).copied(),
                ItemRef::Id(id) => Uuid::parse_str(id)
                    .ok()
                    .filter(|uuid| self.by_id.contains_key(uuid)),
            };
        }
        self.by_path_key.get(&reference.to_lowercase()).copied()
    }
}

/// Context identifying the current namespace and server base URL for link parsing.
#[derive(Clone, Debug)]
pub(super) struct LinkContext {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub web_base: Option<Url>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TargetResolution {
    SameSpace(Uuid),
    OtherSpaceLive(Uuid),
    Broken,
}

/// Extracts recognized Knowledge link destinations from a Markdown body.
pub(super) fn extract_links(body: &str, web_base: Option<&Url>) -> Vec<LinkTarget> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |target: LinkTarget| {
        if seen.insert(target.clone()) {
            found.push(target);
        }
    };
    let parser = Parser::new(body);
    for event in parser {
        if let Event::Start(Tag::Link { dest_url, .. }) = event
            && let Some(target) = classify_destination(&dest_url, web_base)
        {
            push(target);
        }
    }
    extract_bare_urls(body, web_base, &mut push);
    found
}

fn classify_destination(dest: &str, web_base: Option<&Url>) -> Option<LinkTarget> {
    if let Some(rest) = dest.strip_prefix("entry:") {
        return Some(LinkTarget::Entry(rest.to_owned()));
    }
    let base = web_base?;
    classify_url(dest, base)
}

fn classify_url(raw: &str, web_base: &Url) -> Option<LinkTarget> {
    let parsed = Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let without_fragment = strip_fragment(raw);
    let url = Url::parse(without_fragment).ok()?;
    let link = parse_link_on_server(without_fragment, &url, web_base)?;
    match link {
        ParsedLink::Short(short) if short.kind == "k" => Some(LinkTarget::Short(short.token)),
        ParsedLink::Address(address) => address_target(address),
        _ => None,
    }
}

fn address_target(address: ParsedAddress) -> Option<LinkTarget> {
    if address.query.iter().any(|(key, _)| key == "view") {
        return None;
    }
    let [namespace, space, section, rest @ ..] = address.segments.as_slice() else {
        return None;
    };
    if section != "knowledge" || rest.is_empty() {
        return None;
    }
    Some(LinkTarget::Page {
        namespace: namespace.clone(),
        space: space.clone(),
        rest: rest.to_vec(),
    })
}

fn strip_fragment(raw: &str) -> &str {
    raw.split('#').next().unwrap_or(raw)
}

fn extract_bare_urls(body: &str, web_base: Option<&Url>, push: &mut impl FnMut(LinkTarget)) {
    let Some(base) = web_base else {
        return;
    };
    let mut in_code_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        scan_line_for_urls(line, base, push);
    }
}

fn scan_line_for_urls(line: &str, web_base: &Url, push: &mut impl FnMut(LinkTarget)) {
    let mut in_code = false;
    let mut rest = line;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`') {
            in_code = !in_code;
            rest = after;
            continue;
        }
        if in_code {
            rest = &rest[rest.chars().next().map_or(1, char::len_utf8)..];
            continue;
        }
        if let Some(url) = match_bare_url(rest) {
            if let Some(target) = classify_url(url, web_base) {
                push(target);
            }
            rest = &rest[url.len()..];
            continue;
        }
        rest = &rest[rest.chars().next().map_or(1, char::len_utf8)..];
    }
}

fn match_bare_url(text: &str) -> Option<&str> {
    if !(text.starts_with("http://") || text.starts_with("https://")) {
        return None;
    }
    let end = text
        .find(|ch: char| ch.is_whitespace() || ch == ')' || ch == ']' || ch == '>' || ch == '"')
        .unwrap_or(text.len());
    let mut candidate = &text[..end];
    while candidate.ends_with(['.', ',', ';', ':', '!', '?']) {
        candidate = &candidate[..candidate.len() - 1];
    }
    (!candidate.is_empty()).then_some(candidate)
}

/// Computes broken outbound counts and inbound link counts for all readable live entries.
pub(super) async fn analyze_space_links(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    entries: &[entry::Model],
    bodies: &HashMap<Uuid, &str>,
) -> anyhow::Result<HashMap<Uuid, EntryLinkStats>> {
    let index = SpaceEntryIndex::from_entries(entries);
    let mut extracted = Vec::with_capacity(entries.len());
    for row in entries {
        let body = bodies.get(&row.id).copied().unwrap_or_default();
        extracted.push((row.id, extract_links(body, context.web_base.as_ref())));
    }
    let resolver = ExternalLinkResolver::load((state, tx, caller), context, &extracted).await?;
    let mut stats: HashMap<Uuid, EntryLinkStats> = entries
        .iter()
        .map(|row| (row.id, EntryLinkStats::default()))
        .collect();
    for (source_id, targets) in &extracted {
        record_entry_links(*source_id, targets, &index, &resolver, &mut stats);
    }
    Ok(stats)
}

/// Counts broken outbound links for a single readable entry without scanning the whole space.
pub(super) async fn count_entry_broken_links(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    source_id: Uuid,
    body: &str,
) -> anyhow::Result<u64> {
    let targets = extract_links(body, context.web_base.as_ref());
    if targets.is_empty() {
        return Ok(0);
    }
    let pairs = [(source_id, targets)];
    let resolver = ExternalLinkResolver::load((state, tx, caller), context, &pairs).await?;
    let mut broken = 0_u64;
    let mut seen_live = HashSet::new();
    let mut seen_broken = HashSet::new();
    for target in &pairs[0].1 {
        let resolved = resolver
            .resolve_single_entry((state, tx, caller), context, target)
            .await?;
        match resolved {
            TargetResolution::SameSpace(id) if id == source_id => {}
            TargetResolution::SameSpace(id) | TargetResolution::OtherSpaceLive(id) => {
                seen_live.insert(id);
            }
            TargetResolution::Broken => {
                if seen_broken.insert(target) {
                    broken += 1;
                }
            }
        }
    }
    Ok(broken)
}

fn record_entry_links(
    source_id: Uuid,
    targets: &[LinkTarget],
    index: &SpaceEntryIndex,
    resolver: &ExternalLinkResolver,
    stats: &mut HashMap<Uuid, EntryLinkStats>,
) {
    let mut inbound_targets = HashSet::new();
    let mut broken_keys = HashSet::new();
    let mut broken = 0_u64;
    for target in targets {
        match resolver.resolve(target, index) {
            TargetResolution::SameSpace(id) if id == source_id => {}
            TargetResolution::SameSpace(id) => {
                inbound_targets.insert(id);
            }
            TargetResolution::OtherSpaceLive(_) => {}
            TargetResolution::Broken => {
                if broken_keys.insert(target) {
                    broken += 1;
                }
            }
        }
    }
    stats.entry(source_id).or_default().broken = broken;
    for target_id in inbound_targets {
        stats.entry(target_id).or_default().inbound += 1;
    }
}

struct ExternalLinkResolver {
    tenant_id: Uuid,
    space_id: Uuid,
    tenant_matches: HashMap<String, bool>,
    space_ids: HashMap<String, Uuid>,
    allowed_spaces: HashSet<Uuid>,
    short_targets: HashMap<String, entry::Model>,
    other_space_entries: HashMap<Uuid, SpaceEntryIndex>,
}

impl ExternalLinkResolver {
    async fn load(
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        context: &LinkContext,
        extracted: &[(Uuid, Vec<LinkTarget>)],
    ) -> anyhow::Result<Self> {
        let (tokens, namespaces, space_refs) = collect_external_refs(extracted);
        let tenant_matches = resolve_tenant_matches(tx, context.tenant_id, &namespaces).await?;
        let space_ids = resolve_space_ids(tx, context.tenant_id, &space_refs).await?;
        let short_rows = if tokens.is_empty() {
            Vec::new()
        } else {
            KnowledgeRepository::builder()
                .connection(tx)
                .build()
                .by_link_tokens_in_tenant(context.tenant_id, &tokens)
                .await?
        };
        let mut candidate_spaces: BTreeSet<Uuid> = space_ids.values().copied().collect();
        candidate_spaces.extend(short_rows.iter().map(|row| row.space_id));
        candidate_spaces.remove(&context.space_id);
        let allowed_spaces = allowed_space_set(tx, caller, candidate_spaces).await?;
        let short_targets =
            filter_readable_shorts((state, tx, caller), context, &allowed_spaces, short_rows)
                .await?;
        let other_space_entries =
            load_other_spaces((state, tx, caller), context.tenant_id, &allowed_spaces).await?;
        Ok(Self {
            tenant_id: context.tenant_id,
            space_id: context.space_id,
            tenant_matches,
            space_ids,
            allowed_spaces,
            short_targets,
            other_space_entries,
        })
    }

    fn resolve(&self, target: &LinkTarget, local: &SpaceEntryIndex) -> TargetResolution {
        match target {
            LinkTarget::Entry(raw) => resolve_entry_target(raw, local),
            LinkTarget::Short(token) => self.resolve_short(token, local),
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => self.resolve_page(namespace, space, rest, local),
        }
    }

    async fn resolve_single_entry(
        &self,
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        context: &LinkContext,
        target: &LinkTarget,
    ) -> anyhow::Result<TargetResolution> {
        match target {
            LinkTarget::Entry(raw) => {
                resolve_entry_in_db((state, tx, caller), context.space_id, raw).await
            }
            LinkTarget::Short(token) => {
                let Some(row) = self.short_targets.get(token) else {
                    return Ok(TargetResolution::Broken);
                };
                if row.space_id == context.space_id {
                    Ok(TargetResolution::SameSpace(row.id))
                } else {
                    Ok(TargetResolution::OtherSpaceLive(row.id))
                }
            }
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => {
                self.resolve_single_page((state, tx, caller), namespace, space, rest)
                    .await
            }
        }
    }

    async fn resolve_single_page(
        &self,
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        namespace: &str,
        space: &str,
        rest: &[String],
    ) -> anyhow::Result<TargetResolution> {
        if !self.tenant_matches.get(namespace).copied().unwrap_or(false) {
            return Ok(TargetResolution::Broken);
        }
        let Some(&space_id) = self.space_ids.get(space) else {
            return Ok(TargetResolution::Broken);
        };
        if space_id == self.space_id {
            return resolve_page_in_db((state, tx, caller), space_id, rest).await;
        }
        if !self.allowed_spaces.contains(&space_id) {
            return Ok(TargetResolution::Broken);
        }
        let Some(index) = self.other_space_entries.get(&space_id) else {
            return Ok(TargetResolution::Broken);
        };
        Ok(match resolve_page_segments(rest, index) {
            Some(id) => TargetResolution::OtherSpaceLive(id),
            None => TargetResolution::Broken,
        })
    }

    fn resolve_short(&self, token: &str, local: &SpaceEntryIndex) -> TargetResolution {
        let Some(row) = self.short_targets.get(token) else {
            return TargetResolution::Broken;
        };
        if row.space_id == self.space_id {
            if local.by_id.contains_key(&row.id) {
                TargetResolution::SameSpace(row.id)
            } else {
                TargetResolution::Broken
            }
        } else if self.allowed_spaces.contains(&row.space_id) {
            TargetResolution::OtherSpaceLive(row.id)
        } else {
            TargetResolution::Broken
        }
    }

    fn resolve_page(
        &self,
        namespace: &str,
        space: &str,
        rest: &[String],
        local: &SpaceEntryIndex,
    ) -> TargetResolution {
        let _ = self.tenant_id;
        if !self.tenant_matches.get(namespace).copied().unwrap_or(false) {
            return TargetResolution::Broken;
        }
        let Some(&space_id) = self.space_ids.get(space) else {
            return TargetResolution::Broken;
        };
        if space_id == self.space_id {
            return match resolve_page_segments(rest, local) {
                Some(id) => TargetResolution::SameSpace(id),
                None => TargetResolution::Broken,
            };
        }
        if !self.allowed_spaces.contains(&space_id) {
            return TargetResolution::Broken;
        }
        let Some(index) = self.other_space_entries.get(&space_id) else {
            return TargetResolution::Broken;
        };
        match resolve_page_segments(rest, index) {
            Some(id) => TargetResolution::OtherSpaceLive(id),
            None => TargetResolution::Broken,
        }
    }
}

fn collect_external_refs(
    extracted: &[(Uuid, Vec<LinkTarget>)],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut tokens = BTreeSet::new();
    let mut namespaces = BTreeSet::new();
    let mut spaces = BTreeSet::new();
    for (_, targets) in extracted {
        for target in targets {
            match target {
                LinkTarget::Short(token) => {
                    tokens.insert(token.clone());
                }
                LinkTarget::Page {
                    namespace, space, ..
                } => {
                    namespaces.insert(namespace.clone());
                    spaces.insert(space.clone());
                }
                LinkTarget::Entry(_) => {}
            }
        }
    }
    (
        tokens.into_iter().collect(),
        namespaces.into_iter().collect(),
        spaces.into_iter().collect(),
    )
}

async fn resolve_tenant_matches(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    namespaces: &[String],
) -> anyhow::Result<HashMap<String, bool>> {
    let tenant_text = tenant_id.to_string();
    let mut matches = HashMap::new();
    for name in namespaces {
        let matched = match resolve_tenant(tx, name).await {
            Ok(tenant) => tenant.id == tenant_text,
            Err(_) => false,
        };
        matches.insert(name.clone(), matched);
    }
    Ok(matches)
}

async fn resolve_space_ids(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_refs: &[String],
) -> anyhow::Result<HashMap<String, Uuid>> {
    let mut ids = HashMap::new();
    let mut slugs = Vec::new();
    for reference in space_refs {
        if let Ok(id) = Uuid::parse_str(reference) {
            ids.insert(reference.clone(), id);
        } else {
            slugs.push(reference.clone());
        }
    }
    if !slugs.is_empty() {
        let rows = SpaceSlugRepository::builder()
            .connection(tx)
            .build()
            .by_slugs(&tenant_id.to_string(), &slugs)
            .await?;
        for row in rows {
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
    let ids: Vec<Uuid> = candidates.into_iter().collect();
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
        .filter(|row| row.latest_version.is_some() && row.deleted_at.is_none())
        .filter(|row| row.space_id == context.space_id || allowed_spaces.contains(&row.space_id))
        .collect();
    if live.is_empty() {
        return Ok(HashMap::new());
    }
    let readable = readable_entries(state, tx, Some(caller), live).await?;
    Ok(readable
        .into_iter()
        .map(|row| (row.link_token.clone(), row))
        .collect())
}

async fn load_other_spaces(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    tenant_id: Uuid,
    allowed_spaces: &HashSet<Uuid>,
) -> anyhow::Result<HashMap<Uuid, SpaceEntryIndex>> {
    if allowed_spaces.is_empty() {
        return Ok(HashMap::new());
    }
    let space_ids: Vec<Uuid> = allowed_spaces.iter().copied().collect();
    let rows = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .live_in_spaces(tenant_id, &space_ids)
        .await?;
    let readable = readable_entries(state, tx, Some(caller), rows).await?;
    let mut grouped: HashMap<Uuid, Vec<entry::Model>> = HashMap::new();
    for row in readable {
        grouped.entry(row.space_id).or_default().push(row);
    }
    Ok(grouped
        .into_iter()
        .map(|(space_id, rows)| (space_id, SpaceEntryIndex::from_entries(&rows)))
        .collect())
}

fn resolve_entry_target(raw: &str, index: &SpaceEntryIndex) -> TargetResolution {
    let Some(decoded) = decode_percent(raw) else {
        return TargetResolution::Broken;
    };
    if let Some(id) = index.resolve_ref(&decoded) {
        return TargetResolution::SameSpace(id);
    }
    if let Some(trimmed) = strip_entry_suffix(&decoded)
        && let Some(id) = index.resolve_ref(trimmed)
    {
        return TargetResolution::SameSpace(id);
    }
    TargetResolution::Broken
}

fn resolve_page_segments(rest: &[String], index: &SpaceEntryIndex) -> Option<Uuid> {
    let joined = rest.join("/");
    if let Some(id) = index.resolve_ref(&joined) {
        return Some(id);
    }
    if rest.len() > 1 && rest.last().is_some_and(|segment| segment == "history") {
        let without_history = rest[..rest.len() - 1].join("/");
        return index.resolve_ref(&without_history);
    }
    None
}

async fn resolve_entry_in_db(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    space_id: Uuid,
    raw: &str,
) -> anyhow::Result<TargetResolution> {
    let Some(decoded) = decode_percent(raw) else {
        return Ok(TargetResolution::Broken);
    };
    if let Some(id) = lookup_readable_ref((state, tx, caller), space_id, &decoded).await? {
        return Ok(TargetResolution::SameSpace(id));
    }
    if let Some(trimmed) = strip_entry_suffix(&decoded)
        && let Some(id) = lookup_readable_ref((state, tx, caller), space_id, trimmed).await?
    {
        return Ok(TargetResolution::SameSpace(id));
    }
    Ok(TargetResolution::Broken)
}

async fn resolve_page_in_db(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    space_id: Uuid,
    rest: &[String],
) -> anyhow::Result<TargetResolution> {
    let joined = rest.join("/");
    if let Some(id) = lookup_readable_ref((state, tx, caller), space_id, &joined).await? {
        return Ok(TargetResolution::SameSpace(id));
    }
    if rest.len() > 1 && rest.last().is_some_and(|segment| segment == "history") {
        let without_history = rest[..rest.len() - 1].join("/");
        if let Some(id) =
            lookup_readable_ref((state, tx, caller), space_id, &without_history).await?
        {
            return Ok(TargetResolution::SameSpace(id));
        }
    }
    Ok(TargetResolution::Broken)
}

async fn lookup_readable_ref(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    space_id: Uuid,
    reference: &str,
) -> anyhow::Result<Option<Uuid>> {
    let Ok(target) = KnowledgeTarget::from_reference(reference.to_owned()) else {
        return Ok(None);
    };
    let found = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(&space_id.to_string(), &target, false)
        .await?;
    let Some(row) = found.filter(|row| row.latest_version.is_some() && row.deleted_at.is_none())
    else {
        return Ok(None);
    };
    let readable = readable_entries(state, tx, Some(caller), vec![row]).await?;
    Ok(readable.into_iter().next().map(|row| row.id))
}

fn decode_percent(raw: &str) -> Option<String> {
    percent_decode_str(raw)
        .decode_utf8()
        .ok()
        .map(|text| text.into_owned())
}

fn strip_entry_suffix(decoded: &str) -> Option<&str> {
    let without_fragment = decoded.split('#').next().unwrap_or(decoded);
    if without_fragment.len() != decoded.len() {
        return Some(without_fragment);
    }
    let (base, query) = decoded.rsplit_once('?')?;
    let version = query.strip_prefix("r=")?;
    (!version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())).then_some(base)
}
