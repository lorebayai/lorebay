use super::marked::Marked;
use std::mem::take;

// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(in crate::domain) const OUTLINE_TEXT_MAX_CHARS: usize = 8_000;
// Bounded task_line (title 200, holder 100 + " (you)", sponsor 100, state, key) plus "\n\n".
const SINGLE_CHAPTER_TASK_LINE_RESERVE: usize = 500;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(in crate::domain) const PART1_WAITING_MAX_CHARS: usize = 6_500;
// Every server must cut and paginate identically so shared revision numbers stay valid.
pub(in crate::domain) const PART_WAITING_MAX_CHARS: usize = 7_600;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const SINGLE_CHAPTER_PART1_MAX_CHARS: usize = 6_800;
// Every server must cut and paginate identically so shared revision numbers stay valid.
const SINGLE_CHAPTER_PART_MAX_CHARS: usize = 7_600;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::domain) enum Section {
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

pub(in crate::domain) type WaitingMeta = (i64, String, i64, String);

pub(in crate::domain) struct ChapterItem {
    pub section: Section,
    pub is_waiting: bool,
    pub rank: (i64, u8, i64, usize),
    pub text: Marked,
    pub waiting: Option<WaitingMeta>,
}

pub(in crate::domain) struct WholeChapter {
    pub number: i64,
    pub heading: String,
    pub is_live: bool,
    pub items: Vec<ChapterItem>,
}

pub(in crate::domain) struct OutlineMeta {
    pub revision: String,
    pub newest: bool,
    pub task_line: Marked,
    pub end_line: Option<String>,
}

pub(in crate::domain) struct FittedPart {
    pub text: String,
    pub parts: usize,
}

pub(in crate::domain) struct PackItem {
    pub text: Marked,
    pub label_breaks: bool,
}

pub(in crate::domain) struct PartSlice {
    pub chunks: Vec<Marked>,
    pub remaining: usize,
    pub is_mid_split: bool,
}

pub(in crate::domain) fn fit_single_chapter(
    meta: OutlineMeta,
    mut chapter: WholeChapter,
    requested_part: usize,
    subject: &str,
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
            "ask for {subject} {}, part {} of revision {}{newest}",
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

pub(in crate::domain) fn pack_parts(
    items: &[PackItem],
    part1_max: usize,
    part_n_max: usize,
) -> Vec<PartSlice> {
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

pub(in crate::domain) fn omitted_line(count: usize, newest_ch: i64) -> String {
    let noun = if count == 1 {
        "older object"
    } else {
        "older objects"
    };
    format!("{count} {noun} omitted · ask for chapter {newest_ch}")
}

pub(in crate::domain) fn opening_line(
    revision: &str,
    part: usize,
    total: usize,
    newest: bool,
) -> String {
    let suffix = if newest { " · newest first" } else { "" };
    format!("revision {revision} · part {part} of {total}{suffix}")
}

pub(in crate::domain) fn closing_waiting_line(
    slice: &PartSlice,
    next: usize,
    revision: &str,
    newest: bool,
) -> String {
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
