use super::Read;
use super::render::{self, Cuts};
use super::text::{Loaded, Query};
use crate::domain::outline_text::fit::{
    ChapterItem, FittedPart, OUTLINE_TEXT_MAX_CHARS, OutlineMeta, PART_WAITING_MAX_CHARS,
    PART1_WAITING_MAX_CHARS, PackItem, Section, WholeChapter, closing_waiting_line,
    fit_single_chapter, opening_line, pack_parts,
};
use crate::domain::outline_text::marked::Marked;
use crate::domain::outline_text::render::AgentForms;
use crate::domain::person_request_list::RequestWords;

pub(super) fn fit(
    read: &Read<'_>,
    data: &Loaded,
    query: &Query,
    forms: AgentForms<'_>,
    revision: &str,
) -> Option<FittedPart> {
    if query.chapter.is_some() || query.round.is_some() {
        return fit_selected(data, query, forms, revision);
    }
    let waiting = render::waiting(data, forms, query.newest);
    let total = Marked::join(waiting.iter().cloned(), "\n\n").chars();
    if total <= PART1_WAITING_MAX_CHARS {
        if query.part != 1 {
            return None;
        }
        let requests = waiting_section(waiting);
        let body = fit_body(
            read,
            data,
            query,
            forms,
            (OUTLINE_TEXT_MAX_CHARS.saturating_sub(24), &requests),
        );
        let suffix = if query.newest {
            "\n · newest first"
        } else {
            ""
        };
        return Some(FittedPart {
            text: body.then(suffix).written(),
            parts: 1,
        });
    }
    fit_waiting(read, data, query, forms, (revision, waiting))
}

fn waiting_section(lines: Vec<Marked>) -> Marked {
    if lines.is_empty() {
        return Marked::default();
    }
    Marked::from("Waiting on people:\n").then(Marked::join(lines, "\n\n"))
}

fn fit_body(
    read: &Read<'_>,
    data: &Loaded,
    query: &Query,
    forms: AgentForms<'_>,
    (budget, waiting): (usize, &Marked),
) -> Marked {
    let render = |cuts: &Cuts| render::whole((read, data), query, forms, cuts, waiting);
    let mut cuts = Cuts::default();
    let mut body = render(&cuts);
    if body.chars() <= budget {
        return body;
    }
    cuts.tasks = true;
    body = render(&cuts);
    for _ in 0..3 {
        if body.chars() <= budget {
            return body;
        }
        cuts.rounds += 1;
        body = render(&cuts);
    }
    if body.chars() <= budget {
        return body;
    }
    if let Some(fitted) = search_cut(
        &render,
        &mut cuts,
        (render::oldest_objects(data).len(), budget),
        |c, n| c.objects = n,
    ) {
        return fitted;
    }
    if let Some(fitted) = search_cut(
        &render,
        &mut cuts,
        (data.dead_ends.len(), budget),
        |c, n| c.dead_ends = n,
    ) {
        return fitted;
    }
    cuts.check_words = true;
    body = render(&cuts);
    if body.chars() <= budget {
        return body;
    }
    if let Some(fitted) = search_cut(
        &render,
        &mut cuts,
        (data.header.goal.checks.len(), budget),
        |c, n| c.checks = n,
    ) {
        return fitted;
    }
    fit_free(data, render, cuts, budget)
}

fn search_cut(
    render: &impl Fn(&Cuts) -> Marked,
    cuts: &mut Cuts,
    (max, budget): (usize, usize),
    set: impl Fn(&mut Cuts, usize),
) -> Option<Marked> {
    if max == 0 {
        return None;
    }
    set(cuts, max);
    if render(cuts).chars() > budget {
        return None;
    }
    let (mut low, mut high) = (1, max);
    while low < high {
        let mid = low + (high - low) / 2;
        set(cuts, mid);
        if render(cuts).chars() <= budget {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    set(cuts, low);
    Some(render(cuts))
}

fn fit_free(
    data: &Loaded,
    render: impl Fn(&Cuts) -> Marked,
    mut cuts: Cuts,
    budget: usize,
) -> Marked {
    let needs = data
        .header
        .requests
        .iter()
        .filter_map(|r| match r.details.words.as_ref() {
            Some(RequestWords::BlockedGoal { needs }) => Some(needs.chars().count()),
            _ => None,
        });
    let longest = data
        .periods
        .iter()
        .flat_map(|ch| &ch.periods)
        .filter_map(|p| p.finish_reason.as_ref())
        .map(|s| s.chars().count())
        .chain(needs)
        .max()
        .unwrap_or(200)
        .max(200);
    let (mut low, mut high) = (1, longest);
    cuts.free = Some(1);
    if render(&cuts).chars() > budget {
        cuts.fold = true;
    }
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        cuts.free = Some(mid);
        if render(&cuts).chars() <= budget {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    cuts.free = Some(low);
    render(&cuts)
}

fn fit_selected(
    data: &Loaded,
    query: &Query,
    forms: AgentForms<'_>,
    revision: &str,
) -> Option<FittedPart> {
    let number = query.chapter.or(query.round)?;
    let heading = query
        .chapter
        .and_then(|n| data.chapters.get(&n))
        .map(|ch| render::chapter_heading(data, ch, 200))
        .unwrap_or_else(|| format!("Round {number}"));
    let items = render::selected(data, query, forms)
        .ok()?
        .into_iter()
        .enumerate()
        .map(|(i, text)| ChapterItem {
            section: Section::Header,
            is_waiting: true,
            rank: (number, 0, 0, i),
            text,
            waiting: None,
        })
        .collect();
    fit_single_chapter(
        OutlineMeta {
            revision: revision.into(),
            newest: query.newest,
            task_line: render::goal_line(data, forms, &Cuts::default()),
            end_line: None,
        },
        WholeChapter {
            number,
            heading,
            is_live: false,
            items,
        },
        query.part,
        if query.round.is_some() {
            "round"
        } else {
            "chapter"
        },
    )
}

fn fit_waiting(
    read: &Read<'_>,
    data: &Loaded,
    query: &Query,
    forms: AgentForms<'_>,
    (revision, waiting): (&str, Vec<Marked>),
) -> Option<FittedPart> {
    let items = waiting
        .into_iter()
        .map(|text| PackItem {
            text,
            label_breaks: true,
        })
        .collect::<Vec<_>>();
    let parts = pack_parts(&items, PART1_WAITING_MAX_CHARS, PART_WAITING_MAX_CHARS);
    let slice = parts.get(query.part.checked_sub(1)?)?;
    let mut sections = vec![Marked::from(opening_line(
        revision,
        query.part,
        parts.len(),
        query.newest,
    ))];
    let closing = (query.part < parts.len())
        .then(|| closing_waiting_line(slice, query.part + 1, revision, query.newest));
    let requests = waiting_section(slice.chunks.clone());
    let used = sections[0].chars() + closing.as_ref().map_or(0, |s| s.chars().count()) + 4;
    if query.part == 1 {
        sections.push(fit_body(
            read,
            data,
            query,
            forms,
            (OUTLINE_TEXT_MAX_CHARS.saturating_sub(used), &requests),
        ));
    }
    if query.part > 1 {
        sections.push(requests);
    }
    sections.extend(closing.map(Marked::from));
    Some(FittedPart {
        text: Marked::join(sections, "\n\n").written(),
        parts: parts.len(),
    })
}
