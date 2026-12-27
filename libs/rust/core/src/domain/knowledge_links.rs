use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use lorebay_types::{ParsedAddress, ParsedLink, Reference, parse_link_on_server};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use sea_orm::DatabaseTransaction;
use url::Url;
use uuid::Uuid;

use super::KnowledgeTarget;
use super::key::{ItemRef, KeyKind, is_key_shaped};
use super::knowledge::{readable_entries, readable_entry};
use super::space_access::{READ_ROLES, readable_space_roles};
use super::tenants::resolve_tenant;
use crate::entity::space_knowledge as entry;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, SpaceSlugRepository};
use crate::{Caller, LibraryState};

/// A link destination extracted from an entry body that refers to a Knowledge entry.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum LinkTarget {
    Entry(String),
    Page {
        namespace: String,
        rest: Vec<String>,
        space: String,
    },
    Short(String),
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
    left_paths: HashMap<String, Uuid>,
}

impl SpaceEntryIndex {
    pub fn from_entries(entries: &[entry::Model], left_paths: HashMap<String, Uuid>) -> Self {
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
            left_paths,
        }
    }

    pub fn resolve_current_ref(&self, reference: &str) -> Option<Uuid> {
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
        self.by_path_key.get(&reference.to_lowercase()).copied()
    }

    pub fn resolve_left_ref(&self, reference: &str) -> Option<Uuid> {
        if matches!(Reference::parse(reference), Reference::Id(_))
            || is_key_shaped(KeyKind::Knowledge, reference)
        {
            return None;
        }
        self.left_paths.get(&reference.to_lowercase()).copied()
    }

    pub fn resolve_ref(&self, reference: &str) -> Option<Uuid> {
        self.resolve_current_ref(reference)
            .or_else(|| self.resolve_left_ref(reference))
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
    Broken,
    ForeignNamespace,
    OtherSpaceLive,
    SameSpace(Uuid),
}

/// Extracts recognized Knowledge link destinations from parsed Markdown events only.
pub(super) fn extract_links(body: &str, web_base: Option<&Url>) -> Vec<LinkTarget> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |target: LinkTarget| {
        if seen.insert(normalized_link_key(&target)) {
            found.push(target);
        }
    };
    let mut scanner = LinkEventScanner {
        body,
        web_base,
        in_link: 0,
        in_image: 0,
        in_code_block: 0,
        pending: None,
        open_styles: 0,
    };
    for (event, range) in Parser::new(body).into_offset_iter() {
        scanner.handle(event, range, &mut push);
    }
    scanner.flush(&mut push);
    found
}

struct LinkEventScanner<'a> {
    body: &'a str,
    web_base: Option<&'a Url>,
    in_link: usize,
    in_image: usize,
    in_code_block: usize,
    pending: Option<(usize, usize)>,
    open_styles: usize,
}

impl LinkEventScanner<'_> {
    fn plain_text_active(&self) -> bool {
        self.in_link == 0 && self.in_image == 0 && self.in_code_block == 0
    }

    fn handle(&mut self, event: Event<'_>, range: Range<usize>, push: &mut impl FnMut(LinkTarget)) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.flush(push);
                self.in_link += 1;
                if self.in_image == 0
                    && let Some(target) = classify_destination(&dest_url, self.web_base)
                {
                    push(target);
                }
            }
            Event::End(TagEnd::Link) => {
                self.flush(push);
                self.in_link = self.in_link.saturating_sub(1);
            }
            Event::Start(Tag::Image { .. }) => {
                self.flush(push);
                self.in_image += 1;
            }
            Event::End(TagEnd::Image) => {
                self.flush(push);
                self.in_image = self.in_image.saturating_sub(1);
            }
            Event::Start(Tag::CodeBlock(_)) => {
                self.flush(push);
                self.in_code_block += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                self.flush(push);
                self.in_code_block = self.in_code_block.saturating_sub(1);
            }
            Event::Text(_) if self.plain_text_active() => self.extend_text(range, push),
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
                if self.plain_text_active() =>
            {
                self.extend_style_open(range);
            }
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough)
                if self.plain_text_active() =>
            {
                self.extend_style_close(range, push);
            }
            _ => self.flush(push),
        }
    }

    fn extend_text(&mut self, range: Range<usize>, push: &mut impl FnMut(LinkTarget)) {
        match self.pending {
            Some((_, ref mut end)) if *end == range.start => *end = range.end,
            Some(_) => {
                self.flush(push);
                self.pending = Some((range.start, range.end));
                self.open_styles = 0;
            }
            None => {
                self.pending = Some((range.start, range.end));
                self.open_styles = 0;
            }
        }
    }

    fn extend_style_open(&mut self, range: Range<usize>) {
        if let Some((_, ref mut end)) = self.pending
            && *end == range.start
        {
            *end = range.end;
            self.open_styles += 1;
        }
    }

    fn extend_style_close(&mut self, range: Range<usize>, push: &mut impl FnMut(LinkTarget)) {
        if self.open_styles > 0
            && let Some((_, ref mut end)) = self.pending
            && *end == range.start
        {
            *end = range.end;
            self.open_styles -= 1;
            return;
        }
        self.flush(push);
    }

    fn flush(&mut self, push: &mut impl FnMut(LinkTarget)) {
        self.open_styles = 0;
        let Some((start, end)) = self.pending.take() else {
            return;
        };
        if let Some(base) = self.web_base {
            scan_plain_text_for_urls(&self.body[start..end], base, push);
        }
    }
}

fn dedupe_segment(text: &str) -> String {
    if Uuid::parse_str(text).is_ok() {
        text.to_owned()
    } else {
        text.to_lowercase()
    }
}

fn normalized_link_key(target: &LinkTarget) -> String {
    match target {
        LinkTarget::Entry(raw) => {
            let decoded = decode_percent(raw).unwrap_or_else(|| raw.clone());
            format!("e:{}", dedupe_segment(&decoded))
        }
        LinkTarget::Short(token) => format!("s:{token}"),
        LinkTarget::Page {
            namespace,
            space,
            rest,
        } => {
            let ns = dedupe_segment(namespace);
            let sp = dedupe_segment(space);
            let joined = rest.join("/");
            format!("p:{ns}/{sp}/{}", dedupe_segment(&joined))
        }
    }
}

fn classify_destination(dest: &str, web_base: Option<&Url>) -> Option<LinkTarget> {
    if let Some(rest) = dest.strip_prefix("entry:") {
        return Some(LinkTarget::Entry(rest.to_owned()));
    }
    classify_url(dest, web_base?)
}

fn classify_url(raw: &str, web_base: &Url) -> Option<LinkTarget> {
    let parsed = Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let url = Url::parse(without_fragment).ok()?;
    match parse_link_on_server(without_fragment, &url, web_base)? {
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
        rest: rest.to_vec(),
        space: space.clone(),
    })
}

fn scan_plain_text_for_urls(text: &str, web_base: &Url, push: &mut impl FnMut(LinkTarget)) {
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(url) = match_bare_url(rest) {
            if let Some(target) = classify_url(url, web_base) {
                push(target);
            }
            rest = &rest[url.len()..];
            continue;
        }
        let step = rest.chars().next().map_or(1, char::len_utf8);
        rest = &rest[step..];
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
    let readable_ids: HashSet<Uuid> = entries.iter().map(|row| row.id).collect();
    let local_left = load_left_paths(tx, context.tenant_id, &[context.space_id])
        .await?
        .remove(&context.space_id)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, id)| readable_ids.contains(id))
        .collect();
    let index = SpaceEntryIndex::from_entries(entries, local_left);
    let extracted: Vec<(Uuid, Vec<LinkTarget>)> = entries
        .iter()
        .map(|row| {
            let body = bodies.get(&row.id).copied().unwrap_or_default();
            (row.id, extract_links(body, context.web_base.as_ref()))
        })
        .collect();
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
    let mut seen_broken = HashSet::new();
    for target in &pairs[0].1 {
        let resolved = resolver
            .resolve_single_entry((state, tx, caller), context, target)
            .await?;
        if resolved == TargetResolution::Broken && seen_broken.insert(normalized_link_key(target)) {
            broken += 1;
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
            TargetResolution::OtherSpaceLive | TargetResolution::ForeignNamespace => {}
            TargetResolution::Broken => {
                if broken_keys.insert(normalized_link_key(target)) {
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NamespaceMatch {
    Current,
    Foreign,
    Unknown,
}

struct ExternalLinkResolver {
    space_id: Uuid,
    namespaces: HashMap<String, NamespaceMatch>,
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
        let (tokens, ns_names, space_refs) = collect_external_refs(extracted);
        let namespaces = resolve_namespace_matches(tx, context.tenant_id, &ns_names).await?;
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
            space_id: context.space_id,
            namespaces,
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
            LinkTarget::Entry(raw) => resolve_entry_in_db((state, tx, caller), context, raw).await,
            LinkTarget::Short(token) => Ok(match self.short_targets.get(token) {
                None => TargetResolution::Broken,
                Some(row) if row.space_id == context.space_id => {
                    TargetResolution::SameSpace(row.id)
                }
                Some(_) => TargetResolution::OtherSpaceLive,
            }),
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => {
                self.resolve_single_page((state, tx, caller), context, (namespace, space, rest))
                    .await
            }
        }
    }

    async fn resolve_single_page(
        &self,
        (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
        context: &LinkContext,
        (namespace, space, rest): (&str, &str, &[String]),
    ) -> anyhow::Result<TargetResolution> {
        match self.namespaces.get(namespace).copied() {
            Some(NamespaceMatch::Foreign) => return Ok(TargetResolution::ForeignNamespace),
            Some(NamespaceMatch::Current) => {}
            Some(NamespaceMatch::Unknown) | None => return Ok(TargetResolution::Broken),
        }
        let Some(&space_id) = self.space_ids.get(space) else {
            return Ok(TargetResolution::Broken);
        };
        if space_id == self.space_id {
            return resolve_page_in_db((state, tx, caller), context, rest).await;
        }
        let Some(index) = self
            .allowed_spaces
            .contains(&space_id)
            .then(|| self.other_space_entries.get(&space_id))
            .flatten()
        else {
            return Ok(TargetResolution::Broken);
        };
        Ok(match resolve_page_segments(rest, index) {
            Some(_) => TargetResolution::OtherSpaceLive,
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
            TargetResolution::OtherSpaceLive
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
        match self.namespaces.get(namespace).copied() {
            Some(NamespaceMatch::Foreign) => return TargetResolution::ForeignNamespace,
            Some(NamespaceMatch::Current) => {}
            Some(NamespaceMatch::Unknown) | None => return TargetResolution::Broken,
        }
        let Some(&space_id) = self.space_ids.get(space) else {
            return TargetResolution::Broken;
        };
        if space_id == self.space_id {
            return resolve_page_segments(rest, local)
                .map_or(TargetResolution::Broken, TargetResolution::SameSpace);
        }
        let Some(index) = self
            .allowed_spaces
            .contains(&space_id)
            .then(|| self.other_space_entries.get(&space_id))
            .flatten()
        else {
            return TargetResolution::Broken;
        };
        if resolve_page_segments(rest, index).is_some() {
            TargetResolution::OtherSpaceLive
        } else {
            TargetResolution::Broken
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

async fn resolve_namespace_matches(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    namespaces: &[String],
) -> anyhow::Result<HashMap<String, NamespaceMatch>> {
    let tenant_text = tenant_id.to_string();
    let mut matches = HashMap::new();
    for name in namespaces {
        let matched = match resolve_tenant(tx, name).await {
            Ok(tenant) if tenant.id == tenant_text => NamespaceMatch::Current,
            Ok(_) => NamespaceMatch::Foreign,
            Err(_) => NamespaceMatch::Unknown,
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
        if let Reference::Id(id) = Reference::parse(reference) {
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

async fn load_left_paths(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    space_ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, HashMap<String, Uuid>>> {
    let occupied_rows = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .occupied_path_keys_in_spaces(tenant_id, space_ids)
        .await?;
    let mut occupied: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for (space_id, path_key) in occupied_rows {
        occupied.entry(space_id).or_default().insert(path_key);
    }
    let rows = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .left_paths_in_spaces(tenant_id, space_ids)
        .await?;
    let mut grouped: HashMap<Uuid, HashMap<String, Uuid>> = HashMap::new();
    for (space_id, path_key, knowledge_id) in rows {
        if occupied
            .get(&space_id)
            .is_some_and(|keys| keys.contains(&path_key))
        {
            continue;
        }
        grouped
            .entry(space_id)
            .or_default()
            .entry(path_key)
            .or_insert(knowledge_id);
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
    let space_ids: Vec<Uuid> = allowed_spaces.iter().copied().collect();
    let rows = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .live_in_spaces(tenant_id, &space_ids)
        .await?;
    let readable = readable_entries(state, tx, Some(caller), rows).await?;
    let mut left_by_space = load_left_paths(tx, tenant_id, &space_ids).await?;
    let mut grouped: HashMap<Uuid, Vec<entry::Model>> = HashMap::new();
    for row in readable {
        grouped.entry(row.space_id).or_default().push(row);
    }
    Ok(grouped
        .into_iter()
        .map(|(space_id, rows)| {
            let live_ids: HashSet<Uuid> = rows.iter().map(|row| row.id).collect();
            let left = left_by_space
                .remove(&space_id)
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, id)| live_ids.contains(id))
                .collect();
            (space_id, SpaceEntryIndex::from_entries(&rows, left))
        })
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
    if let Some(id) = index.resolve_current_ref(&joined) {
        return Some(id);
    }
    let parent = (rest.len() > 1 && rest.last().is_some_and(|segment| segment == "history"))
        .then(|| rest[..rest.len() - 1].join("/"));
    if let Some(parent) = parent.as_deref()
        && let Some(id) = index.resolve_current_ref(parent)
    {
        return Some(id);
    }
    if let Some(id) = index.resolve_left_ref(&joined) {
        return Some(id);
    }
    parent
        .as_deref()
        .and_then(|parent| index.resolve_left_ref(parent))
}

async fn resolve_entry_in_db(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    raw: &str,
) -> anyhow::Result<TargetResolution> {
    let Some(decoded) = decode_percent(raw) else {
        return Ok(TargetResolution::Broken);
    };
    if let Some(id) = lookup_readable_ref((state, tx, caller), context, &decoded).await? {
        return Ok(TargetResolution::SameSpace(id));
    }
    if let Some(trimmed) = strip_entry_suffix(&decoded)
        && let Some(id) = lookup_readable_ref((state, tx, caller), context, trimmed).await?
    {
        return Ok(TargetResolution::SameSpace(id));
    }
    Ok(TargetResolution::Broken)
}

async fn resolve_page_in_db(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    rest: &[String],
) -> anyhow::Result<TargetResolution> {
    let joined = rest.join("/");
    if let Some(found) = lookup_current_ref((state, tx, caller), context, &joined).await? {
        return Ok(found.map_or(TargetResolution::Broken, TargetResolution::SameSpace));
    }
    let parent = (rest.len() > 1 && rest.last().is_some_and(|segment| segment == "history"))
        .then(|| rest[..rest.len() - 1].join("/"));
    if let Some(parent) = parent.as_deref()
        && let Some(found) = lookup_current_ref((state, tx, caller), context, parent).await?
    {
        return Ok(found.map_or(TargetResolution::Broken, TargetResolution::SameSpace));
    }
    if let Some(id) = lookup_left_ref((state, tx, caller), context, &joined).await? {
        return Ok(TargetResolution::SameSpace(id));
    }
    if let Some(parent) = parent.as_deref()
        && let Some(id) = lookup_left_ref((state, tx, caller), context, parent).await?
    {
        return Ok(TargetResolution::SameSpace(id));
    }
    Ok(TargetResolution::Broken)
}

async fn lookup_current_ref(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    reference: &str,
) -> anyhow::Result<Option<Option<Uuid>>> {
    let Ok(target) = KnowledgeTarget::from_reference(reference.to_owned()) else {
        return Ok(None);
    };
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let Some(row) = repo
        .target(&context.space_id.to_string(), &target, false)
        .await?
    else {
        return Ok(None);
    };
    if row.latest_version.is_none() || row.deleted_at.is_some() {
        return Ok(Some(None));
    }
    let readable = readable_entries(state, tx, Some(caller), vec![row]).await?;
    Ok(Some(readable.into_iter().next().map(|row| row.id)))
}

async fn lookup_left_ref(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    reference: &str,
) -> anyhow::Result<Option<Uuid>> {
    if matches!(Reference::parse(reference), Reference::Id(_))
        || is_key_shaped(KeyKind::Knowledge, reference)
    {
        return Ok(None);
    }
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let Some(row) = repo
        .left_path(
            &context.tenant_id.to_string(),
            &context.space_id.to_string(),
            reference,
        )
        .await?
        .filter(|row| row.latest_version.is_some() && row.deleted_at.is_none())
    else {
        return Ok(None);
    };
    let readable = readable_entries(state, tx, Some(caller), vec![row]).await?;
    Ok(readable.into_iter().next().map(|row| row.id))
}

async fn lookup_readable_ref(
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
