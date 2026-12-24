use std::collections::HashSet;
use std::mem::take;

// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const OUTLINE_TEXT_MAX_CHARS: usize = 8_000;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const PART1_WAITING_MAX_CHARS: usize = 6_500;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const PART_WAITING_MAX_CHARS: usize = 7_600;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const SINGLE_CHAPTER_PART1_MAX_CHARS: usize = 7_200;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(super) const SINGLE_CHAPTER_PART_MAX_CHARS: usize = 7_600;

pub(super) struct WaitingBlock {
    pub chapter_number: i64,
    pub chapter_headline: String,
    pub text: String,
    pub canonical_len: usize,
}

impl WaitingBlock {
    pub fn with_chapter(&self) -> String {
        format!(
            "Chapter {} · {}\n{}",
            self.chapter_number, self.chapter_headline, self.text
        )
    }

    pub fn canonical_with_chapter_len(&self) -> usize {
        format!(
            "Chapter {} · {}\n",
            self.chapter_number, self.chapter_headline
        )
        .chars()
        .count()
            + self.canonical_len
    }
}

type RankKey = (i64, u8, i64, usize);
type DroppableEntry = (RankKey, usize, usize);

pub(super) struct DroppableItem {
    pub text: String,
    pub rank: RankKey,
}

pub(super) struct WholeChapterInput {
    pub number: i64,
    pub heading: String,
    pub is_live: bool,
    pub non_waiting_items: Vec<DroppableItem>,
    pub waiting_items: Vec<String>,
}

pub(super) struct WholeOutlineInput {
    pub revision: String,
    pub newest: bool,
    pub task_line: String,
    pub live_chapter_heading: String,
    pub chapters: Vec<WholeChapterInput>,
    pub waiting_blocks: Vec<WaitingBlock>,
    pub end_line: Option<String>,
}

pub(super) struct SingleChapterInput {
    pub revision: String,
    pub chapter_number: i64,
    pub newest: bool,
    pub task_line: String,
    pub chapter_heading: String,
    pub items: Vec<ChapterBlock>,
}

pub(super) struct ChapterBlock {
    pub text: String,
    pub canonical_len: usize,
    pub is_waiting: bool,
}

pub(super) struct FittedPart {
    pub text: String,
    pub parts: usize,
}

pub(super) fn fit_whole_outline(
    input: WholeOutlineInput,
    requested_part: usize,
) -> Option<FittedPart> {
    let waiting_total: usize = join_len(
        input
            .waiting_blocks
            .iter()
            .map(WaitingBlock::canonical_with_chapter_len),
        2,
    );
    if waiting_total > PART1_WAITING_MAX_CHARS && !input.waiting_blocks.is_empty() {
        return fit_waiting_parts(&input, requested_part);
    }
    if requested_part > 1 {
        return None;
    }
    let text = fit_single_whole(&input);
    Some(FittedPart { text, parts: 1 })
}

pub(super) fn fit_single_chapter(
    input: SingleChapterInput,
    requested_part: usize,
) -> Option<FittedPart> {
    let full = render_single_chapter_full(&input);
    if full.chars().count() <= OUTLINE_TEXT_MAX_CHARS {
        return (requested_part == 1).then_some(FittedPart {
            text: full,
            parts: 1,
        });
    }
    let parts = split_single_chapter_blocks(&input.items);
    let total = parts.len();
    let idx = requested_part.checked_sub(1)?;
    let selected = parts.get(idx)?;
    let text = render_single_chapter_part(&input, selected, requested_part, total);
    Some(FittedPart { text, parts: total })
}

fn fit_single_whole(input: &WholeOutlineInput) -> String {
    let full = render_whole_chapters(input, &OmitPlan::default());
    if full.chars().count() <= OUTLINE_TEXT_MAX_CHARS {
        return full;
    }
    let mut droppable: Vec<DroppableEntry> = Vec::new();
    for (ch_idx, chapter) in input.chapters.iter().enumerate() {
        for (item_idx, item) in chapter.non_waiting_items.iter().enumerate() {
            droppable.push((item.rank, ch_idx, item_idx));
        }
    }
    droppable.sort_by_key(|&(rank, ch_idx, item_idx)| (rank, ch_idx, item_idx));
    let mut plan = OmitPlan::default();
    for ((number, _, _, _), ch_idx, item_idx) in droppable {
        plan.omitted.insert((ch_idx, item_idx));
        plan.count += 1;
        plan.newest_chapter = Some(plan.newest_chapter.map_or(number, |prev| prev.max(number)));
        let candidate = render_whole_chapters(input, &plan);
        if candidate.chars().count() <= OUTLINE_TEXT_MAX_CHARS {
            return candidate;
        }
    }
    render_whole_chapters(input, &plan)
}

#[derive(Default)]
struct OmitPlan {
    omitted: HashSet<(usize, usize)>,
    count: usize,
    newest_chapter: Option<i64>,
}

fn render_whole_chapters(input: &WholeOutlineInput, plan: &OmitPlan) -> String {
    let mut sections = vec![input.task_line.clone()];
    if let Some(newest_ch) = plan.newest_chapter.filter(|_| plan.count > 0) {
        let noun = if plan.count == 1 {
            "older object"
        } else {
            "older objects"
        };
        sections.push(format!(
            "{} {noun} omitted · ask for chapter {newest_ch}",
            plan.count
        ));
    }
    for (ch_idx, chapter) in input.chapters.iter().enumerate() {
        let mut lines: Vec<String> = chapter
            .non_waiting_items
            .iter()
            .enumerate()
            .filter(|(idx, _)| !plan.omitted.contains(&(ch_idx, *idx)))
            .map(|(_, item)| item.text.clone())
            .collect();
        lines.extend(chapter.waiting_items.iter().cloned());
        if !chapter.is_live && lines.is_empty() {
            continue;
        }
        let mut chapter_block = vec![chapter.heading.clone()];
        chapter_block.extend(lines);
        sections.push(chapter_block.join("\n"));
    }
    if let Some(end_line) = &input.end_line {
        sections.push(end_line.clone());
    }
    sections.join("\n\n")
}

struct PartSlice {
    chunks: Vec<String>,
    remaining_records: usize,
    is_mid_split: bool,
}

fn fit_waiting_parts(input: &WholeOutlineInput, requested_part: usize) -> Option<FittedPart> {
    let parts = partition_waiting_blocks(&input.waiting_blocks);
    let total = parts.len();
    let idx = requested_part.checked_sub(1)?;
    let slice = parts.get(idx)?;
    let mut sections = vec![opening_line(
        &input.revision,
        requested_part,
        total,
        input.newest,
    )];
    if requested_part == 1 {
        sections.push(input.task_line.clone());
        sections.push(input.live_chapter_heading.clone());
        if let Some(omitted) = whole_omitted_line(&input.chapters) {
            sections.push(omitted);
        }
    }
    sections.extend(slice.chunks.iter().cloned());
    if requested_part == 1
        && let Some(end_line) = &input.end_line
    {
        sections.push(end_line.clone());
    }
    if requested_part < total {
        sections.push(closing_waiting_line(
            slice,
            requested_part + 1,
            &input.revision,
            input.newest,
        ));
    }
    Some(FittedPart {
        text: sections.join("\n\n"),
        parts: total,
    })
}

fn whole_omitted_line(chapters: &[WholeChapterInput]) -> Option<String> {
    let mut count = 0_usize;
    let mut newest: Option<i64> = None;
    for ch in chapters {
        if !ch.non_waiting_items.is_empty() {
            count += ch.non_waiting_items.len();
            newest = Some(newest.map_or(ch.number, |prev| prev.max(ch.number)));
        }
    }
    let newest = newest.filter(|_| count > 0)?;
    let noun = if count == 1 {
        "older object"
    } else {
        "older objects"
    };
    Some(format!("{count} {noun} omitted · ask for chapter {newest}"))
}

fn partition_waiting_blocks(blocks: &[WaitingBlock]) -> Vec<PartSlice> {
    let mut raw_parts: Vec<(Vec<String>, usize, bool)> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut used = 0_usize;
    let mut part_index = 1_usize;
    let mut processed = 0_usize;
    for block in blocks {
        let limit = if part_index == 1 {
            PART1_WAITING_MAX_CHARS
        } else {
            PART_WAITING_MAX_CHARS
        };
        let canonical = block.canonical_with_chapter_len();
        let full = block.with_chapter();
        if canonical > PART_WAITING_MAX_CHARS {
            if !current.is_empty() || part_index == 1 {
                raw_parts.push((take(&mut current), processed, false));
                part_index += 1;
                used = 0;
            }
            let chunks = split_oversized_text(&full, PART_WAITING_MAX_CHARS, true);
            let last_chunk_idx = chunks.len().saturating_sub(1);
            for (c_idx, chunk) in chunks.into_iter().enumerate() {
                let mid = c_idx < last_chunk_idx;
                let done_here = if mid { processed } else { processed + 1 };
                raw_parts.push((vec![chunk], done_here, mid));
                part_index += 1;
            }
            processed += 1;
            continue;
        }
        let sep = usize::from(!current.is_empty()) * 2;
        if used + sep + canonical <= limit {
            used += sep + canonical;
            current.push(full);
        } else {
            raw_parts.push((take(&mut current), processed, false));
            part_index += 1;
            used = canonical;
            current.push(full);
        }
        processed += 1;
    }
    if !current.is_empty() {
        raw_parts.push((current, processed, false));
    }
    let total_blocks = blocks.len();
    raw_parts
        .into_iter()
        .map(|(chunks, done_count, is_mid_split)| PartSlice {
            chunks,
            remaining_records: total_blocks.saturating_sub(done_count),
            is_mid_split,
        })
        .collect()
}

fn split_oversized_text(text: &str, max_chars: usize, label_breaks: bool) -> Vec<String> {
    let cont_note = if label_breaks {
        "\n(continued in next part)"
    } else {
        ""
    };
    let cont_head = if label_breaks {
        "(continued from previous part)\n"
    } else {
        ""
    };
    let reserve = cont_note.chars().count().max(cont_head.chars().count()) + 1;
    let chunk_cap = max_chars.saturating_sub(reserve * 2).max(1);
    let mut chunks = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if rest.chars().count() <= chunk_cap {
            let chunk = if chunks.is_empty() {
                rest.to_owned()
            } else {
                format!("{cont_head}{rest}")
            };
            chunks.push(chunk);
            break;
        }
        let split_at = find_split_byte(rest, chunk_cap);
        let (head, tail) = rest.split_at(split_at);
        let chunk = if chunks.is_empty() {
            format!("{head}{cont_note}")
        } else {
            format!("{cont_head}{head}{cont_note}")
        };
        chunks.push(chunk);
        rest = tail.strip_prefix('\n').unwrap_or(tail);
    }
    chunks
}

fn find_split_byte(text: &str, max_chars: usize) -> usize {
    let mut last_byte = 0_usize;
    let mut last_newline = None;
    for (count, (idx, ch)) in text.char_indices().enumerate() {
        if count >= max_chars {
            break;
        }
        if ch == '\n' {
            last_newline = Some(idx);
        }
        last_byte = idx + ch.len_utf8();
    }
    last_newline.filter(|&pos| pos > 0).unwrap_or(last_byte)
}

fn render_single_chapter_full(input: &SingleChapterInput) -> String {
    let mut sections = vec![input.task_line.clone(), input.chapter_heading.clone()];
    for item in &input.items {
        sections.push(item.text.clone());
    }
    sections.join("\n\n")
}

fn split_single_chapter_blocks(items: &[ChapterBlock]) -> Vec<Vec<String>> {
    let mut parts: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut used = 0_usize;
    for item in items {
        let limit = if parts.is_empty() {
            SINGLE_CHAPTER_PART1_MAX_CHARS
        } else {
            SINGLE_CHAPTER_PART_MAX_CHARS
        };
        let len = item.canonical_len;
        if len > SINGLE_CHAPTER_PART_MAX_CHARS {
            if !current.is_empty() {
                parts.push(take(&mut current));
                used = 0;
            }
            for chunk in
                split_oversized_text(&item.text, SINGLE_CHAPTER_PART_MAX_CHARS, item.is_waiting)
            {
                parts.push(vec![chunk]);
            }
            continue;
        }
        let sep = usize::from(!current.is_empty()) * 2;
        if used + sep + len <= limit {
            used += sep + len;
            current.push(item.text.clone());
        } else {
            parts.push(take(&mut current));
            used = len;
            current.push(item.text.clone());
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    if parts.is_empty() {
        parts.push(Vec::new());
    }
    parts
}

fn render_single_chapter_part(
    input: &SingleChapterInput,
    chunks: &[String],
    part: usize,
    total: usize,
) -> String {
    let mut sections = vec![opening_line(&input.revision, part, total, input.newest)];
    if part == 1 {
        sections.push(input.task_line.clone());
        sections.push(input.chapter_heading.clone());
    }
    sections.extend(chunks.iter().cloned());
    if part < total {
        let newest = if input.newest { " (newest first)" } else { "" };
        sections.push(format!(
            "ask for chapter {}, part {} of revision {}{newest}",
            input.chapter_number,
            part + 1,
            input.revision
        ));
    }
    sections.join("\n\n")
}

fn opening_line(revision: &str, part: usize, total: usize, newest: bool) -> String {
    if newest {
        format!("revision {revision} · part {part} of {total} · newest first")
    } else {
        format!("revision {revision} · part {part} of {total}")
    }
}

fn closing_waiting_line(
    slice: &PartSlice,
    next_part: usize,
    revision: &str,
    newest: bool,
) -> String {
    let newest = if newest { " (newest first)" } else { "" };
    if slice.is_mid_split {
        return format!(
            "waiting record continues · ask for part {next_part} of revision {revision}{newest} before acting"
        );
    }
    let noun = if slice.remaining_records == 1 {
        "waiting record follows"
    } else {
        "waiting records follow"
    };
    format!(
        "{} {noun} · ask for part {next_part} of revision {revision}{newest} before acting",
        slice.remaining_records
    )
}

fn join_len(lengths: impl Iterator<Item = usize>, sep: usize) -> usize {
    let mut total = 0_usize;
    let mut first = true;
    for len in lengths {
        if !first {
            total += sep;
        }
        total += len;
        first = false;
    }
    total
}
