use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::super::{Chapter, OutlineRead, TaskOutlineChapterState, TaskOutlineContent as Content};
use super::fit::{ChapterItem, Section, WaitingMeta, WholeChapter};
use super::{LoadedOutline, TextQuery};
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
const CANON_SPLIT_THRESHOLD: usize = 7_000;

pub(super) type CanonRendered = (String, usize, Option<String>);

#[derive(Clone, Copy)]
pub(super) enum MarkMode<'a> {
    None,
    Viewer(&'a str),
    WorstCase,
}

pub(super) struct RenderedChapter {
    pub number: i64,
    pub name_with_counts: String,
    pub state: TaskOutlineChapterState,
    pub whole: WholeChapter,
}

pub(super) fn format_task_line(
    summary: &TaskSummary,
    state: TaskState,
    mode: MarkMode<'_>,
) -> String {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    let state_word = task_state_word(state);
    let sponsor = truncate_chars(&summary.person, BOUNDED_NAME_CHARS);
    match format_holder(summary, mode, true) {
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
        TaskState::Failed | TaskState::Canceled => {
            let reason = summary
                .state_reason
                .as_deref()
                .map(|r| format!(" · {}", truncate_chars(r, BOUNDED_TITLE_CHARS)))
                .unwrap_or_default();
            Some(format!("Ended: {}{reason}", task_state_word(summary.state)))
        }
        _ => None,
    }
}

pub(super) fn render_chapters(
    read: &OutlineRead<'_>,
    query: &TextQuery,
    loaded: &LoadedOutline,
    viewer_agent_id: Option<&str>,
) -> Vec<RenderedChapter> {
    let placements = collect_placements(&loaded.records);
    let mut chapters: Vec<&Chapter> = loaded.chapters.iter().collect();
    if query.newest {
        chapters.reverse();
    }
    let ctx = RenderCtx {
        read,
        query,
        loaded,
        viewer_agent_id,
        placements: &placements,
    };
    chapters
        .into_iter()
        .map(|ch| render_one_chapter(&ctx, ch))
        .collect()
}

struct RenderCtx<'a> {
    read: &'a OutlineRead<'a>,
    query: &'a TextQuery,
    loaded: &'a LoadedOutline,
    viewer_agent_id: Option<&'a str>,
    placements: &'a ResultPlacements<'a>,
}

struct ResultPlacements<'a> {
    result_chapter: HashMap<i64, (i64, &'a str, &'a str)>,
    decisions: HashMap<i64, Vec<(usize, String, &'a DecisionItem)>>,
    notes: HashMap<i64, Vec<(usize, String, &'a OpenNote)>>,
    checks: HashMap<i64, Vec<(i64, Uuid, &'a VerifiedItem)>>,
}

fn collect_placements<'a>(records: &'a super::Records) -> ResultPlacements<'a> {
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
            Content::Decision(v, d) => raw_decisions.entry(*v).or_default().push((at, id, d)),
            Content::OpenNote(v, n) => raw_notes.entry(*v).or_default().push((at, id, n)),
            Content::Verification(v, c) => checks.entry(*v).or_default().push((at, id, c)),
            _ => {}
        }
    }
    for items in checks.values_mut() {
        items.sort_by_key(|(at, id, _)| (*at, *id));
    }
    ResultPlacements {
        result_chapter,
        decisions: number_items(raw_decisions, "decision"),
        notes: number_items(raw_notes, "note"),
        checks,
    }
}

fn number_items<'a, T>(
    raw: HashMap<i64, Vec<(i64, Uuid, &'a T)>>,
    noun: &str,
) -> HashMap<i64, Vec<(usize, String, &'a T)>> {
    raw.into_iter()
        .map(|(ver, mut items)| {
            items.sort_by_key(|(at, id, _)| (*at, *id));
            let numbered = items
                .into_iter()
                .enumerate()
                .map(|(i, (_, _, item))| {
                    (i, format!("the {} {noun} of v{ver}", ordinal(i + 1)), item)
                })
                .collect();
            (ver, numbered)
        })
        .collect()
}

pub(super) fn with_canon(
    viewer: Option<&str>,
    render: impl Fn(MarkMode<'_>) -> String,
) -> CanonRendered {
    let text = render(viewer.map_or(MarkMode::None, MarkMode::Viewer));
    let worst = render(MarkMode::WorstCase);
    let none = render(MarkMode::None);
    let worst_len = worst.chars().count();
    let none_len = none.chars().count();
    let (canon, canonical_len) = if none_len > worst_len {
        (none, none_len)
    } else {
        (worst, worst_len)
    };
    let overflow = (canonical_len > CANON_SPLIT_THRESHOLD && canon != text).then_some(canon);
    (text, canonical_len, overflow)
}

type TimedEntry = (i64, usize, CanonRendered);
type AskedEntry = (i64, usize, bool, CanonRendered, Option<WaitingMeta>);
type TailEntry = (bool, CanonRendered, Option<WaitingMeta>);

#[derive(Default)]
struct ChapterBuckets {
    events: Vec<(i64, CanonRendered)>,
    asked: Vec<AskedEntry>,
    checked: Vec<TimedEntry>,
    files: Vec<TimedEntry>,
    notes: Vec<TimedEntry>,
}

fn push_item(
    items: &mut Vec<ChapterItem>,
    ch_num: i64,
    (section, kind_rank, at, is_waiting): (Section, u8, i64, bool),
    (text, canonical_len, canon_text): CanonRendered,
    waiting: Option<WaitingMeta>,
) {
    let seq = items.len() + 1;
    items.push(ChapterItem {
        section,
        is_waiting,
        rank: (ch_num, kind_rank, at, seq),
        text,
        canonical_len,
        canon_text,
        waiting,
    });
}

fn render_one_chapter(ctx: &RenderCtx<'_>, ch: &Chapter) -> RenderedChapter {
    let ch_num = ch.heading.number;
    let is_live = ch.heading.state == TaskOutlineChapterState::Live;
    let mut items = Vec::new();
    let has_cp = ctx.loaded.checkpoints.get(&ch.id).is_some_and(|cp| {
        let r = with_canon(ctx.viewer_agent_id, |m| format_checkpoint(cp, m));
        push_item(
            &mut items,
            ch_num,
            (Section::Header, 0, cp.at, false),
            r,
            None,
        );
        true
    });
    let b = collect_chapter_buckets(ctx, ch);
    let tail = collect_live_or_end_tail(ctx, ch);
    let record_count = usize::from(has_cp)
        + b.events.len()
        + b.asked.len()
        + b.checked.len()
        + b.files.len()
        + b.notes.len()
        + tail.len();
    append_bucket_items(&mut items, ch_num, ctx.query.newest, b, tail);
    let name_with_counts = format!(
        "{} · {}",
        chapter_base_name(ch),
        count_in_words(record_count)
    );
    let state_word = if is_live { "live" } else { "closed" };
    RenderedChapter {
        number: ch_num,
        name_with_counts: name_with_counts.clone(),
        state: ch.heading.state,
        whole: WholeChapter {
            number: ch_num,
            heading: format!("Chapter {ch_num} · {name_with_counts} · {state_word}"),
            is_live,
            items,
        },
    }
}

fn append_bucket_items(
    items: &mut Vec<ChapterItem>,
    ch_num: i64,
    newest: bool,
    mut b: ChapterBuckets,
    tail: Vec<TailEntry>,
) {
    if newest {
        b.events.reverse();
    }
    for (at, r) in b.events {
        push_item(items, ch_num, (Section::Header, 1, at, false), r, None);
    }
    b.asked.sort_by_key(|(at, sub, _, _, _)| (*at, *sub));
    if newest {
        b.asked.reverse();
    }
    for (at, _, is_wait, r, waiting) in b.asked {
        push_item(items, ch_num, (Section::Asked, 2, at, is_wait), r, waiting);
    }
    for (section, rank, mut list) in [
        (Section::Checked, 3, b.checked),
        (Section::Files, 4, b.files),
        (Section::Notes, 5, b.notes),
    ] {
        list.sort_by_key(|(at, sub, _)| (*at, *sub));
        if newest {
            list.reverse();
        }
        for (at, _, r) in list {
            push_item(items, ch_num, (section, rank, at, false), r, None);
        }
    }
    for (is_wait, r, waiting) in tail {
        push_item(
            items,
            ch_num,
            (Section::Tail, 6, i64::MAX, is_wait),
            r,
            waiting,
        );
    }
}

fn collect_chapter_buckets(ctx: &RenderCtx<'_>, ch: &Chapter) -> ChapterBuckets {
    let ch_num = ch.heading.number;
    let v = ctx.viewer_agent_id;
    let mut b = ChapterBuckets::default();
    let mut seen = HashSet::new();
    let range = (ch_num, 0, i64::MIN, Uuid::nil())..=(ch_num, u8::MAX, i64::MAX, Uuid::max());
    for (&(_, _, at, _), content) in ctx.loaded.records.range(range) {
        match content {
            Content::Result(r) => b
                .events
                .push((at, with_canon(v, |m| format_result_line(r, m)))),
            Content::Verdict(vd) => b
                .events
                .push((at, with_canon(v, |m| format_verdict_line(vd, m)))),
            Content::Child(c) => b.events.push((
                at,
                with_canon(v, |m| {
                    format_child_in_chapter(
                        c,
                        ch,
                        &ctx.loaded.extras.children_meta,
                        &ctx.loaded.child_checkpoints,
                        m,
                    )
                }),
            )),
            Content::Request(req) if !ctx.loaded.extras.is_shared_channel => {
                seen.insert(req.details.id.as_str());
                push_request_entries(ctx, ch, at, req, &mut b.asked);
            }
            Content::Outcome(req) if !ctx.loaded.extras.is_shared_channel => {
                b.asked.push((
                    at,
                    0,
                    false,
                    with_canon(v, |m| format_outcome_line(req, m)),
                    None,
                ));
            }
            Content::VerificationOutcome(ver, key, o) => {
                b.checked.push((
                    at,
                    1000,
                    with_canon(v, |m| format_check_outcome(*ver, key, o, m)),
                ));
            }
            Content::File(f) => b
                .files
                .push((at, 0, with_canon(v, |m| format_file_line(f, m)))),
            Content::LinkStatus(f) => {
                b.files
                    .push((at, 1, with_canon(v, |m| format_link_status_line(f, m))));
            }
            _ => {}
        }
    }
    collect_extra_asked(ctx, ch, &seen, &mut b.asked);
    collect_chapter_results(ctx, ch, &mut b);
    b
}

fn collect_extra_asked(
    ctx: &RenderCtx<'_>,
    ch: &Chapter,
    seen: &HashSet<&str>,
    asked: &mut Vec<AskedEntry>,
) {
    let ch_num = ch.heading.number;
    let whole_outline = ctx.query.chapter.is_none();
    if ctx.loaded.extras.is_shared_channel {
        for (id, at, key) in &ctx.loaded.extras.shared_waiting_requests {
            if chapter_for_time(&ctx.loaded.chapters, *at)
                .is_some_and(|c| c.heading.number == ch_num)
            {
                let (_, line) = generic_waiting_sentence(
                    &ctx.read.state.settings().web_base,
                    &ctx.loaded.slugs.0,
                    Some(&ctx.loaded.slugs.1),
                    &id.to_string(),
                    Some(key),
                );
                let len = line.chars().count();
                let meta =
                    whole_outline.then(|| (ch_num, chapter_base_name(ch), *at, id.to_string()));
                asked.push((*at, 0, true, (line, len, None), meta));
            }
        }
        return;
    }
    for req in &ctx.loaded.header.proposals {
        if !seen.contains(req.details.id.as_str())
            && chapter_for_time(&ctx.loaded.chapters, req.details.created_at)
                .is_some_and(|c| c.heading.number == ch_num)
        {
            push_proposal_lines(ctx.viewer_agent_id, req, asked);
        }
    }
}

fn collect_chapter_results(ctx: &RenderCtx<'_>, ch: &Chapter, b: &mut ChapterBuckets) {
    let ch_num = ch.heading.number;
    let v = ctx.viewer_agent_id;
    let whole_outline = ctx.query.chapter.is_none();
    for (&ver, &(res_ch, agent_id, agent_name)) in &ctx.placements.result_chapter {
        if res_ch != ch_num {
            continue;
        }
        if let Some(decisions) = ctx.placements.decisions.get(&ver) {
            for (idx, label, item) in decisions {
                let r = with_canon(v, |m| {
                    format_decision(
                        label,
                        item,
                        (agent_id, agent_name),
                        m,
                        (whole_outline, ch_num),
                    )
                });
                b.asked.push((ch.heading.at, 1000 + *idx, false, r, None));
            }
        }
        if let Some(checks) = ctx.placements.checks.get(&ver) {
            for (idx, &(_, _, check)) in checks.iter().enumerate() {
                let r = with_canon(v, |m| {
                    format_check(Some(ver), check, (agent_id, agent_name), m)
                });
                b.checked.push((ch.heading.at, idx, r));
            }
        }
        if let Some(notes) = ctx.placements.notes.get(&ver) {
            for (idx, label, note) in notes {
                let r = with_canon(v, |m| format_note(label, note, (agent_id, agent_name), m));
                b.notes.push((ch.heading.at, *idx, r));
            }
        }
    }
}

fn push_proposal_lines(viewer: Option<&str>, req: &PersonRequest, items: &mut Vec<AskedEntry>) {
    for (p_idx, proposal) in req.details.proposals.iter().enumerate() {
        let rendered = with_canon(viewer, |m| format_proposal_line(req, proposal, m));
        items.push((req.details.created_at, p_idx, false, rendered, None));
    }
}

fn push_request_entries(
    ctx: &RenderCtx<'_>,
    ch: &Chapter,
    at: i64,
    req: &PersonRequest,
    items: &mut Vec<AskedEntry>,
) {
    if req.details.kind == "proposal" {
        push_proposal_lines(ctx.viewer_agent_id, req, items);
    } else if req.details.status == PersonRequestStatus::Pending {
        let rendered = with_canon(ctx.viewer_agent_id, |m| {
            format_waiting_request_whole(req, m)
        });
        let meta = ctx.query.chapter.is_none().then(|| {
            (
                ch.heading.number,
                chapter_base_name(ch),
                req.details.created_at,
                req.details.id.clone(),
            )
        });
        items.push((at, 0, true, rendered, meta));
    } else {
        let rendered = with_canon(ctx.viewer_agent_id, |m| format_asked_request_line(req, m));
        items.push((at, 0, false, rendered, None));
    }
}

fn collect_live_or_end_tail(ctx: &RenderCtx<'_>, ch: &Chapter) -> Vec<TailEntry> {
    let is_last = ctx
        .loaded
        .chapters
        .last()
        .is_some_and(|l| l.heading.number == ch.heading.number);
    let is_live = ch.heading.state == TaskOutlineChapterState::Live;
    if !is_live && !is_last {
        return Vec::new();
    }
    let whole_outline = ctx.query.chapter.is_none();
    let mut tail = Vec::new();
    if let Some(draft) = ctx.loaded.header.draft.as_ref()
        && let Some((agent_id, agent_name)) = ctx.loaded.extras.draft_author.as_ref()
    {
        let r = with_canon(ctx.viewer_agent_id, |m| {
            format_draft(
                draft,
                (agent_id, agent_name),
                m,
                (whole_outline, ch.heading.number),
            )
        });
        tail.push((false, r, None));
    }
    if !ctx.loaded.extras.is_shared_channel {
        for req in &ctx.loaded.header.proposals {
            let r = with_canon(ctx.viewer_agent_id, |m| format_proposal_batch_whole(req, m));
            let meta = whole_outline.then(|| {
                let asked_ch =
                    chapter_for_time(&ctx.loaded.chapters, req.details.created_at).unwrap_or(ch);
                (
                    asked_ch.heading.number,
                    chapter_base_name(asked_ch),
                    req.details.created_at,
                    req.details.id.clone(),
                )
            });
            tail.push((true, r, meta));
        }
        if is_live && let Some(mw) = meanwhile_block(&ctx.loaded.header.waits) {
            let len = mw.chars().count();
            tail.push((false, (mw, len, None), None));
        }
    }
    for child in &ctx.loaded.header.children {
        let r = with_canon(ctx.viewer_agent_id, |m| {
            format_waiting_or_failed_child(child, m)
        });
        tail.push((false, r, None));
    }
    tail
}

fn meanwhile_block(waits: &[PersonRequest]) -> Option<String> {
    let lines: Vec<_> = waits
        .iter()
        .filter_map(|req| {
            let mw = match req.details.words.as_ref()? {
                RequestWords::Question(q) => q.meanwhile.as_deref(),
                RequestWords::Approval(a) => a.meanwhile.as_deref(),
                _ => None,
            }?;
            Some(format!(
                "- {}: {mw}",
                req.details.key.as_deref().unwrap_or(&req.details.id)
            ))
        })
        .collect();
    (!lines.is_empty()).then(|| format!("Meanwhile:\n{}", lines.join("\n")))
}

fn format_checkpoint(cp: &Checkpoint, mode: MarkMode<'_>) -> String {
    let author = mark_agent(&cp.agent.name, Some(&cp.agent.id), mode);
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
    format!(
        "Checkpoint by {author} · {}{steps}{body}",
        format_utc_time(cp.at)
    )
}

fn format_result_line(res: &TaskResultVersion, mode: MarkMode<'_>) -> String {
    let author = mark_agent(&res.agent_name, Some(&res.agent_id), mode);
    let headline = res.result.headline.as_deref().unwrap_or_default();
    format!(
        "Result v{}: {headline} — {author} · {}",
        res.version,
        format_utc_time(res.created_at)
    )
}

fn format_verdict_line(verdict: &TaskVerdict, mode: MarkMode<'_>) -> String {
    let by = match &verdict.relay {
        Some(relay) => format!(
            "{} (relayed by {})",
            verdict.by.name,
            mark_agent(&relay.agent.name, Some(&relay.agent.id), mode)
        ),
        None => verdict.by.name.clone(),
    };
    let mut parts = vec![format!(
        "Verdict on v{}: {} by {by} · {}",
        verdict.version,
        verdict.words,
        format_utc_time(verdict.at)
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
    mode: MarkMode<'_>,
) -> String {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    if ch.heading.state == TaskOutlineChapterState::Live {
        let agent = format_holder(summary, mode, false)
            .map(|a| format!(" · {a}"))
            .unwrap_or_default();
        let cp = summary
            .latest_checkpoint
            .as_ref()
            .map(|c| format!(" · {}", c.headline))
            .unwrap_or_default();
        return format!(
            "Child {}: {title} · {}{agent}{cp}",
            summary.key,
            task_state_word(summary.state)
        );
    }
    let closed_at = ch.heading.closed_at.unwrap_or(ch.heading.at);
    let child_id = children_meta
        .values()
        .find(|row| encode_task_id(row.random_id) == summary.task_id.expose().as_str())
        .map(|row| row.id);
    let state = child_id
        .and_then(|id| children_meta.get(&id))
        .map_or(summary.state, |meta| {
            if meta
                .ended_at
                .is_some_and(|e| e.timestamp_millis() <= closed_at)
            {
                TaskState::try_from(meta.state.as_str()).unwrap_or(TaskState::Working)
            } else if meta
                .started_at
                .is_some_and(|s| s.timestamp_millis() <= closed_at)
            {
                TaskState::Working
            } else {
                TaskState::Planned
            }
        });
    let headline = child_id
        .and_then(|id| child_checkpoints.get(&id))
        .and_then(|cps| cps.iter().rfind(|(_, at)| *at <= closed_at))
        .map(|(h, _)| format!(" · {h}"))
        .unwrap_or_default();
    format!(
        "Child {}: {title} · {}{headline}",
        summary.key,
        task_state_word(state)
    )
}

fn format_waiting_or_failed_child(child: &TaskSummary, mode: MarkMode<'_>) -> String {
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
    let agent = format_holder(child, mode, false)
        .map(|a| format!(" · {a}"))
        .unwrap_or_default();
    format!(
        "Child {}: {} · {}{agent}{detail}",
        child.key,
        child.title,
        task_state_word(child.state)
    )
}

fn format_waiting_request_whole(req: &PersonRequest, mode: MarkMode<'_>) -> String {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        mode,
    );
    let waits_on = truncate_chars(
        req.details
            .waits_on
            .as_ref()
            .map_or("unassigned", |p| p.name.as_str()),
        BOUNDED_NAME_CHARS,
    );
    let mut lines = vec![format!(
        "- {key} · waiting on {waits_on} · asked by {author} · {}",
        format_utc_time(req.details.created_at)
    )];
    match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => {
            lines.push(format!("  Question: {}", q.question));
            lines.extend(q.options.iter().map(|opt| {
                let rec = if opt.recommended {
                    " (recommended)"
                } else {
                    ""
                };
                format!("  - {}{rec}", opt.label)
            }));
            lines.extend(q.why.as_ref().map(|w| format!("  Why: {w}")));
            lines.extend(q.meanwhile.as_ref().map(|m| format!("  Meanwhile: {m}")));
            lines.extend(q.if_no_answer.as_ref().map(|f| {
                format!(
                    "  If no answer by {}: {}",
                    format_utc_time(f.by.0.timestamp_millis()),
                    f.text
                )
            }));
        }
        Some(RequestWords::Approval(a)) => {
            lines.push(format!("  Approval: {}", a.action));
            lines.extend(
                a.values
                    .iter()
                    .map(|v| format!("  - {}: {}", v.name, v.value)),
            );
            lines.extend(a.meanwhile.as_ref().map(|m| format!("  Meanwhile: {m}")));
        }
        Some(RequestWords::Result(r)) => {
            lines.push(format!("  Result review v{}: {}", r.version, r.headline))
        }
        _ => {}
    }
    lines.join("\n")
}

fn format_asked_request_line(req: &PersonRequest, mode: MarkMode<'_>) -> String {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        mode,
    );
    let summary = match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => format!("Question: {}", q.question),
        Some(RequestWords::Approval(a)) => format!("Approval: {}", a.action),
        Some(RequestWords::Result(r)) => format!("Result review v{}: {}", r.version, r.headline),
        _ => req.details.kind.clone(),
    };
    format!(
        "- {key} · {summary} · asked by {author} · {}",
        format_utc_time(req.details.created_at)
    )
}

fn format_outcome_line(req: &PersonRequest, mode: MarkMode<'_>) -> String {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let time = req.decided_at.map(format_utc_time).unwrap_or_default();
    if let Some(res) = &req.details.resolution {
        let decider = match &res.relay {
            Some(relay) => format!(
                "{} (relayed by {})",
                res.by.name,
                mark_agent(&relay.agent.name, Some(&relay.agent.id), mode)
            ),
            None => res.by.name.clone(),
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

fn format_proposal_line(req: &PersonRequest, p: &KnowledgeProposal, mode: MarkMode<'_>) -> String {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let target_key = p.target.key.as_deref().unwrap_or(&p.target.id);
    let author = format_requester(
        p.requester_agent_name.as_deref(),
        p.requester_agent_id.as_deref(),
        &p.requested_by,
        mode,
    );
    format!(
        "- {key} · proposal rev {} on {target_key} ({}) · by {author}",
        p.revision,
        proposal_target_words(p)
    )
}

fn format_proposal_batch_whole(req: &PersonRequest, mode: MarkMode<'_>) -> String {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let waits_on = truncate_chars(
        req.details
            .waits_on
            .as_ref()
            .map_or("unassigned", |p| p.name.as_str()),
        BOUNDED_NAME_CHARS,
    );
    let word_items: HashMap<&str, &[String]> = match req.details.words.as_ref() {
        Some(RequestWords::Proposal(w)) => w
            .proposals
            .iter()
            .map(|i| (i.id.as_str(), i.difference.as_slice()))
            .collect(),
        _ => HashMap::new(),
    };
    let mut lines = vec![format!("- {key} · waiting proposals (waits on {waits_on})")];
    for p in &req.details.proposals {
        if p.status != PersonRequestStatus::Pending {
            lines.push(format!("  {}", format_proposal_line(req, p, mode)));
            continue;
        }
        let target_key = p.target.key.as_deref().unwrap_or(&p.target.id);
        let author = format_requester(
            p.requester_agent_name.as_deref(),
            p.requester_agent_id.as_deref(),
            &p.requested_by,
            mode,
        );
        let who = if p.rule_change {
            "Owners or Admins"
        } else {
            "Owners, Admins, or Contributors"
        };
        lines.push(format!(
            "  * rev {} on {target_key} ({}) · by {author} · who may decide: {who}",
            p.revision,
            proposal_target_words(p)
        ));
        lines.extend(p.rationale.as_ref().map(|r| format!("    Rationale: {r}")));
        if let Some(diff) = word_items.get(p.id.as_str()) {
            lines.extend(diff.iter().map(|row| format!("    Effect: {row}")));
        }
    }
    lines.join("\n")
}

fn proposal_target_words(p: &KnowledgeProposal) -> String {
    let path = p
        .base_path
        .as_deref()
        .or(p.new_path.as_deref())
        .unwrap_or_default();
    match p.base_name.as_deref().or(p.new_name.as_deref()) {
        Some(n) if !n.is_empty() && n != path => format!("{path} · {n}"),
        _ => path.to_owned(),
    }
}

fn format_decision(
    label: &str,
    item: &DecisionItem,
    (agent_id, agent_name): (&str, &str),
    mode: MarkMode<'_>,
    (whole_outline, ch_num): (bool, i64),
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), mode);
    let clean = |s: &str| {
        if whole_outline {
            s.replace("\r\n", " ").replace(['\n', '\r'], " ")
        } else {
            s.to_owned()
        }
    };
    let mut parts = vec![format!("- {label} by {author}: {}", clean(&item.choice))];
    for (prefix, opt) in [
        ("reason: ", &item.reason),
        ("ruled out: ", &item.alternatives_ruled_out),
        ("dead ends: ", &item.dead_ends),
    ] {
        if let Some(val) = opt {
            parts.push(format!("{prefix}{}", clean(val)));
        }
    }
    let text = parts.join(" · ");
    if whole_outline && text.chars().count() > WHOLE_DECISION_MAX_CHARS {
        let suffix = format!(" … (ask for chapter {ch_num})");
        let keep = WHOLE_DECISION_MAX_CHARS.saturating_sub(suffix.chars().count());
        return format!("{}{suffix}", text.chars().take(keep).collect::<String>());
    }
    text
}

fn format_check(
    ver: Option<i64>,
    check: &VerifiedItem,
    (agent_id, agent_name): (&str, &str),
    mode: MarkMode<'_>,
) -> String {
    let marked = match mode {
        MarkMode::None => false,
        MarkMode::Viewer(v) => v == agent_id,
        MarkMode::WorstCase => true,
    };
    let state_line = if marked && check.state_line == format!("{agent_name} says it passes") {
        "you say it passes".to_owned()
    } else if marked && check.state_line == format!("failure reported by {agent_name}") {
        format!("failure reported by {agent_name} (you)")
    } else {
        check.state_line.clone()
    };
    let ver_label = ver.map_or_else(|| "so far".to_owned(), |v| format!("v{v}"));
    let evidence = check.evidence.as_deref().unwrap_or("no evidence linked");
    format!(
        "- {} ({ver_label}): {} · {state_line} · {evidence}",
        check.key, check.what
    )
}

fn format_check_outcome(ver: i64, key: &str, o: &VerifiedOutcome, mode: MarkMode<'_>) -> String {
    let by = if o.by.kind == VerifiedActorKind::Agent {
        mark_agent(&o.by.name, Some(&o.by.id), mode)
    } else {
        o.by.name.clone()
    };
    let verdict = if o.pass { "pass" } else { "fail" };
    let evidence = o.evidence.as_deref().unwrap_or("no evidence linked");
    let note = o
        .note
        .as_deref()
        .map(|n| format!(" · {n}"))
        .unwrap_or_default();
    format!(
        "- {key} (v{ver}) outcome: {verdict} by {by} · {evidence}{note} · {}",
        format_utc_time(o.at)
    )
}

fn format_file_line(summary: &SpaceFileSummary, mode: MarkMode<'_>) -> String {
    let author = mark_agent(&summary.file.agent_name, Some(&summary.file.agent_id), mode);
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

fn format_link_status_line(summary: &SpaceFileSummary, mode: MarkMode<'_>) -> String {
    let author = mark_agent(&summary.file.agent_name, Some(&summary.file.agent_id), mode);
    let link = summary.file.link.as_ref();
    let status = link.and_then(|l| l.status.as_deref()).unwrap_or_default();
    let time = link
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
    mode: MarkMode<'_>,
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), mode);
    let kind = if note.kind == OpenNoteKind::Note {
        "note"
    } else {
        "watch_for"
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
    mode: MarkMode<'_>,
    whole_ch: (bool, i64),
) -> String {
    let author = mark_agent(agent_name, Some(agent_id), mode);
    let mut lines = vec![format!("Result so far by {author}:")];
    lines.extend(draft.headline.as_ref().map(|h| format!("  Headline: {h}")));
    lines.extend(draft.decisions.iter().enumerate().map(|(i, item)| {
        let label = format!("the {} decision so far", ordinal(i + 1));
        format!(
            "  {}",
            format_decision(&label, item, (agent_id, agent_name), mode, whole_ch)
        )
    }));
    lines.extend(
        draft
            .verified
            .iter()
            .map(|c| format!("  {}", format_check(None, c, (agent_id, agent_name), mode))),
    );
    lines.extend(draft.open.iter().enumerate().map(|(i, n)| {
        let label = format!("the {} note so far", ordinal(i + 1));
        format!("  {}", format_note(&label, n, (agent_id, agent_name), mode))
    }));
    lines.extend(draft.next.as_ref().map(|n| format!("  Next: {n}")));
    lines.join("\n")
}

fn format_holder(summary: &TaskSummary, mode: MarkMode<'_>, truncate: bool) -> Option<String> {
    let name = summary
        .holder
        .as_deref()
        .or(summary.agent_name.as_deref())?;
    let id = summary.holder_id.as_deref().or(summary.agent_id.as_deref());
    let name = if truncate {
        truncate_chars(name, BOUNDED_NAME_CHARS)
    } else {
        name.to_owned()
    };
    Some(mark_agent(&name, id, mode))
}

fn format_requester(
    agent_name: Option<&str>,
    agent_id: Option<&str>,
    person: &str,
    mode: MarkMode<'_>,
) -> String {
    match agent_name {
        Some(agent) => format!("{} for {person}", mark_agent(agent, agent_id, mode)),
        None => person.to_owned(),
    }
}

fn mark_agent(name: &str, agent_id: Option<&str>, mode: MarkMode<'_>) -> String {
    let marked = match mode {
        MarkMode::None => false,
        MarkMode::Viewer(v) => agent_id == Some(v),
        MarkMode::WorstCase => agent_id.is_some(),
    };
    if marked {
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
    let num = OutlineRead::chapter_at(chapters, at);
    chapters.get(usize::try_from(num - 1).ok()?)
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
    format!(
        "{}…",
        text.chars().take(max.saturating_sub(1)).collect::<String>()
    )
}
