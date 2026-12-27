use std::collections::{HashMap, HashSet};

use lorebay_types::{ParsedAddress, ParsedLink, parse_link_on_server};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use sea_orm::DatabaseTransaction;
use url::Url;
use uuid::Uuid;

use super::KnowledgeTarget;
use super::knowledge_link_index::{
    ExternalLinkResolver, SpaceEntryIndex, TargetResolution, load_left_paths,
};
use super::knowledge_marks::bulk_resolve_targets;
use crate::entity::space_knowledge as entry;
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

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EntryLinkStats {
    pub broken: u64,
    pub inbound: u64,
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
    let extracted: Vec<_> = entries
        .iter()
        .map(|row| {
            let body = bodies.get(&row.id).copied().unwrap_or_default();
            (row.id, extract_links(body, context.web_base.as_ref()))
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
    let found = extract_links(body, context.web_base.as_ref());
    if found.links.is_empty() {
        return Ok(0);
    }
    let refs: Vec<_> = found.links.iter().collect();
    let resolver = ExternalLinkResolver::load((state, tx, caller), context, &refs).await?;
    let (batch, slots) = collect_local_batch(&resolver, &found.links);
    let resolved = if batch.is_empty() {
        Vec::new()
    } else {
        bulk_resolve_targets(
            (state, caller),
            tx,
            (context.tenant_id, context.space_id),
            &batch,
            true,
        )
        .await?
    };
    let (mut broken, mut seen) = (0_u64, HashSet::new());
    for (target, slot) in found.links.iter().zip(slots) {
        let is_broken = match slot {
            LocalSlot::Fixed(res) => res == TargetResolution::Broken,
            LocalSlot::Range(start, end) => resolved[start..end].iter().all(Option::is_none),
        };
        if is_broken && seen.insert(broken_dedupe_key(target)) {
            broken += 1;
        }
    }
    Ok(broken)
}

enum LocalSlot {
    Fixed(TargetResolution),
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
            LinkTarget::Short(token) => LocalSlot::Fixed(resolver.resolve_short(token, None)),
            LinkTarget::Page {
                namespace,
                space,
                rest,
            } => {
                let path = rest.join("/");
                match resolver.resolve_page((namespace, space, &path), None) {
                    TargetResolution::SameSpace(_) => {
                        let start = batch.len();
                        if let Ok(parsed) = KnowledgeTarget::from_reference(path) {
                            batch.push(parsed);
                        }
                        LocalSlot::Range(start, batch.len())
                    }
                    other => LocalSlot::Fixed(other),
                }
            }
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
            TargetResolution::Broken if broken_keys.insert(broken_dedupe_key(target)) => {
                broken += 1;
            }
            _ => {}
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
        stats.entry(target_id).or_default().inbound += 1;
    }
}

fn broken_dedupe_key(target: &LinkTarget) -> String {
    match target {
        LinkTarget::Entry(raw) => {
            let decoded = decode_percent(raw).unwrap_or_else(|| raw.clone());
            let folded: Vec<_> = decoded.split('/').map(dedupe_segment).collect();
            format!("e:{}", folded.join("/"))
        }
        LinkTarget::Short(token) => format!("s:{token}"),
        LinkTarget::Page {
            namespace,
            space,
            rest,
        } => {
            let ns = if Uuid::parse_str(namespace).is_ok() {
                namespace.clone()
            } else {
                namespace.to_lowercase()
            };
            let sp = if Uuid::parse_str(space).is_ok() {
                space.clone()
            } else {
                space.to_lowercase()
            };
            let path: Vec<_> = rest.iter().map(|s| dedupe_segment(s)).collect();
            format!("p:{ns}/{sp}/{}", path.join("/"))
        }
    }
}

fn dedupe_segment(segment: &str) -> String {
    let key_like = segment.split_once('-').is_some_and(|(p, d)| {
        !p.is_empty()
            && !d.is_empty()
            && p.bytes().all(|b| b.is_ascii_alphabetic())
            && d.bytes().all(|b| b.is_ascii_digit())
    });
    if Uuid::parse_str(segment).is_ok() || key_like {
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
    if address.query.iter().any(|(key, _)| key == "view") {
        return None;
    }
    let [namespace, space, section, rest @ ..] = address.segments.as_slice() else {
        return None;
    };
    if section != "knowledge" || rest.is_empty() {
        return None;
    }
    if rest.len() > 1 && rest.last().is_some_and(|segment| segment == "history") {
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
