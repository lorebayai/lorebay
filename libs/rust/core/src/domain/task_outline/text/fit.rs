use std::collections::HashSet;
use std::mem::take;

use super::marked::Marked;

// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const OUTLINE_TEXT_MAX_CHARS: usize = 8_000;
// Bounded task_line (title 200, holder 100 + " (you)", sponsor 100, state, key) plus "\n\n".
const SINGLE_CHAPTER_TASK_LINE_RESERVE: usize = 500;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const PART1_WAITING_MAX_CHARS: usize = 6_500;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const PART_WAITING_MAX_CHARS: usize = 7_600;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const SINGLE_CHAPTER_PART1_MAX_CHARS: usize = 6_800;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const SINGLE_CHAPTER_PART_MAX_CHARS: usize = 7_600;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Section {
    Asked,
    Checked,
    Files,
    Header,
    Notes,
    Tail,
}

impl Section {
    pub const fn header(self) -> Option<&'static str> {
        match self {
            Self::Asked => Some("Asked and decided:"),
            Self::Checked => Some("Checked and found:"),
            Self::Files => Some("Files and links:"),
            Self::Notes => Some("Notes:"),
            Self::Header | Self::Tail => None,
        }
    }
}

pub(super) type WaitingMeta = (i64, String, i64, String);

pub(super) struct ChapterItem {
    pub section: Section,
    pub is_waiting: bool,
    pub rank: (i64, u8, i64, usize),
    pub text: Marked,
    pub waiting: Option<WaitingMeta>,
}

pub(super) struct WholeChapter {
    pub number: i64,
    pub heading: String,
    pub is_live: bool,
    pub items: Vec<ChapterItem>,
}

pub(super) struct OutlineMeta {
    pub revision: String,
    pub newest: bool,
    pub task_line: Marked,
    pub end_line: Option<String>,
}

pub(super) struct FittedPart {
    pub text: String,
    pub parts: usize,
}

struct PackItem {
    text: Marked,
    label_breaks: bool,
}

struct PartSlice {
    chunks: Vec<Marked>,
    remaining: usize,
    is_mid_split: bool,
}

pub(super) fn fit_whole_outline(
    meta: OutlineMeta,
    chapters: Vec<WholeChapter>,
    requested_part: usize,
) -> Option<FittedPart> {
    let mut waiting: Vec<_> = chapters
        .iter()
        .flat_map(|ch| &ch.items)
        .filter_map(|item| {
            let (ch_num, headline, at, id) = item.waiting.as_ref()?;
            let prefix = Marked::from(format!("Chapter {ch_num} · {headline}\n"));
            Some((
                *at,
                id.clone(),
                PackItem {
                    text: prefix.then(item.text.clone()),
                    label_breaks: true,
                },
            ))
        })
        .collect();
    waiting.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    if meta.newest {
        waiting.reverse();
    }
    let waiting_blocks: Vec<PackItem> = waiting.into_iter().map(|(_, _, p)| p).collect();
    let waiting_total = waiting_blocks
        .iter()
        .enumerate()
        .fold(0_usize, |acc, (i, b)| {
            acc + b.text.chars() + usize::from(i > 0) * 2
        });
    if waiting_total > PART1_WAITING_MAX_CHARS && !waiting_blocks.is_empty() {
        return fit_waiting_parts(&meta, &chapters, &waiting_blocks, requested_part);
    }
    let single = fit_single_whole(&meta, &chapters);
    if single.chars() > OUTLINE_TEXT_MAX_CHARS && !waiting_blocks.is_empty() {
        return fit_waiting_parts(&meta, &chapters, &waiting_blocks, requested_part);
    }
    (requested_part == 1).then_some(FittedPart {
        text: single.written(),
        parts: 1,
    })
}

pub(super) fn fit_single_chapter(
    meta: OutlineMeta,
    mut chapter: WholeChapter,
    requested_part: usize,
) -> Option<FittedPart> {
    let mut active = None;
    for item in &mut chapter.items {
        if active != Some(item.section) {
            active = Some(item.section);
            if let Some(hdr) = item.section.header() {
                item.text = Marked::from(format!("{hdr}\n")).then(take(&mut item.text));
            }
        }
    }
    if let Some(full) = single_chapter_if_fits(&meta, &chapter) {
        return (requested_part == 1).then_some(FittedPart {
            text: full,
            parts: 1,
        });
    }
    let pack_items: Vec<PackItem> = chapter
        .items
        .into_iter()
        .map(|i| PackItem {
            text: i.text,
            label_breaks: i.is_waiting,
        })
        .collect();
    let parts = pack_parts(
        &pack_items,
        SINGLE_CHAPTER_PART1_MAX_CHARS,
        SINGLE_CHAPTER_PART_MAX_CHARS,
    );
    let slice = parts.get(requested_part.checked_sub(1)?)?;
    let total = parts.len();
    let mut out = vec![Marked::from(opening_line(
        &meta.revision,
        requested_part,
        total,
        meta.newest,
    ))];
    if requested_part == 1 {
        out.extend([meta.task_line, chapter.heading.into()]);
    }
    out.extend(slice.chunks.iter().cloned());
    if requested_part < total {
        let newest = if meta.newest { " (newest first)" } else { "" };
        out.push(Marked::from(format!(
            "ask for chapter {}, part {} of revision {}{newest}",
            chapter.number,
            requested_part + 1,
            meta.revision
        )));
    }
    Some(FittedPart {
        text: Marked::join(out, "\n\n").written(),
        parts: total,
    })
}

fn single_chapter_if_fits(meta: &OutlineMeta, chapter: &WholeChapter) -> Option<String> {
    let mut body = vec![Marked::from(chapter.heading.as_str())];
    body.extend(chapter.items.iter().map(|i| i.text.clone()));
    let body_text = Marked::join(body, "\n\n");
    if body_text.chars() > OUTLINE_TEXT_MAX_CHARS - SINGLE_CHAPTER_TASK_LINE_RESERVE {
        return None;
    }
    Some(Marked::join([meta.task_line.clone(), body_text], "\n\n").written())
}

fn fit_single_whole(meta: &OutlineMeta, chapters: &[WholeChapter]) -> Marked {
    let full = render_whole(meta, chapters, &[]);
    if full.chars() <= OUTLINE_TEXT_MAX_CHARS {
        return full;
    }
    let mut droppable: Vec<_> = chapters
        .iter()
        .enumerate()
        .flat_map(|(ch_idx, ch)| {
            ch.items
                .iter()
                .enumerate()
                .filter(|(_, item)| !item.is_waiting)
                .map(move |(item_idx, item)| (item.rank, ch_idx, item_idx))
        })
        .collect();
    droppable.sort_by_key(|&(rank, ch_idx, item_idx)| (rank, ch_idx, item_idx));
    let (mut lo, mut hi) = (1_usize, droppable.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if render_whole(meta, chapters, &droppable[..mid]).chars() <= OUTLINE_TEXT_MAX_CHARS {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    render_whole(meta, chapters, &droppable[..lo.min(droppable.len())])
}

type OmittedEntry = ((i64, u8, i64, usize), usize, usize);

fn render_whole(
    meta: &OutlineMeta,
    chapters: &[WholeChapter],
    omitted_slice: &[OmittedEntry],
) -> Marked {
    let omitted: HashSet<(usize, usize)> = omitted_slice.iter().map(|&(_, c, i)| (c, i)).collect();
    let mut sections = vec![meta.task_line.clone()];
    if !omitted_slice.is_empty()
        && let Some(newest_ch) = omitted_slice.iter().map(|((ch, _, _, _), _, _)| *ch).max()
    {
        sections.push(omitted_line(omitted_slice.len(), newest_ch).into());
    }
    for (ch_idx, ch) in chapters.iter().enumerate() {
        let mut lines = Vec::new();
        let mut active = None;
        for (item_idx, item) in ch.items.iter().enumerate() {
            if omitted.contains(&(ch_idx, item_idx)) {
                continue;
            }
            if active != Some(item.section) {
                active = Some(item.section);
                if let Some(hdr) = item.section.header() {
                    lines.push(hdr.into());
                }
            }
            lines.push(item.text.clone());
        }
        if !ch.is_live && lines.is_empty() {
            continue;
        }
        lines.insert(0, ch.heading.as_str().into());
        sections.push(Marked::join(lines, "\n"));
    }
    sections.extend(meta.end_line.clone().map(Marked::from));
    Marked::join(sections, "\n\n")
}

fn fit_waiting_parts(
    meta: &OutlineMeta,
    chapters: &[WholeChapter],
    waiting: &[PackItem],
    requested_part: usize,
) -> Option<FittedPart> {
    let parts = pack_parts(waiting, PART1_WAITING_MAX_CHARS, PART_WAITING_MAX_CHARS);
    let total = parts.len();
    let slice = parts.get(requested_part.checked_sub(1)?)?;
    let mut sections = vec![Marked::from(opening_line(
        &meta.revision,
        requested_part,
        total,
        meta.newest,
    ))];
    if requested_part == 1 {
        let live_heading = chapters
            .iter()
            .find(|c| c.is_live)
            .or_else(|| chapters.last())
            .map(|c| c.heading.clone())
            .unwrap_or_default();
        sections.extend([meta.task_line.clone(), live_heading.into()]);
        let count: usize = chapters
            .iter()
            .map(|c| c.items.iter().filter(|i| !i.is_waiting).count())
            .sum();
        if let Some(ch) = chapters
            .iter()
            .filter(|c| c.items.iter().any(|i| !i.is_waiting))
            .map(|c| c.number)
            .max()
            .filter(|_| count > 0)
        {
            sections.push(omitted_line(count, ch).into());
        }
    }
    sections.extend(slice.chunks.iter().cloned());
    if requested_part == 1 {
        sections.extend(meta.end_line.clone().map(Marked::from));
    }
    if requested_part < total {
        let closing = closing_waiting_line(slice, requested_part + 1, &meta.revision, meta.newest);
        sections.push(closing.into());
    }
    Some(FittedPart {
        text: Marked::join(sections, "\n\n").written(),
        parts: total,
    })
}

fn pack_parts(items: &[PackItem], part1_max: usize, part_n_max: usize) -> Vec<PartSlice> {
    let mut raw: Vec<(Vec<Marked>, usize, bool)> = Vec::new();
    let mut current: Vec<Marked> = Vec::new();
    let (mut used, mut processed) = (0_usize, 0_usize);
    for item in items {
        let is_part1 = raw.is_empty();
        let limit = if is_part1 { part1_max } else { part_n_max };
        let chars = item.text.chars();
        if chars > part_n_max {
            if !current.is_empty() || is_part1 {
                raw.push((take(&mut current), processed, false));
                used = 0;
            }
            let chunks = split_pack_item(item, part_n_max);
            let last = chunks.len().saturating_sub(1);
            for (idx, chunk) in chunks.into_iter().enumerate() {
                let mid = idx < last;
                raw.push((vec![chunk], processed + usize::from(!mid), mid));
            }
            processed += 1;
            continue;
        }
        let sep = usize::from(!current.is_empty()) * 2;
        if used + sep + chars <= limit {
            used += sep + chars;
        } else {
            raw.push((take(&mut current), processed, false));
            used = chars;
        }
        current.push(item.text.clone());
        processed += 1;
    }
    if !current.is_empty() || raw.is_empty() {
        raw.push((current, processed, false));
    }
    raw.into_iter()
        .map(|(chunks, done, is_mid_split)| PartSlice {
            chunks,
            remaining: items.len().saturating_sub(done),
            is_mid_split,
        })
        .collect()
}

fn split_pack_item(item: &PackItem, max_chars: usize) -> Vec<Marked> {
    let (cont_note, cont_head) = if item.label_breaks {
        (
            "\n(continued in next part)",
            "(continued from previous part)\n",
        )
    } else {
        ("", "")
    };
    let reserve = cont_note.chars().count().max(cont_head.chars().count()) + 1;
    let chunk_cap = max_chars.saturating_sub(reserve * 2).max(1);
    let mut rest = item.text.clone();
    let mut chunks = Vec::new();
    while rest.chars() > chunk_cap {
        let (head, tail) = rest.split_at_line_end(chunk_cap);
        chunks.push(head);
        rest = tail;
    }
    chunks.push(rest);
    let last = chunks.len() - 1;
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, chunk)| {
            let head = if i > 0 { cont_head } else { "" };
            let tail = if i < last { cont_note } else { "" };
            Marked::from(head).then(chunk).then(tail)
        })
        .collect()
}

fn omitted_line(count: usize, newest_ch: i64) -> String {
    let noun = if count == 1 {
        "older object"
    } else {
        "older objects"
    };
    format!("{count} {noun} omitted · ask for chapter {newest_ch}")
}

fn opening_line(revision: &str, part: usize, total: usize, newest: bool) -> String {
    let suffix = if newest { " · newest first" } else { "" };
    format!("revision {revision} · part {part} of {total}{suffix}")
}

fn closing_waiting_line(slice: &PartSlice, next: usize, revision: &str, newest: bool) -> String {
    let newest = if newest { " (newest first)" } else { "" };
    if slice.is_mid_split {
        return format!(
            "waiting record continues · ask for part {next} of revision {revision}{newest} before acting"
        );
    }
    let noun = if slice.remaining == 1 {
        "waiting record follows"
    } else {
        "waiting records follow"
    };
    format!(
        "{} {noun} · ask for part {next} of revision {revision}{newest} before acting",
        slice.remaining
    )
}
