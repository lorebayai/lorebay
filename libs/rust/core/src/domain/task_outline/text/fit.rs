use std::collections::HashSet;
use std::mem::take;

// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const OUTLINE_TEXT_MAX_CHARS: usize = 8_000;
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
    pub text: String,
    pub canonical_len: usize,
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
    pub task_line: String,
    pub end_line: Option<String>,
}

pub(super) struct FittedPart {
    pub text: String,
    pub parts: usize,
}

struct PackItem {
    text: String,
    canonical_len: usize,
    label_breaks: bool,
}

struct PartSlice {
    chunks: Vec<String>,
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
            let prefix = format!("Chapter {ch_num} · {headline}\n");
            let canon = prefix.chars().count() + item.canonical_len;
            Some((
                *at,
                id.clone(),
                PackItem {
                    text: format!("{prefix}{}", item.text),
                    canonical_len: canon,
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
            acc + b.canonical_len + usize::from(i > 0) * 2
        });
    if waiting_total > PART1_WAITING_MAX_CHARS && !waiting_blocks.is_empty() {
        return fit_waiting_parts(&meta, &chapters, &waiting_blocks, requested_part);
    }
    let (single_text, single_worst) = fit_single_whole(&meta, &chapters);
    if single_text.chars().count().max(single_worst) > OUTLINE_TEXT_MAX_CHARS
        && !waiting_blocks.is_empty()
    {
        return fit_waiting_parts(&meta, &chapters, &waiting_blocks, requested_part);
    }
    (requested_part == 1).then_some(FittedPart {
        text: single_text,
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
                let prefix = format!("{hdr}\n");
                item.canonical_len += prefix.chars().count();
                item.text = format!("{prefix}{}", item.text);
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
            canonical_len: i.canonical_len,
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
    let mut out = vec![opening_line(
        &meta.revision,
        requested_part,
        total,
        meta.newest,
    )];
    if requested_part == 1 {
        out.extend([meta.task_line, chapter.heading]);
    }
    out.extend(slice.chunks.iter().cloned());
    if requested_part < total {
        let newest = if meta.newest { " (newest first)" } else { "" };
        out.push(format!(
            "ask for chapter {}, part {} of revision {}{newest}",
            chapter.number,
            requested_part + 1,
            meta.revision
        ));
    }
    Some(FittedPart {
        text: out.join("\n\n"),
        parts: total,
    })
}

fn single_chapter_if_fits(meta: &OutlineMeta, chapter: &WholeChapter) -> Option<String> {
    let mut sections = vec![meta.task_line.clone(), chapter.heading.clone()];
    sections.extend(chapter.items.iter().map(|i| i.text.clone()));
    let full = sections.join("\n\n");
    let worst = meta.task_line.chars().count()
        + 2
        + chapter.heading.chars().count()
        + chapter
            .items
            .iter()
            .map(|i| 2 + i.canonical_len)
            .sum::<usize>();
    (full.chars().count().max(worst) <= OUTLINE_TEXT_MAX_CHARS).then_some(full)
}

fn fit_single_whole(meta: &OutlineMeta, chapters: &[WholeChapter]) -> (String, usize) {
    let full = render_whole(meta, chapters, &[]);
    if full.0.chars().count().max(full.1) <= OUTLINE_TEXT_MAX_CHARS {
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
        let (text, worst) = render_whole(meta, chapters, &droppable[..mid]);
        if text.chars().count().max(worst) <= OUTLINE_TEXT_MAX_CHARS {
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
) -> (String, usize) {
    let omitted: HashSet<(usize, usize)> = omitted_slice.iter().map(|&(_, c, i)| (c, i)).collect();
    let mut sections = vec![meta.task_line.clone()];
    let mut worst_delta = 0_usize;
    if !omitted_slice.is_empty()
        && let Some(newest_ch) = omitted_slice.iter().map(|((ch, _, _, _), _, _)| *ch).max()
    {
        sections.push(omitted_line(omitted_slice.len(), newest_ch));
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
                    lines.push(hdr.to_owned());
                }
            }
            worst_delta += item.canonical_len.saturating_sub(item.text.chars().count());
            lines.push(item.text.clone());
        }
        if !ch.is_live && lines.is_empty() {
            continue;
        }
        sections.push(if lines.is_empty() {
            ch.heading.clone()
        } else {
            format!("{}\n{}", ch.heading, lines.join("\n"))
        });
    }
    sections.extend(meta.end_line.clone());
    let text = sections.join("\n\n");
    let worst = text.chars().count() + worst_delta;
    (text, worst)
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
    let mut sections = vec![opening_line(
        &meta.revision,
        requested_part,
        total,
        meta.newest,
    )];
    if requested_part == 1 {
        let live_heading = chapters
            .iter()
            .find(|c| c.is_live)
            .or_else(|| chapters.last())
            .map(|c| c.heading.clone())
            .unwrap_or_default();
        sections.extend([meta.task_line.clone(), live_heading]);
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
            sections.push(omitted_line(count, ch));
        }
    }
    sections.extend(slice.chunks.iter().cloned());
    if requested_part == 1 {
        sections.extend(meta.end_line.clone());
    }
    if requested_part < total {
        sections.push(closing_waiting_line(
            slice,
            requested_part + 1,
            &meta.revision,
            meta.newest,
        ));
    }
    Some(FittedPart {
        text: sections.join("\n\n"),
        parts: total,
    })
}

fn pack_parts(items: &[PackItem], part1_max: usize, part_n_max: usize) -> Vec<PartSlice> {
    let mut raw: Vec<(Vec<String>, usize, bool)> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let (mut used, mut processed) = (0_usize, 0_usize);
    for item in items {
        let is_part1 = raw.is_empty();
        let limit = if is_part1 { part1_max } else { part_n_max };
        if item.canonical_len > part_n_max {
            if !current.is_empty() || is_part1 {
                raw.push((take(&mut current), processed, false));
                used = 0;
            }
            let chunks = split_oversized_text(&item.text, part_n_max, item.label_breaks);
            let last = chunks.len().saturating_sub(1);
            for (idx, chunk) in chunks.into_iter().enumerate() {
                let mid = idx < last;
                raw.push((vec![chunk], processed + usize::from(!mid), mid));
            }
            processed += 1;
            continue;
        }
        let sep = usize::from(!current.is_empty()) * 2;
        if used + sep + item.canonical_len <= limit {
            used += sep + item.canonical_len;
        } else {
            raw.push((take(&mut current), processed, false));
            used = item.canonical_len;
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

fn split_oversized_text(text: &str, max_chars: usize, label_breaks: bool) -> Vec<String> {
    let (cont_note, cont_head) = if label_breaks {
        (
            "\n(continued in next part)",
            "(continued from previous part)\n",
        )
    } else {
        ("", "")
    };
    let reserve = cont_note.chars().count().max(cont_head.chars().count()) + 1;
    let chunk_cap = max_chars.saturating_sub(reserve * 2).max(1);
    let mut chunks = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let rest_chars = rest.chars().count();
        if rest_chars <= chunk_cap && !chunks.is_empty() {
            chunks.push(format!("{cont_head}{rest}"));
            break;
        }
        let cap = if rest_chars <= chunk_cap {
            (rest_chars / 2).max(1)
        } else {
            chunk_cap
        };
        let (head, tail) = rest.split_at(find_split_byte(rest, cap));
        chunks.push(if chunks.is_empty() {
            format!("{head}{cont_note}")
        } else {
            format!("{cont_head}{head}{cont_note}")
        });
        rest = tail;
    }
    chunks
}

fn find_split_byte(text: &str, max_chars: usize) -> usize {
    let (mut last_byte, mut after_newline) = (0_usize, None);
    for (count, (idx, ch)) in text.char_indices().enumerate() {
        if count >= max_chars {
            break;
        }
        last_byte = idx + ch.len_utf8();
        if ch == '\n' {
            after_newline = Some(last_byte);
        }
    }
    after_newline.unwrap_or(last_byte)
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
