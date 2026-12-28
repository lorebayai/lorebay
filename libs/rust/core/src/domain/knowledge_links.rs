use std::collections::{HashMap, HashSet};

use lorebay_types::{ParsedAddress, ParsedLink, parse_link_on_server};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use sea_orm::DatabaseTransaction;
use url::Url;
use uuid::Uuid;

use super::KnowledgeTarget;
use super::key::{KeyKind, is_key_shaped};
use super::knowledge::readable_entries;
use super::knowledge_link_index::{
    ExternalLinkResolver, RefMatch, SpaceEntryIndex, TargetResolution, load_left_paths,
};
use super::knowledge_marks::bulk_resolve_targets_match;
use crate::entity::space_knowledge as entry;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository};
use crate::{Caller, LibraryState};

const BARE_TRIM: &[char] = &[
    '.', ',', ';', ':', '!', '?', '*', '_', '~', '(', ')', '[', ']', '<', '>', '"', '\'', '`',
];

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

#[derive(Debug, Default)]
pub(super) struct EntryLinkStats {
    pub broken: u64,
    pub inbound: Vec<Uuid>,
}

#[derive(Clone, Debug)]
pub(super) struct LinkContext {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub web_base: Option<Url>,
}

#[derive(Clone, Debug, Default)]
struct ExtractedLinks {
    bare: Vec<LinkTarget>,
    links: Vec<LinkTarget>,
}

/// Finds the readable live entries in the same space that link to this entry.
pub(super) async fn read_entry_backlinks(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    id: Uuid,
) -> anyhow::Result<Vec<Uuid>> {
    let rows = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .live_in_space(context.tenant_id, context.space_id)
        .await?;
    let entries = readable_entries(state, tx, Some(caller), rows).await?;
    let pairs: Vec<_> = entries
        .iter()
        .filter(|row| row.id != id)
        .filter_map(|row| Some((row.id, row.latest_version?)))
        .collect();
    let bodies = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .possible_link_bodies(context.tenant_id, &pairs)
        .await?;
    if bodies.is_empty() {
        return Ok(Vec::new());
    }
    let bodies = bodies
        .iter()
        .map(|(id, body)| (*id, body.as_str()))
        .collect();
    let mut stats = analyze_space_links((state, tx, caller), context, &entries, &bodies).await?;
    Ok(stats.remove(&id).unwrap_or_default().inbound)
}

/// Computes broken outbound counts and inbound links for all readable live entries.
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
        // Keep unavailable historical matches so resolution stops instead of falling through.
        .map(|(key, id)| (key, readable_ids.contains(&id).then_some(id)))
        .collect();
    let index = SpaceEntryIndex::from_entries(entries, local_left);
    let extracted: Vec<_> = entries
        .iter()
        .filter_map(|row| {
            let body = bodies.get(&row.id)?;
            Some((row.id, extract_links(body, context.web_base.as_ref())))
        })
        .collect();
    let all_targets: Vec<_> = extracted
        .iter()
        .flat_map(|(_, found)| found.links.iter().chain(found.bare.iter()))
        .collect();
    let resolver = ExternalLinkResolver::load((state, tx, caller), context, &all_targets).await?;
    let mut stats: HashMap<_, _> = entries
        .iter()
        .map(|row| (row.id, EntryLinkStats::default()))
        .collect();
    for (source_id, found) in &extracted {
        record_entry_links(*source_id, found, &index, &resolver, &mut stats);
    }
    Ok(stats)
}

/// Counts broken outbound Markdown links for a single readable entry.
pub(super) async fn count_entry_broken_links(
    (state, tx, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    context: &LinkContext,
    body: &str,
) -> anyhow::Result<u64> {
    let links: Vec<_> = extract_links(body, context.web_base.as_ref())
        .links
        .into_iter()
        .filter(|target| !matches!(target, LinkTarget::Page { .. }))
        .collect();
    if links.is_empty() {
        return Ok(0);
    }
    let refs: Vec<_> = links.iter().collect();
    let resolver = ExternalLinkResolver::load((state, tx, caller), context, &refs).await?;
    let (batch, slots) = collect_local_batch(&resolver, &links);
    let resolved = if batch.is_empty() {
        Vec::new()
    } else {
        bulk_resolve_targets_match(
            (state, caller),
            tx,
            (context.tenant_id, context.space_id),
            &batch,
            true,
        )
        .await?
    };
    let (mut broken, mut seen) = (0_u64, HashSet::new());
    for (target, slot) in links.iter().zip(slots) {
        let is_broken = match slot {
            LocalSlot::Fixed(flag) => flag,
            LocalSlot::Range(start, end) => match resolved[start..end]
                .iter()
                .find(|result| **result != RefMatch::Missing)
            {
                Some(RefMatch::Found(_)) => false,
                Some(RefMatch::Unavailable) | Some(RefMatch::Missing) | None => true,
            },
        };
        if is_broken
            && let Some(key) = broken_dedupe_key(target)
            && seen.insert(key)
        {
            broken += 1;
        }
    }
    Ok(broken)
}

enum LocalSlot {
    Fixed(bool),
    Range(usize, usize),
}

fn collect_local_batch(
    resolver: &ExternalLinkResolver,
    links: &[LinkTarget],
) -> (Vec<KnowledgeTarget>, Vec<LocalSlot>) {
    let mut batch = Vec::new();
    let mut slots = Vec::with_capacity(links.len());
    for target in links {
        let slot = match target {
            LinkTarget::Entry(raw) => {
                let start = batch.len();
                for candidate in entry_candidates(raw) {
                    if let Ok(parsed) = KnowledgeTarget::from_reference(candidate) {
                        batch.push(parsed);
                    }
                }
                LocalSlot::Range(start, batch.len())
            }
            LinkTarget::Short(token) => {
                LocalSlot::Fixed(resolver.resolve_short(token, None) == TargetResolution::Broken)
            }
            LinkTarget::Page { .. } => LocalSlot::Fixed(false),
        };
        slots.push(slot);
    }
    (batch, slots)
}

fn extract_links(body: &str, web_base: Option<&Url>) -> ExtractedLinks {
    let mut out = ExtractedLinks::default();
    let (mut seen_links, mut seen_bare) = (HashSet::new(), HashSet::new());
    let (mut in_link, mut in_image, mut in_code_block) = (0_usize, 0_usize, 0_usize);
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    for event in Parser::new_ext(body, options) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                in_link += 1;
                if in_image == 0
                    && let Some(target) = classify_destination(&dest_url, web_base)
                    && seen_links.insert(target.clone())
                {
                    out.links.push(target);
                }
            }
            Event::End(TagEnd::Link) => in_link = in_link.saturating_sub(1),
            Event::Start(Tag::Image { .. }) => in_image += 1,
            Event::End(TagEnd::Image) => in_image = in_image.saturating_sub(1),
            Event::Start(Tag::CodeBlock(_)) => in_code_block += 1,
            Event::End(TagEnd::CodeBlock) => in_code_block = in_code_block.saturating_sub(1),
            Event::Text(text) if in_link == 0 && in_image == 0 && in_code_block == 0 => {
                if let Some(base) = web_base {
                    collect_bare_urls(&text, base, &mut seen_bare, &mut out.bare);
                }
            }
            _ => {}
        }
    }
    out
}

fn collect_bare_urls(
    text: &str,
    base: &Url,
    seen: &mut HashSet<LinkTarget>,
    out: &mut Vec<LinkTarget>,
) {
    for token in text.split_whitespace() {
        if let Some(target) = classify_url(token.trim_matches(BARE_TRIM), base)
            && seen.insert(target.clone())
        {
            out.push(target);
        }
    }
}

fn record_entry_links(
    source_id: Uuid,
    found: &ExtractedLinks,
    index: &SpaceEntryIndex,
    resolver: &ExternalLinkResolver,
    stats: &mut HashMap<Uuid, EntryLinkStats>,
) {
    let (mut inbound, mut broken_keys, mut broken) = (HashSet::new(), HashSet::new(), 0_u64);
    for target in &found.links {
        match resolver.resolve(target, index) {
            TargetResolution::SameSpace(id) if id != source_id => {
                inbound.insert(id);
            }
            TargetResolution::Broken => {
                if let Some(key) = broken_dedupe_key(target)
                    && broken_keys.insert(key)
                {
                    broken += 1;
                }
            }
            TargetResolution::Ignored | TargetResolution::SameSpace(_) => {}
        }
    }
    // Bare pasted addresses can clear Orphaned only; they never raise Broken link.
    for target in &found.bare {
        if let TargetResolution::SameSpace(id) = resolver.resolve(target, index)
            && id != source_id
        {
            inbound.insert(id);
        }
    }
    stats.entry(source_id).or_default().broken = broken;
    for target_id in inbound {
        stats.entry(target_id).or_default().inbound.push(source_id);
    }
}

fn broken_dedupe_key(target: &LinkTarget) -> Option<String> {
    match target {
        LinkTarget::Entry(raw) => {
            let decoded = decode_percent(raw).unwrap_or_else(|| raw.clone());
            let folded: Vec<_> = decoded.split('/').map(dedupe_segment).collect();
            Some(format!("e:{}", folded.join("/")))
        }
        LinkTarget::Short(token) => Some(format!("s:{token}")),
        LinkTarget::Page { .. } => None,
    }
}

fn dedupe_segment(segment: &str) -> String {
    if Uuid::parse_str(segment).is_ok() || is_key_shaped(KeyKind::Knowledge, segment) {
        segment.to_owned()
    } else {
        segment.to_lowercase()
    }
}

fn classify_destination(dest: &str, web_base: Option<&Url>) -> Option<LinkTarget> {
    dest.strip_prefix("entry:")
        .map(|rest| LinkTarget::Entry(rest.to_owned()))
        .or_else(|| classify_url(dest, web_base?))
}

fn classify_url(raw: &str, web_base: &Url) -> Option<LinkTarget> {
    let parsed = Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let clean = raw.split('#').next().unwrap_or(raw);
    let url = Url::parse(clean).ok()?;
    match parse_link_on_server(clean, &url, web_base)? {
        ParsedLink::Short(short) if short.kind == "k" => Some(LinkTarget::Short(short.token)),
        ParsedLink::Address(addr) => address_target(addr),
        _ => None,
    }
}

fn address_target(address: ParsedAddress) -> Option<LinkTarget> {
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

pub(super) fn entry_candidates(raw: &str) -> Vec<String> {
    let Some(decoded) = decode_percent(raw) else {
        return Vec::new();
    };
    let mut out = vec![decoded.clone()];
    let no_frag = decoded.split('#').next().unwrap_or(&decoded);
    if no_frag.len() != decoded.len() {
        out.push(no_frag.to_owned());
    } else if let Some((base, q)) = decoded.rsplit_once('?')
        && let Some(ver) = q.strip_prefix("r=")
        && !ver.is_empty()
        && ver.bytes().all(|b| b.is_ascii_digit())
    {
        out.push(base.to_owned());
    }
    out
}

fn decode_percent(raw: &str) -> Option<String> {
    percent_decode_str(raw)
        .decode_utf8()
        .ok()
        .map(|text| text.into_owned())
}
