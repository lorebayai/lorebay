use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::super::records::Records;
use super::super::{Chapter, TaskOutlineChapterState, TaskOutlineContent as Content};
use super::fit::{ChapterBlock, DroppableItem, WaitingBlock, WholeChapterInput};
use crate::domain::agent_waiting::generic_waiting_sentence;
use crate::domain::format_count;
use crate::domain::person_request_list::RequestWords;
use crate::entity::space_task;
use crate::repository::OutlineChildRow;
use crate::{
    AgentFileRole, Checkpoint, DecisionItem, KnowledgeProposal, OpenNote, OpenNoteKind,
    PersonRequest, PersonRequestStatus, SpaceFileSummary, TaskResult, TaskResultVersion, TaskState,
    TaskSummary, TaskVerdict, VerifiedActorKind, VerifiedItem, VerifiedOutcome, encode_task_id,
};

const BOUNDED_NAME_CHARS: usize = 100;
const BOUNDED_TITLE_CHARS: usize = 200;
// Every server must cut and shorten identically so shared revision numbers stay valid.
const WHOLE_DECISION_MAX_CHARS: usize = 2_000;

pub(super) struct RenderInput<'a> {
    pub chapters: &'a [Chapter],
    pub checkpoints: &'a HashMap<Uuid, Checkpoint>,
    pub records: &'a Records,
    pub children_meta: &'a HashMap<Uuid, OutlineChildRow>,
    pub child_checkpoints: &'a HashMap<Uuid, Vec<(String, i64)>>,
    pub waits: &'a [PersonRequest],
    pub proposals: &'a [PersonRequest],
    pub draft: Option<&'a TaskResult>,
    pub draft_author: Option<&'a (String, String)>,
    pub waiting_children: &'a [TaskSummary],
    pub shared_waiting: &'a [(Uuid, i64, String)],
    pub is_shared_channel: bool,
    pub web_base: &'a str,
    pub tenant_slug: &'a str,
    pub space_slug: &'a str,
    pub viewer_agent_id: Option<&'a str>,
    pub newest: bool,
    pub whole_outline: bool,
}

pub(super) struct RenderedChapter {
    pub number: i64,
    pub name_with_counts: String,
    pub heading_line: String,
    pub state: TaskOutlineChapterState,
    pub whole_input: WholeChapterInput,
    pub single_blocks: Vec<ChapterBlock>,
}

pub(super) fn format_task_line(
    summary: &TaskSummary,
    state: TaskState,
    viewer_agent_id: Option<&str>,
) -> String {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    let state_word = task_state_word(state);
    let agent_name = summary
        .holder
        .as_deref()
        .or(summary.agent_name.as_deref())
        .map(|name| {
            let agent_id = summary.holder_id.as_deref().or(summary.agent_id.as_deref());
            mark_agent(
                &truncate_chars(name, BOUNDED_NAME_CHARS),
                agent_id,
                viewer_agent_id,
            )
        });
    let sponsor = truncate_chars(&summary.person, BOUNDED_NAME_CHARS);
    match agent_name {
        Some(agent) => format!(
            "{} · {title} · {state_word} · {agent} · for {sponsor}",
            summary.key
        ),
        None => format!("{} · {title} · {state_word} · for {sponsor}", summary.key),
    }
}

pub(super) fn format_end_line(summary: &TaskSummary, task: &space_task::Model) -> Option<String> {
    match summary.state {
        TaskState::Done => {
            let time = task
                .ended_at
                .map(|at| format!(" · {}", format_utc_time(at.timestamp_millis())))
                .unwrap_or_default();
            Some(format!("Ended: Done · v{}{time}", task.result_version))
        }
        TaskState::Failed => {
            let reason = summary
                .state_reason
                .as_deref()
                .map(|r| format!(" · {r}"))
                .unwrap_or_default();
            Some(format!("Ended: Failed{reason}"))
        }
        TaskState::Canceled => {
            let reason = summary
                .state_reason
                .as_deref()
                .map(|r| format!(" · {r}"))
                .unwrap_or_default();
            Some(format!("Ended: Canceled{reason}"))
        }
        _ => None,
    }
}

pub(super) fn render_waiting_blocks(input: &RenderInput<'_>) -> Vec<WaitingBlock> {
    if input.is_shared_channel {
        return render_shared_waiting_blocks(input);
    }
    let mut requests: Vec<&PersonRequest> = input.waits.iter().chain(input.proposals).collect();
    requests.sort_by(|a, b| {
        (a.details.created_at, a.details.id.as_str())
            .cmp(&(b.details.created_at, b.details.id.as_str()))
    });
    if input.newest {
        requests.reverse();
    }
    requests
        .into_iter()
        .filter_map(|req| render_direct_waiting_block(input, req))
        .collect()
}

fn render_shared_waiting_blocks(input: &RenderInput<'_>) -> Vec<WaitingBlock> {
    let mut items: Vec<_> = input.shared_waiting.iter().collect();
    items.sort_by_key(|(id, at, _)| (*at, *id));
    if input.newest {
        items.reverse();
    }
    items
        .into_iter()
        .filter_map(|(id, at, key)| {
            let ch = chapter_for_time(input.chapters, *at)?;
            let (_, line) = generic_waiting_sentence(
                input.web_base,
                input.tenant_slug,
                Some(input.space_slug),
                &id.to_string(),
                Some(key),
            );
            let len = line.chars().count();
            Some(WaitingBlock {
                chapter_number: ch.heading.number,
                chapter_headline: chapter_base_name(ch),
                text: line,
                canonical_len: len,
            })
        })
        .collect()
}

fn render_direct_waiting_block(
    input: &RenderInput<'_>,
    req: &PersonRequest,
) -> Option<WaitingBlock> {
    let ch = chapter_for_time(input.chapters, req.details.created_at)?;
    let (text, canonical_len) = with_canonical_len(input.viewer_agent_id, |viewer| {
        if req.details.kind == "proposal" {
            format_proposal_batch_whole(req, viewer)
        } else {
            format_waiting_request_whole(req, viewer)
        }
    });
    Some(WaitingBlock {
        chapter_number: ch.heading.number,
        chapter_headline: chapter_base_name(ch),
        text,
        canonical_len,
    })
}

fn with_canonical_len(
    viewer_agent_id: Option<&str>,
    render: impl Fn(Option<&str>) -> String,
) -> (String, usize) {
    let text = render(viewer_agent_id);
    let canonical_len = if viewer_agent_id.is_some() {
        render(None).chars().count()
    } else {
        text.chars().count()
    };
    (text, canonical_len)
}

pub(super) fn render_chapters(input: &RenderInput<'_>) -> Vec<RenderedChapter> {
    let placements = ResultPlacements::collect(input.records);
    let mut chapters: Vec<&Chapter> = input.chapters.iter().collect();
    if input.newest {
        chapters.reverse();
    }
    chapters
        .into_iter()
        .map(|ch| render_one_chapter(input, ch, &placements))
        .collect()
}

struct ResultPlacements<'a> {
    result_chapter: HashMap<i64, (i64, &'a str, &'a str)>,
    decisions: HashMap<i64, Vec<(usize, String, &'a DecisionItem)>>,
    notes: HashMap<i64, Vec<(usize, String, &'a OpenNote)>>,
    checks: HashMap<i64, Vec<(i64, Uuid, &'a VerifiedItem)>>,
}

impl<'a> ResultPlacements<'a> {
    fn collect(records: &'a Records) -> Self {
        let mut result_chapter = HashMap::new();
        let mut raw_decisions: HashMap<i64, Vec<(i64, Uuid, &'a DecisionItem)>> = HashMap::new();
        let mut raw_notes: HashMap<i64, Vec<(i64, Uuid, &'a OpenNote)>> = HashMap::new();
        let mut checks: HashMap<i64, Vec<(i64, Uuid, &'a VerifiedItem)>> = HashMap::new();
        for (&(chapter, _, at, id), content) in records {
            match content {
                Content::Result(res) => {
                    result_chapter.insert(
                        res.version,
                        (chapter, res.agent_id.as_str(), res.agent_name.as_str()),
                    );
                }
                Content::Decision(ver, item) => {
                    raw_decisions.entry(*ver).or_default().push((at, id, item));
                }
                Content::OpenNote(ver, item) => {
                    raw_notes.entry(*ver).or_default().push((at, id, item));
                }
                Content::Verification(ver, item) => {
                    checks.entry(*ver).or_default().push((at, id, item));
                }
                _ => {}
            }
        }
        let decisions = number_decisions(raw_decisions);
        let notes = number_notes(raw_notes);
        for items in checks.values_mut() {
            items.sort_by_key(|(at, id, _)| (*at, *id));
        }
        Self {
            result_chapter,
            decisions,
            notes,
            checks,
        }
    }
}

fn number_decisions(
    raw: HashMap<i64, Vec<(i64, Uuid, &DecisionItem)>>,
) -> HashMap<i64, Vec<(usize, String, &DecisionItem)>> {
    raw.into_iter()
        .map(|(ver, mut items)| {
            items.sort_by_key(|(at, id, _)| (*at, *id));
            let numbered = items
                .into_iter()
                .enumerate()
                .map(|(idx, (_, _, item))| {
                    let label = format!("the {} decision of v{ver}", ordinal(idx + 1));
                    (idx, label, item)
                })
                .collect();
            (ver, numbered)
        })
        .collect()
}

fn number_notes(
    raw: HashMap<i64, Vec<(i64, Uuid, &OpenNote)>>,
) -> HashMap<i64, Vec<(usize, String, &OpenNote)>> {
    raw.into_iter()
        .map(|(ver, mut items)| {
            items.sort_by_key(|(at, id, _)| (*at, *id));
            let numbered = items
                .into_iter()
                .enumerate()
                .map(|(idx, (_, _, item))| {
                    let label = format!("the {} note of v{ver}", ordinal(idx + 1));
                    (idx, label, item)
                })
                .collect();
            (ver, numbered)
        })
        .collect()
}

#[derive(Default)]
struct ChapterCollector {
    non_waiting_items: Vec<DroppableItem>,
    waiting_items: Vec<String>,
    single_blocks: Vec<ChapterBlock>,
    order_seq: usize,
}

impl ChapterCollector {
    fn push_non_waiting(
        &mut self,
        (ch_num, kind_rank, at): (i64, u8, i64),
        text: String,
        canonical_len: usize,
    ) {
        self.order_seq += 1;
        self.single_blocks.push(ChapterBlock {
            text: text.clone(),
            canonical_len,
            is_waiting: false,
        });
        self.non_waiting_items.push(DroppableItem {
            text,
            rank: (ch_num, kind_rank, at, self.order_seq),
        });
    }

    fn push_section(&mut self, ch_num: i64, kind_rank: u8, items: Vec<(i64, String, usize)>) {
        for (at, text, canon) in items {
            self.push_non_waiting((ch_num, kind_rank, at), text, canon);
        }
    }

    fn push_tail(&mut self, ch_num: i64, tail_items: Vec<(bool, String, usize)>) {
        for (is_wait, text, canon) in tail_items {
            if is_wait {
                self.waiting_items.push(text.clone());
                self.single_blocks.push(ChapterBlock {
                    text,
                    canonical_len: canon,
                    is_waiting: true,
                });
            } else {
                self.push_non_waiting((ch_num, 6, i64::MAX), text, canon);
            }
        }
    }
}

fn render_one_chapter(
    input: &RenderInput<'_>,
    ch: &Chapter,
    placements: &ResultPlacements<'_>,
) -> RenderedChapter {
    let ch_num = ch.heading.number;
    let is_live = ch.heading.state == TaskOutlineChapterState::Live;
    let mut collector = ChapterCollector::default();
    let mut record_count = 0_usize;

    if let Some(cp) = input.checkpoints.get(&ch.id) {
        let (text, canon) = format_checkpoint(cp, input.viewer_agent_id);
        collector.push_non_waiting((ch_num, 0, cp.at), text, canon);
    }
    let events = collect_chapter_events(input, ch);
    record_count += events.len();
    collector.push_section(ch_num, 1, events);

    let asked = collect_asked_and_decided(input, ch, placements);
    record_count += asked.len();
    if !asked.is_empty() {
        let (nw, w, sb) = split_asked_blocks(ch_num, asked);
        collector.non_waiting_items.extend(nw);
        collector.waiting_items.extend(w);
        collector.single_blocks.extend(sb);
    }
    for (rank, items) in [
        (3, collect_checked_and_found(input, ch, placements)),
        (4, collect_files_and_links(input, ch)),
        (5, collect_notes(input, ch, placements)),
    ] {
        record_count += items.len();
        collector.push_section(ch_num, rank, items);
    }
    let tail_items = collect_live_or_end_tail(input, ch);
    record_count += tail_items.len();
    collector.push_tail(ch_num, tail_items);

    let name_with_counts = format!(
        "{} · {}",
        chapter_base_name(ch),
        count_in_words(record_count)
    );
    let state_word = if is_live { "live" } else { "closed" };
    let heading_line = format!("Chapter {ch_num} · {name_with_counts} · {state_word}");
    RenderedChapter {
        number: ch_num,
        name_with_counts,
        heading_line: heading_line.clone(),
        state: ch.heading.state,
        whole_input: WholeChapterInput {
            number: ch_num,
            heading: heading_line,
            is_live,
            non_waiting_items: collector.non_waiting_items,
            waiting_items: collector.waiting_items,
        },
        single_blocks: collector.single_blocks,
    }
}

fn split_asked_blocks(
    ch_num: i64,
    asked: Vec<(i64, bool, String, usize)>,
) -> (Vec<DroppableItem>, Vec<String>, Vec<ChapterBlock>) {
    let mut non_waiting = Vec::new();
    let mut waiting = Vec::new();
    let mut single = Vec::new();
    for (idx, (at, is_wait, text, canon)) in asked.into_iter().enumerate() {
        single.push(ChapterBlock {
            text: text.clone(),
            canonical_len: canon,
            is_waiting: is_wait,
        });
        if is_wait {
            waiting.push(text);
        } else {
            non_waiting.push(DroppableItem {
                text,
                rank: (ch_num, 2, at, idx),
            });
        }
    }
    (non_waiting, waiting, single)
}

fn collect_chapter_events(input: &RenderInput<'_>, ch: &Chapter) -> Vec<(i64, String, usize)> {
    let mut items = Vec::new();
    for (&(chapter, _, at, _), content) in input.records {
        if chapter != ch.heading.number {
            continue;
        }
        match content {
            Content::Result(res) => {
                let text = format_result_line(res, input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_result_line(res, None).chars().count()
                } else {
                    text.chars().count()
                };
                items.push((at, text, canon));
            }
            Content::Verdict(verdict) => {
                let text = format_verdict_line(verdict, input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_verdict_line(verdict, None).chars().count()
                } else {
                    text.chars().count()
                };
                items.push((at, text, canon));
            }
            Content::Child(child) => {
                let text = format_child_in_chapter(
                    child,
                    ch,
                    input.children_meta,
                    input.child_checkpoints,
                    input.viewer_agent_id,
                );
                let canon = if input.viewer_agent_id.is_some() {
                    format_child_in_chapter(
                        child,
                        ch,
                        input.children_meta,
                        input.child_checkpoints,
                        None,
                    )
                    .chars()
                    .count()
                } else {
                    text.chars().count()
                };
                items.push((at, text, canon));
            }
            _ => {}
        }
    }
    if input.newest {
        items.reverse();
    }
    items
}

type AskedEntry = (i64, usize, bool, String, usize);

fn collect_asked_and_decided(
    input: &RenderInput<'_>,
    ch: &Chapter,
    placements: &ResultPlacements<'_>,
) -> Vec<(i64, bool, String, usize)> {
    if input.is_shared_channel {
        return collect_shared_asked(input, ch);
    }
    let mut items = collect_direct_asked(input, ch);
    collect_result_decisions(input, ch, placements, &mut items);
    items.sort_by_key(|(at, sub, _, _, _)| (*at, *sub));
    if input.newest {
        items.reverse();
    }
    items
        .into_iter()
        .enumerate()
        .map(|(idx, (at, _, is_wait, text, canon))| {
            if idx == 0 {
                (
                    at,
                    is_wait,
                    format!("Asked and decided:\n{text}"),
                    "Asked and decided:\n".chars().count() + canon,
                )
            } else {
                (at, is_wait, text, canon)
            }
        })
        .collect()
}

fn collect_shared_asked(input: &RenderInput<'_>, ch: &Chapter) -> Vec<(i64, bool, String, usize)> {
    let mut items: Vec<_> = input
        .shared_waiting
        .iter()
        .filter(|(_, at, _)| {
            chapter_for_time(input.chapters, *at)
                .is_some_and(|c| c.heading.number == ch.heading.number)
        })
        .map(|(id, at, key)| {
            let (_, line) = generic_waiting_sentence(
                input.web_base,
                input.tenant_slug,
                Some(input.space_slug),
                &id.to_string(),
                Some(key),
            );
            let len = line.chars().count();
            (*at, true, line, len)
        })
        .collect();
    items.sort_by_key(|(at, _, _, _)| *at);
    if input.newest {
        items.reverse();
    }
    items
}

fn collect_direct_asked(input: &RenderInput<'_>, ch: &Chapter) -> Vec<AskedEntry> {
    let mut items = Vec::new();
    let mut seen_requests = HashSet::new();
    for (&(chapter, _, at, _), content) in input.records {
        if chapter != ch.heading.number {
            continue;
        }
        match content {
            Content::Request(req) => {
                seen_requests.insert(req.details.id.as_str());
                push_request_entries(input, ch, at, req, &mut items);
            }
            Content::Outcome(req) => {
                let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
                    format_outcome_line(req, viewer)
                });
                items.push((at, 0, false, text, canon));
            }
            _ => {}
        }
    }
    for req in input.proposals {
        if seen_requests.contains(req.details.id.as_str()) {
            continue;
        }
        let Some(prop_ch) = chapter_for_time(input.chapters, req.details.created_at) else {
            continue;
        };
        if prop_ch.heading.number == ch.heading.number {
            for (p_idx, proposal) in req.details.proposals.iter().enumerate() {
                let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
                    format_proposal_line(req, proposal, viewer)
                });
                items.push((req.details.created_at, p_idx, false, text, canon));
            }
        }
    }
    items
}

fn push_request_entries(
    input: &RenderInput<'_>,
    ch: &Chapter,
    at: i64,
    req: &PersonRequest,
    items: &mut Vec<AskedEntry>,
) {
    if req.details.kind == "proposal" {
        for (p_idx, proposal) in req.details.proposals.iter().enumerate() {
            let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
                format_proposal_line(req, proposal, viewer)
            });
            items.push((at, p_idx, false, text, canon));
        }
        return;
    }
    if req.details.status == PersonRequestStatus::Pending {
        let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
            format_waiting_request_in_chapter(req, ch, viewer)
        });
        items.push((at, 0, true, text, canon));
    } else {
        let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
            format_asked_request_line(req, viewer)
        });
        items.push((at, 0, false, text, canon));
    }
}

fn collect_result_decisions(
    input: &RenderInput<'_>,
    ch: &Chapter,
    placements: &ResultPlacements<'_>,
    items: &mut Vec<AskedEntry>,
) {
    for (&ver, &(res_ch, agent_id, agent_name)) in &placements.result_chapter {
        if res_ch != ch.heading.number {
            continue;
        }
        let Some(decisions) = placements.decisions.get(&ver) else {
            continue;
        };
        for (idx, label, item) in decisions {
            let (text, canon) = with_canonical_len(input.viewer_agent_id, |viewer| {
                format_decision(
                    label,
                    item,
                    (agent_id, agent_name),
                    viewer,
                    (input.whole_outline, ch.heading.number),
                )
            });
            items.push((ch.heading.at, 1000 + *idx, false, text, canon));
        }
    }
}

fn collect_checked_and_found(
    input: &RenderInput<'_>,
    ch: &Chapter,
    placements: &ResultPlacements<'_>,
) -> Vec<(i64, String, usize)> {
    let mut items: Vec<(i64, usize, String, usize)> = Vec::new();
    for (&ver, &(res_ch, agent_id, agent_name)) in &placements.result_chapter {
        if res_ch != ch.heading.number {
            continue;
        }
        if let Some(checks) = placements.checks.get(&ver) {
            for (idx, &(_, _, check)) in checks.iter().enumerate() {
                let text = format_check(ver, check, (agent_id, agent_name), input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_check(ver, check, (agent_id, agent_name), None)
                        .chars()
                        .count()
                } else {
                    text.chars().count()
                };
                items.push((ch.heading.at, idx, text, canon));
            }
        }
    }
    for (&(chapter, _, at, _), content) in input.records {
        if chapter != ch.heading.number {
            continue;
        }
        if let Content::VerificationOutcome(ver, key, outcome) = content {
            let text = format_check_outcome(*ver, key, outcome, input.viewer_agent_id);
            let canon = if input.viewer_agent_id.is_some() {
                format_check_outcome(*ver, key, outcome, None)
                    .chars()
                    .count()
            } else {
                text.chars().count()
            };
            items.push((at, 1000, text, canon));
        }
    }
    items.sort_by_key(|(at, sub, _, _)| (*at, *sub));
    if input.newest {
        items.reverse();
    }
    add_section_header("Checked and found:", items)
}

fn collect_files_and_links(input: &RenderInput<'_>, ch: &Chapter) -> Vec<(i64, String, usize)> {
    let mut items: Vec<(i64, usize, String, usize)> = Vec::new();
    for (&(chapter, _, at, _), content) in input.records {
        if chapter != ch.heading.number {
            continue;
        }
        match content {
            Content::File(file) => {
                let text = format_file_line(file, input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_file_line(file, None).chars().count()
                } else {
                    text.chars().count()
                };
                items.push((at, 0, text, canon));
            }
            Content::LinkStatus(file) => {
                let text = format_link_status_line(file, input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_link_status_line(file, None).chars().count()
                } else {
                    text.chars().count()
                };
                items.push((at, 1, text, canon));
            }
            _ => {}
        }
    }
    items.sort_by_key(|(at, sub, _, _)| (*at, *sub));
    if input.newest {
        items.reverse();
    }
    add_section_header("Files and links:", items)
}

fn collect_notes(
    input: &RenderInput<'_>,
    ch: &Chapter,
    placements: &ResultPlacements<'_>,
) -> Vec<(i64, String, usize)> {
    let mut items: Vec<(i64, usize, String, usize)> = Vec::new();
    for (&ver, &(res_ch, agent_id, agent_name)) in &placements.result_chapter {
        if res_ch != ch.heading.number {
            continue;
        }
        if let Some(notes) = placements.notes.get(&ver) {
            for (idx, label, note) in notes {
                let text = format_note(label, note, (agent_id, agent_name), input.viewer_agent_id);
                let canon = if input.viewer_agent_id.is_some() {
                    format_note(label, note, (agent_id, agent_name), None)
                        .chars()
                        .count()
                } else {
                    text.chars().count()
                };
                items.push((ch.heading.at, *idx, text, canon));
            }
        }
    }
    items.sort_by_key(|(at, sub, _, _)| (*at, *sub));
    if input.newest {
        items.reverse();
    }
    add_section_header("Notes:", items)
}

fn collect_live_or_end_tail(input: &RenderInput<'_>, ch: &Chapter) -> Vec<(bool, String, usize)> {
    let last_number = input.chapters.last().map(|last| last.heading.number);
    let is_tail_chapter = ch.heading.state == TaskOutlineChapterState::Live
        || (last_number == Some(ch.heading.number) && !input.is_shared_channel);
    if !is_tail_chapter {
        return Vec::new();
    }
    let mut tail = Vec::new();
    if let Some(draft) = input.draft
        && let Some((agent_id, agent_name)) = input.draft_author
    {
        let text = format_draft(
            draft,
            (agent_id.as_str(), agent_name.as_str()),
            input.viewer_agent_id,
            (input.whole_outline, ch.heading.number),
        );
        let canon = if input.viewer_agent_id.is_some() {
            format_draft(
                draft,
                (agent_id.as_str(), agent_name.as_str()),
                None,
                (input.whole_outline, ch.heading.number),
            )
            .chars()
            .count()
        } else {
            text.chars().count()
        };
        tail.push((false, text, canon));
    }
    if !input.is_shared_channel {
        for req in input.proposals {
            let text = format_proposal_batch_whole(req, input.viewer_agent_id);
            let canon = if input.viewer_agent_id.is_some() {
                format_proposal_batch_whole(req, None).chars().count()
            } else {
                text.chars().count()
            };
            tail.push((true, text, canon));
        }
        if ch.heading.state == TaskOutlineChapterState::Live {
            let meanwhile_lines = collect_meanwhile_lines(input.waits);
            if !meanwhile_lines.is_empty() {
                let text = format!("Meanwhile:\n{}", meanwhile_lines.join("\n"));
                let len = text.chars().count();
                tail.push((false, text, len));
            }
        }
    }
    for child in input.waiting_children {
        let text = format_waiting_or_failed_child(child, input.viewer_agent_id);
        let canon = if input.viewer_agent_id.is_some() {
            format_waiting_or_failed_child(child, None).chars().count()
        } else {
            text.chars().count()
        };
        tail.push((false, text, canon));
    }
    tail
}

fn collect_meanwhile_lines(waits: &[PersonRequest]) -> Vec<String> {
    waits
        .iter()
        .filter_map(|req| {
            let meanwhile = match req.details.words.as_ref()? {
                RequestWords::Question(q) => q.meanwhile.as_deref(),
                RequestWords::Approval(a) => a.meanwhile.as_deref(),
                _ => None,
            }?;
            let key = req
                .details
                .key
                .as_deref()
                .unwrap_or(req.details.id.as_str());
            Some(format!("- {key}: {meanwhile}"))
        })
        .collect()
}

fn add_section_header(
    header: &str,
    items: Vec<(i64, usize, String, usize)>,
) -> Vec<(i64, String, usize)> {
    let header_len = format!("{header}\n").chars().count();
    items
        .into_iter()
        .enumerate()
        .map(|(idx, (at, _, text, canon))| {
            if idx == 0 {
                (at, format!("{header}\n{text}"), header_len + canon)
            } else {
                (at, text, canon)
            }
        })
        .collect()
}

fn format_checkpoint(cp: &Checkpoint, viewer_agent_id: Option<&str>) -> (String, usize) {
    let author = mark_agent(&cp.agent.name, Some(&cp.agent.id), viewer_agent_id);
    let canon_author = cp.agent.name.as_str();
    let time = format_utc_time(cp.at);
    let steps = cp
        .steps
        .as_ref()
        .map(|s| format!(" · steps {} of {}", s.done(), s.of()))
        .unwrap_or_default();
    let body = cp
        .body
        .as_deref()
        .map(|b| format!("\n{b}"))
        .unwrap_or_default();
    let text = format!("Checkpoint by {author} · {time}{steps}{body}");
    let canon = format!("Checkpoint by {canon_author} · {time}{steps}{body}")
        .chars()
        .count();
    (text, canon)
}

fn format_result_line(res: &TaskResultVersion, viewer_agent_id: Option<&str>) -> String {
    let author = mark_agent(&res.agent_name, Some(&res.agent_id), viewer_agent_id);
    let headline = res.result.headline.as_deref().unwrap_or_default();
    let time = format_utc_time(res.created_at);
    format!("Result v{}: {headline} — {author} · {time}", res.version)
}

fn format_verdict_line(verdict: &TaskVerdict, viewer_agent_id: Option<&str>) -> String {
    let time = format_utc_time(verdict.at);
    let by = if let Some(relay) = &verdict.relay {
        let agent = mark_agent(&relay.agent.name, Some(&relay.agent.id), viewer_agent_id);
        format!("{} (relayed by {agent})", verdict.by.name)
    } else {
        verdict.by.name.clone()
    };
    let mut parts = vec![format!(
        "Verdict on v{}: {} by {by} · {time}",
        verdict.version, verdict.words
    )];
    if let Some(reason) = &verdict.reason {
        parts.push(format!("reason: {reason}"));
    }
    if let Some(decline_of) = &verdict.decline_of {
        parts.push(format!("of {}", decline_of.key));
    }
    if let Some(voided) = &verdict.voided_by {
        parts.push(format!("voided by {}", voided.name));
    }
    parts.join(" · ")
}

fn format_child_in_chapter(
    summary: &TaskSummary,
    ch: &Chapter,
    children_meta: &HashMap<Uuid, OutlineChildRow>,
    child_checkpoints: &HashMap<Uuid, Vec<(String, i64)>>,
    viewer_agent_id: Option<&str>,
) -> String {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    if ch.heading.state == TaskOutlineChapterState::Live {
        let state = task_state_word(summary.state);
        let agent = summary
            .holder
            .as_deref()
            .or(summary.agent_name.as_deref())
            .map(|name| {
                let id = summary.holder_id.as_deref().or(summary.agent_id.as_deref());
                format!(" · {}", mark_agent(name, id, viewer_agent_id))
            })
            .unwrap_or_default();
        let cp = summary
            .latest_checkpoint
            .as_ref()
            .map(|c| format!(" · {}", c.headline))
            .unwrap_or_default();
        return format!("Child {}: {title} · {state}{agent}{cp}", summary.key);
    }
    let closed_at = ch.heading.closed_at.unwrap_or(ch.heading.at);
    let child_id = children_meta
        .values()
        .find(|row| encode_task_id(row.random_id) == summary.task_id.expose().as_str())
        .map(|row| row.id);
    let state = child_id
        .and_then(|id| children_meta.get(&id))
        .map_or(summary.state, |meta| state_as_of(meta, closed_at));
    let headline = child_id
        .and_then(|id| child_checkpoints.get(&id))
        .and_then(|cps| cps.iter().rfind(|(_, at)| *at <= closed_at))
        .map(|(headline, _)| format!(" · {headline}"))
        .unwrap_or_default();
    format!(
        "Child {}: {title} · {}{headline}",
        summary.key,
        task_state_word(state)
    )
}

fn state_as_of(meta: &OutlineChildRow, closed_at: i64) -> TaskState {
    if meta
        .ended_at
        .is_some_and(|ended| ended.timestamp_millis() <= closed_at)
    {
        return match meta.state.as_str() {
            "done" => TaskState::Done,
            "failed" => TaskState::Failed,
            "canceled" => TaskState::Canceled,
            _ => TaskState::Working,
        };
    }
    if meta
        .started_at
        .is_some_and(|started| started.timestamp_millis() <= closed_at)
    {
        return TaskState::Working;
    }
    TaskState::Planned
}

fn format_waiting_or_failed_child(child: &TaskSummary, viewer_agent_id: Option<&str>) -> String {
    let state = task_state_word(child.state);
    let detail = child
        .waiting_request
        .as_ref()
        .and_then(|req| {
            req.waits_on
                .as_ref()
                .map(|p| format!(" · waits on {} ({})", p.name, req.key))
        })
        .or_else(|| child.state_reason.as_ref().map(|r| format!(" · {r}")))
        .unwrap_or_default();
    let agent = child
        .holder
        .as_deref()
        .or(child.agent_name.as_deref())
        .map(|name| {
            let id = child.holder_id.as_deref().or(child.agent_id.as_deref());
            format!(" · {}", mark_agent(name, id, viewer_agent_id))
        })
        .unwrap_or_default();
    format!(
        "Child {}: {} · {state}{agent}{detail}",
        child.key, child.title
    )
}

fn format_waiting_request_in_chapter(
    req: &PersonRequest,
    ch: &Chapter,
    viewer_agent_id: Option<&str>,
) -> String {
    let body = format_waiting_request_whole(req, viewer_agent_id);
    format!(
        "Chapter {} · {}\n{body}",
        ch.heading.number,
        chapter_base_name(ch)
    )
}

fn format_waiting_request_whole(req: &PersonRequest, viewer_agent_id: Option<&str>) -> String {
    let key = req
        .details
        .key
        .as_deref()
        .unwrap_or(req.details.id.as_str());
    let author = format_request_author(req, viewer_agent_id);
    let waits_on = req
        .details
        .waits_on
        .as_ref()
        .map_or("unassigned", |p| p.name.as_str());
    let time = format_utc_time(req.details.created_at);
    let mut lines = vec![format!(
        "- {key} · waiting on {waits_on} · asked by {author} · {time}"
    )];
    match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => {
            lines.push(format!("  Question: {}", q.question));
            for opt in &q.options {
                let rec = if opt.recommended {
                    " (recommended)"
                } else {
                    ""
                };
                lines.push(format!("  - {}{rec}", opt.label));
            }
            if let Some(why) = &q.why {
                lines.push(format!("  Why: {why}"));
            }
            if let Some(meanwhile) = &q.meanwhile {
                lines.push(format!("  Meanwhile: {meanwhile}"));
            }
            if let Some(fallback) = &q.if_no_answer {
                lines.push(format!(
                    "  If no answer by {}: {}",
                    format_utc_time(fallback.by.0.timestamp_millis()),
                    fallback.text
                ));
            }
        }
        Some(RequestWords::Approval(a)) => {
            lines.push(format!("  Approval: {}", a.action));
            for val in &a.values {
                lines.push(format!("  - {}: {}", val.name, val.value));
            }
            if let Some(meanwhile) = &a.meanwhile {
                lines.push(format!("  Meanwhile: {meanwhile}"));
            }
        }
        Some(RequestWords::Result(r)) => {
            lines.push(format!("  Result review v{}: {}", r.version, r.headline));
        }
        _ => {}
    }
    lines.join("\n")
}

fn format_asked_request_line(req: &PersonRequest, viewer_agent_id: Option<&str>) -> String {
    let key = req
        .details
        .key
        .as_deref()
        .unwrap_or(req.details.id.as_str());
    let author = format_request_author(req, viewer_agent_id);
    let time = format_utc_time(req.details.created_at);
    let summary = match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => format!("Question: {}", q.question),
        Some(RequestWords::Approval(a)) => format!("Approval: {}", a.action),
        Some(RequestWords::Result(r)) => format!("Result review v{}: {}", r.version, r.headline),
        _ => req.details.kind.clone(),
    };
    format!("- {key} · {summary} · asked by {author} · {time}")
}

fn format_outcome_line(req: &PersonRequest, viewer_agent_id: Option<&str>) -> String {
    let key = req
        .details
        .key
        .as_deref()
        .unwrap_or(req.details.id.as_str());
    let time = req.decided_at.map(format_utc_time).unwrap_or_default();
    if let Some(res) = &req.details.resolution {
        let decider = if let Some(relay) = &res.relay {
            let agent = mark_agent(&relay.agent.name, Some(&relay.agent.id), viewer_agent_id);
            format!("{} (relayed by {agent})", res.by.name)
        } else {
            res.by.name.clone()
        };
        return format!("- {key} resolved by {decider}: {} · {time}", res.outcome);
    }
    let status = match req.details.status {
        PersonRequestStatus::Withdrawn => "withdrawn",
        PersonRequestStatus::Stale => "stale",
        PersonRequestStatus::Rejected => "declined",
        PersonRequestStatus::Dismissed => "dismissed",
        PersonRequestStatus::Approved => "approved",
        _ => "decided",
    };
    let decider = req.decided_by.as_deref().unwrap_or("system");
    format!("- {key} {status} by {decider} · {time}")
}

fn format_proposal_line(
    req: &PersonRequest,
    proposal: &KnowledgeProposal,
    viewer_agent_id: Option<&str>,
) -> String {
    let key = req
        .details
        .key
        .as_deref()
        .unwrap_or(req.details.id.as_str());
    let target_key = proposal
        .target
        .key
        .as_deref()
        .unwrap_or(&proposal.target.id);
    let target_desc = proposal_target_words(proposal);
    let author = format_proposal_author(proposal, viewer_agent_id);
    format!(
        "- {key} · proposal rev {} on {target_key} ({target_desc}) · by {author}",
        proposal.revision
    )
}

fn format_proposal_batch_whole(req: &PersonRequest, viewer_agent_id: Option<&str>) -> String {
    let key = req
        .details
        .key
        .as_deref()
        .unwrap_or(req.details.id.as_str());
    let waits_on = req
        .details
        .waits_on
        .as_ref()
        .map_or("unassigned", |p| p.name.as_str());
    let word_items: HashMap<&str, &[String]> = match req.details.words.as_ref() {
        Some(RequestWords::Proposal(words)) => words
            .proposals
            .iter()
            .map(|item| (item.id.as_str(), item.difference.as_slice()))
            .collect(),
        _ => HashMap::new(),
    };
    let mut lines = vec![format!("- {key} · waiting proposals (waits on {waits_on})")];
    for proposal in &req.details.proposals {
        if proposal.status != PersonRequestStatus::Pending {
            lines.push(format!(
                "  {}",
                format_proposal_line(req, proposal, viewer_agent_id)
            ));
            continue;
        }
        let target_key = proposal
            .target
            .key
            .as_deref()
            .unwrap_or(&proposal.target.id);
        let target_desc = proposal_target_words(proposal);
        let author = format_proposal_author(proposal, viewer_agent_id);
        let who_decides = if proposal.rule_change {
            "Owners or Admins"
        } else {
            "Owners, Admins, or Contributors"
        };
        lines.push(format!(
            "  * rev {} on {target_key} ({target_desc}) · by {author} · who may decide: {who_decides}",
            proposal.revision
        ));
        if let Some(rationale) = &proposal.rationale {
            lines.push(format!("    Rationale: {rationale}"));
        }
        if let Some(diff) = word_items.get(proposal.id.as_str()) {
            for row in *diff {
                lines.push(format!("    Effect: {row}"));
            }
        }
    }
    lines.join("\n")
}

fn proposal_target_words(proposal: &KnowledgeProposal) -> String {
    let path = proposal
        .base_path
        .as_deref()
        .or(proposal.new_path.as_deref())
        .unwrap_or_default();
    let name = proposal
        .base_name
        .as_deref()
        .or(proposal.new_name.as_deref());
    match name {
        Some(name) if !name.is_empty() && name != path => format!("{path} · {name}"),
        _ => path.to_owned(),
    }
}

fn format_decision(
    label: &str,
    item: &DecisionItem,
    (agent_id, agent_name): (&str, &str),
    viewer_agent_id: Option<&str>,
    (whole_outline, ch_num): (bool, i64),
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), viewer_agent_id);
    let clean = |s: &str| {
        if whole_outline {
            s.replace("\r\n", " ").replace(['\n', '\r'], " ")
        } else {
            s.to_owned()
        }
    };
    let mut parts = vec![format!("- {label} by {author}: {}", clean(&item.choice))];
    if let Some(reason) = &item.reason {
        parts.push(format!("reason: {}", clean(reason)));
    }
    if let Some(alt) = &item.alternatives_ruled_out {
        parts.push(format!("ruled out: {}", clean(alt)));
    }
    if let Some(dead) = &item.dead_ends {
        parts.push(format!("dead ends: {}", clean(dead)));
    }
    let text = parts.join(" · ");
    if whole_outline && text.chars().count() > WHOLE_DECISION_MAX_CHARS {
        let suffix = format!(" … (ask for chapter {ch_num})");
        let keep = WHOLE_DECISION_MAX_CHARS.saturating_sub(suffix.chars().count());
        let head: String = text.chars().take(keep).collect();
        return format!("{head}{suffix}");
    }
    text
}

fn format_check(
    ver: i64,
    check: &VerifiedItem,
    (agent_id, _agent_name): (&str, &str),
    viewer_agent_id: Option<&str>,
) -> String {
    let state_line = if viewer_agent_id.is_some_and(|id| id == agent_id) {
        if let Some(idx) = check.state_line.find(" says it passes") {
            let prefix = &check.state_line[..idx];
            if prefix == _agent_name {
                "you say it passes".to_owned()
            } else {
                check.state_line.clone()
            }
        } else {
            check.state_line.clone()
        }
    } else {
        check.state_line.clone()
    };
    let evidence = check.evidence.as_deref().unwrap_or("no evidence linked");
    format!(
        "- {} (v{ver}): {} · {state_line} · {evidence}",
        check.key, check.what
    )
}

fn format_check_outcome(
    ver: i64,
    key: &str,
    outcome: &VerifiedOutcome,
    viewer_agent_id: Option<&str>,
) -> String {
    let by = if outcome.by.kind == VerifiedActorKind::Agent {
        mark_agent(&outcome.by.name, Some(&outcome.by.id), viewer_agent_id)
    } else {
        outcome.by.name.clone()
    };
    let verdict = if outcome.pass { "pass" } else { "fail" };
    let evidence = outcome.evidence.as_deref().unwrap_or("no evidence linked");
    let note = outcome
        .note
        .as_deref()
        .map(|n| format!(" · {n}"))
        .unwrap_or_default();
    let time = format_utc_time(outcome.at);
    format!("- {key} (v{ver}) outcome: {verdict} by {by} · {evidence}{note} · {time}")
}

fn format_file_line(summary: &SpaceFileSummary, viewer_agent_id: Option<&str>) -> String {
    let author = mark_agent(
        &summary.file.agent_name,
        Some(&summary.file.agent_id),
        viewer_agent_id,
    );
    if let Some(link) = &summary.file.link {
        let ver = link
            .version
            .as_deref()
            .map(|v| format!(" · {v}"))
            .unwrap_or_default();
        return format!(
            "- {} · link {}{ver} · {} · by {author}",
            summary.file.key, link.address, summary.name
        );
    }
    let ver = summary
        .file
        .version
        .map(|v| format!(" v{v}"))
        .unwrap_or_default();
    let role = summary
        .file
        .role
        .map(|r| match r {
            AgentFileRole::Requested => " · requested",
            AgentFileRole::Supporting => " · supporting",
        })
        .unwrap_or_default();
    format!(
        "- {}{ver} · {}{role} · by {author}",
        summary.file.key, summary.name
    )
}

fn format_link_status_line(summary: &SpaceFileSummary, viewer_agent_id: Option<&str>) -> String {
    let author = mark_agent(
        &summary.file.agent_name,
        Some(&summary.file.agent_id),
        viewer_agent_id,
    );
    let status = summary
        .file
        .link
        .as_ref()
        .and_then(|l| l.status.as_deref())
        .unwrap_or_default();
    let time = summary
        .file
        .link
        .as_ref()
        .and_then(|l| l.status_at)
        .map(|at| format!(" · {}", format_utc_time(at)))
        .unwrap_or_default();
    format!(
        "- {} link status: {status} · by {author}{time}",
        summary.file.key
    )
}

fn format_note(
    label: &str,
    note: &OpenNote,
    (agent_id, agent_name): (&str, &str),
    viewer_agent_id: Option<&str>,
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), viewer_agent_id);
    let kind = match note.kind {
        OpenNoteKind::Note => "note",
        OpenNoteKind::WatchFor => "watch_for",
    };
    let if_happens = note
        .if_happens
        .as_deref()
        .map(|h| format!(" · if happens: {h}"))
        .unwrap_or_default();
    let passage = note
        .passage
        .as_ref()
        .map(|p| {
            format!(
                " · {} v{} L{}-{}: {}",
                p.file.key, p.version, p.lines.start, p.lines.end, p.quote
            )
        })
        .unwrap_or_default();
    format!(
        "- {label} ({kind}) by {author}: {}{if_happens}{passage}",
        note.text
    )
}

fn format_draft(
    draft: &TaskResult,
    (agent_id, agent_name): (&str, &str),
    viewer_agent_id: Option<&str>,
    (whole_outline, ch_num): (bool, i64),
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), viewer_agent_id);
    let mut lines = vec![format!("Result so far by {author}:")];
    if let Some(headline) = &draft.headline {
        lines.push(format!("  Headline: {headline}"));
    }
    for (idx, item) in draft.decisions.iter().enumerate() {
        let label = format!("the {} decision so far", ordinal(idx + 1));
        lines.push(format!(
            "  {}",
            format_decision(
                &label,
                item,
                (agent_id, agent_name),
                viewer_agent_id,
                (whole_outline, ch_num)
            )
        ));
    }
    for check in &draft.verified {
        lines.push(format!(
            "  {}",
            format_check(0, check, (agent_id, agent_name), viewer_agent_id)
        ));
    }
    for (idx, note) in draft.open.iter().enumerate() {
        let label = format!("the {} note so far", ordinal(idx + 1));
        lines.push(format!(
            "  {}",
            format_note(&label, note, (agent_id, agent_name), viewer_agent_id)
        ));
    }
    if let Some(next) = &draft.next {
        lines.push(format!("  Next: {next}"));
    }
    lines.join("\n")
}

fn format_request_author(req: &PersonRequest, viewer_agent_id: Option<&str>) -> String {
    match &req.details.requester_agent_name {
        Some(agent) => {
            let marked = mark_agent(
                agent,
                req.details.requester_agent_id.as_deref(),
                viewer_agent_id,
            );
            format!("{marked} for {}", req.details.requested_by)
        }
        None => req.details.requested_by.clone(),
    }
}

fn format_proposal_author(proposal: &KnowledgeProposal, viewer_agent_id: Option<&str>) -> String {
    match &proposal.requester_agent_name {
        Some(agent) => {
            let marked = mark_agent(
                agent,
                proposal.requester_agent_id.as_deref(),
                viewer_agent_id,
            );
            format!("{marked} for {}", proposal.requested_by)
        }
        None => proposal.requested_by.clone(),
    }
}

fn mark_agent(name: &str, agent_id: Option<&str>, viewer_agent_id: Option<&str>) -> String {
    if viewer_agent_id.is_some() && viewer_agent_id == agent_id {
        format!("{name} (you)")
    } else {
        name.to_owned()
    }
}

fn chapter_base_name(ch: &Chapter) -> String {
    if ch.heading.number == 1 {
        format!("Starting · since {}", format_utc_time(ch.heading.at))
    } else {
        truncate_chars(&ch.heading.headline, BOUNDED_TITLE_CHARS)
    }
}

fn chapter_for_time(chapters: &[Chapter], at: i64) -> Option<&Chapter> {
    let idx = chapters
        .get(1..)
        .unwrap_or_default()
        .partition_point(|ch| ch.heading.at < at);
    chapters.get(idx)
}

fn format_utc_time(millis: i64) -> String {
    DateTime::from_timestamp_millis(millis)
        .unwrap_or_default()
        .with_timezone(&Utc)
        .format("%H:%M UTC")
        .to_string()
}

fn count_in_words(count: usize) -> String {
    match count {
        0 => "no records".to_owned(),
        1 => "1 record".to_owned(),
        n => format!("{} records", format_count(n)),
    }
}

fn ordinal(n: usize) -> String {
    match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => format!("{n}th"),
        (1, _) => format!("{n}st"),
        (2, _) => format!("{n}nd"),
        (3, _) => format!("{n}rd"),
        _ => format!("{n}th"),
    }
}

fn task_state_word(state: TaskState) -> &'static str {
    match state {
        TaskState::Canceled => "Canceled",
        TaskState::Done => "Done",
        TaskState::Failed => "Failed",
        TaskState::Planned => "Planned",
        TaskState::Waiting => "Waiting",
        TaskState::Working => "Working",
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}
