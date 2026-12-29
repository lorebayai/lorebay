use std::collections::HashSet;

use crate::domain::outline_text::fit::{
    FittedPart, OUTLINE_TEXT_MAX_CHARS, OutlineMeta, PART_WAITING_MAX_CHARS,
    PART1_WAITING_MAX_CHARS, PackItem, WholeChapter, closing_waiting_line, omitted_line,
    opening_line, pack_parts,
};
use crate::domain::outline_text::marked::Marked;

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
