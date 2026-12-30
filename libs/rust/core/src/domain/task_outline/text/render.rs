use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::DateTime;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lorebay_messages::{TimeStyle, agent_time};
use uuid::Uuid;

use super::super::{Chapter, OutlineRead, TaskOutlineChapterState, TaskOutlineContent as Content};
use super::fit::{ChapterItem, OUTLINE_TEXT_MAX_CHARS, Section, WaitingMeta, WholeChapter};
use super::marked::Marked;
use super::{LoadedOutline, Records, TextQuery};
use crate::domain::agent_waiting::generic_waiting_sentence;
use crate::domain::format_count;
use crate::domain::person_request_list::RequestWords;
use crate::domain::stored::stored_id;
use crate::entity::space_task;
use crate::repository::OutlineChildRow;
use crate::{
    AgentFileRole, Checkpoint, DecisionItem, KnowledgeProposal, LinkReport, OpenNote, OpenNoteKind,
    PersonRequest, PersonRequestStatus, SpaceFileSummary, TaskResult, TaskResultVersion, TaskState,
    TaskSummary, TaskVerdict, VerifiedActorKind, VerifiedItem, VerifiedOutcome, encode_task_id,
};

const BOUNDED_NAME_CHARS: usize = 100;
const BOUNDED_TITLE_CHARS: usize = 200;
// Every server must cut and shorten identically so shared revision numbers stay valid.
const WHOLE_DECISION_MAX_CHARS: usize = 2_000;

#[derive(Clone, Copy)]
pub(super) struct AgentForms<'a> {
    pub names: &'a HashMap<Uuid, String>,
    pub viewer: Option<&'a str>,
    pub zone: &'a TimeZone,
}

impl AgentForms<'_> {
    /// The shared form of an agent's name; a person keeps the name its record holds.
    fn name<'a>(&'a self, id: Option<&str>, recorded: &'a str) -> &'a str {
        id.and_then(stored_id)
            .and_then(|id| self.names.get(&id))
            .map_or(recorded, String::as_str)
    }

    fn is_viewer(&self, id: &str) -> bool {
        self.viewer == Some(id)
    }

    fn time(&self, prefix: &str, millis: i64) -> Marked {
        let at = DateTime::from_timestamp_millis(millis).unwrap_or_default();
        let clock = agent_time(at, self.zone, TimeStyle::Offset);
        Marked::from(prefix).then(Marked::mark(clock, "", false))
    }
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
    agents: AgentForms<'_>,
) -> Marked {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    let state_word = task_state_word(state);
    let sponsor = truncate_chars(&summary.person, BOUNDED_NAME_CHARS);
    let head = Marked::from(format!("{} · {title} · {state_word}", summary.key));
    match format_holder(summary, agents, true) {
        Some(agent) => head.then(" · ").then(agent),
        None => head,
    }
    .then(format!(" · for {sponsor}"))
}

pub(super) fn format_end_line(
    summary: &TaskSummary,
    task: &space_task::Model,
    agents: AgentForms<'_>,
) -> Option<String> {
    match summary.state {
        TaskState::Done => {
            let time = task
                .ended_at
                .map(|at| agents.time(" · ", at.timestamp_millis()).written())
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
    agents: AgentForms<'_>,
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
        agents,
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
    agents: AgentForms<'a>,
    placements: &'a ResultPlacements<'a>,
}

struct ResultPlacements<'a> {
    result_chapter: BTreeMap<i64, (i64, &'a str, &'a str)>,
    decisions: BTreeMap<i64, Vec<(usize, String, &'a DecisionItem)>>,
    notes: BTreeMap<i64, Vec<(usize, String, &'a OpenNote)>>,
    checks: BTreeMap<i64, Vec<(i64, Uuid, &'a VerifiedItem)>>,
}

pub(in crate::domain) fn ordinal(n: usize) -> String {
    match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => format!("{n}th"),
        (1, _) => format!("{n}st"),
        (2, _) => format!("{n}nd"),
        (3, _) => format!("{n}rd"),
        _ => format!("{n}th"),
    }
}

fn collect_placements<'a>(records: &'a super::Records) -> ResultPlacements<'a> {
    let mut result_chapter = BTreeMap::new();
    let mut raw_decisions: BTreeMap<i64, Vec<(i64, Uuid, &'a DecisionItem)>> = BTreeMap::new();
    let mut raw_notes: BTreeMap<i64, Vec<(i64, Uuid, &'a OpenNote)>> = BTreeMap::new();
    let mut checks: BTreeMap<i64, Vec<(i64, Uuid, &'a VerifiedItem)>> = BTreeMap::new();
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
    raw: BTreeMap<i64, Vec<(i64, Uuid, &'a T)>>,
    noun: &str,
) -> BTreeMap<i64, Vec<(usize, String, &'a T)>> {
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

// Unique tie-breaker across records and result versions: (at, kind_rank, result_version, index, id).
type BucketSortKey = (i64, u8, i64, usize, Uuid);
type TimedEntry = (BucketSortKey, Marked);
type AskedEntry = (BucketSortKey, bool, Marked, Option<WaitingMeta>);
type TailEntry = (bool, Marked, Option<WaitingMeta>);

#[derive(Default)]
struct ChapterBuckets {
    events: Vec<(i64, Marked)>,
    asked: Vec<AskedEntry>,
    checked: Vec<TimedEntry>,
    files: Vec<TimedEntry>,
    notes: Vec<TimedEntry>,
}

fn push_item(
    items: &mut Vec<ChapterItem>,
    ch_num: i64,
    (section, kind_rank, at, is_waiting): (Section, u8, i64, bool),
    text: Marked,
    waiting: Option<WaitingMeta>,
) {
    let seq = items.len() + 1;
    items.push(ChapterItem {
        section,
        is_waiting,
        rank: (ch_num, kind_rank, at, seq),
        text,
        waiting,
    });
}

fn render_one_chapter(ctx: &RenderCtx<'_>, ch: &Chapter) -> RenderedChapter {
    let ch_num = ch.heading.number;
    let is_live = ch.heading.state == TaskOutlineChapterState::Live;
    let mut items = Vec::new();
    let has_cp = ctx.loaded.checkpoints.get(&ch.id).is_some_and(|cp| {
        let r = format_checkpoint(cp, ctx.agents);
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
        chapter_base_name(ch, ctx.agents),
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
    b.asked.sort_by_key(|(key, _, _, _)| *key);
    if newest {
        b.asked.reverse();
    }
    for (key, is_wait, r, waiting) in b.asked {
        push_item(
            items,
            ch_num,
            (Section::Asked, 2, key.0, is_wait),
            r,
            waiting,
        );
    }
    for (section, rank, mut list) in [
        (Section::Checked, 3, b.checked),
        (Section::Files, 4, b.files),
        (Section::Notes, 5, b.notes),
    ] {
        list.sort_by_key(|(key, _)| *key);
        if newest {
            list.reverse();
        }
        for (key, r) in list {
            push_item(items, ch_num, (section, rank, key.0, false), r, None);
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
    let v = ctx.agents;
    let mut b = ChapterBuckets::default();
    let mut seen = HashSet::new();
    let range = (ch_num, 0, i64::MIN, Uuid::nil())..=(ch_num, u8::MAX, i64::MAX, Uuid::max());
    for (&(_, _, at, id), content) in ctx.loaded.records.range(range) {
        match content {
            Content::Result(r) => b.events.push((at, format_result_line(r, v))),
            Content::Verdict(vd) => b.events.push((at, format_verdict_line(vd, v))),
            Content::Child(c) => b.events.push((
                at,
                format_child_in_chapter(
                    c,
                    ch,
                    &ctx.loaded.extras.children_meta,
                    &ctx.loaded.child_checkpoints,
                    v,
                ),
            )),
            Content::Request(req) if !ctx.loaded.extras.is_shared_channel => {
                seen.insert(req.details.id.as_str());
                push_request_entries(ctx, ch, (at, id), req, &mut b.asked);
            }
            Content::Outcome(req) if !ctx.loaded.extras.is_shared_channel => {
                b.asked
                    .push(((at, 1, 0, 0, id), false, format_outcome_line(req, v), None));
            }
            Content::VerificationOutcome(ver, key, o) => {
                b.checked
                    .push(((at, 1, *ver, 0, id), format_check_outcome(*ver, key, o, v)));
            }
            Content::File(f) => b.files.push(((at, 0, 0, 0, id), format_file_line(f, v))),
            Content::LinkStatus(f) => {
                b.files
                    .push(((at, 1, 0, 0, id), format_link_status_line(f, v)));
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
                    (&ctx.loaded.slugs.0, &ctx.read.caller.tenant_id),
                    Some(&ctx.loaded.slugs.1),
                    &id.to_string(),
                    Some(key),
                );
                let meta = whole_outline.then(|| {
                    (
                        ch_num,
                        chapter_base_name(ch, ctx.agents),
                        *at,
                        id.to_string(),
                    )
                });
                asked.push(((*at, 0, 0, 0, *id), true, line.into(), meta));
            }
        }
        return;
    }
    for req in &ctx.loaded.header.proposals {
        if !seen.contains(req.details.id.as_str())
            && chapter_for_time(&ctx.loaded.chapters, req.details.created_at)
                .is_some_and(|c| c.heading.number == ch_num)
        {
            let id = stored_id(&req.details.id).unwrap_or_default();
            push_proposal_lines(ctx.agents, id, req, asked);
        }
    }
}

fn collect_chapter_results(ctx: &RenderCtx<'_>, ch: &Chapter, b: &mut ChapterBuckets) {
    let ch_num = ch.heading.number;
    let v = ctx.agents;
    let whole_outline = ctx.query.chapter.is_none();
    for (&ver, &(res_ch, agent_id, agent_name)) in &ctx.placements.result_chapter {
        if res_ch != ch_num {
            continue;
        }
        if let Some(decisions) = ctx.placements.decisions.get(&ver) {
            for (idx, label, item) in decisions {
                let r = format_decision(
                    label,
                    item,
                    (agent_id, agent_name),
                    v,
                    (whole_outline, ch_num),
                );
                b.asked
                    .push(((ch.heading.at, 2, ver, *idx, Uuid::nil()), false, r, None));
            }
        }
        if let Some(checks) = ctx.placements.checks.get(&ver) {
            for (idx, &(_, _, check)) in checks.iter().enumerate() {
                let r = format_check(Some(ver), check, (agent_id, agent_name), v);
                b.checked
                    .push(((ch.heading.at, 0, ver, idx, Uuid::nil()), r));
            }
        }
        if let Some(notes) = ctx.placements.notes.get(&ver) {
            for (idx, label, note) in notes {
                let r = format_note(label, note, (agent_id, agent_name), v);
                b.notes
                    .push(((ch.heading.at, 0, ver, *idx, Uuid::nil()), r));
            }
        }
    }
}

fn push_proposal_lines(
    agents: AgentForms<'_>,
    id: Uuid,
    req: &PersonRequest,
    items: &mut Vec<AskedEntry>,
) {
    for (p_idx, proposal) in req.details.proposals.iter().enumerate() {
        let rendered = format_proposal_line(req, proposal, agents);
        items.push((
            (req.details.created_at, 0, 0, p_idx, id),
            false,
            rendered,
            None,
        ));
    }
}

fn push_request_entries(
    ctx: &RenderCtx<'_>,
    ch: &Chapter,
    (at, id): (i64, Uuid),
    req: &PersonRequest,
    items: &mut Vec<AskedEntry>,
) {
    if req.details.kind == "proposal" {
        push_proposal_lines(ctx.agents, id, req, items);
    } else if req.details.status == PersonRequestStatus::Pending {
        let rendered = format_waiting_request_whole(req, ctx.agents);
        let meta = ctx.query.chapter.is_none().then(|| {
            (
                ch.heading.number,
                chapter_base_name(ch, ctx.agents),
                req.details.created_at,
                req.details.id.clone(),
            )
        });
        items.push(((at, 0, 0, 0, id), true, rendered, meta));
    } else {
        let rendered = format_asked_request_line(req, ctx.agents);
        items.push(((at, 0, 0, 0, id), false, rendered, None));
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
        let r = format_draft(
            draft,
            (agent_id, agent_name),
            ctx.agents,
            (whole_outline, ch.heading.number),
        );
        tail.push((false, r, None));
    }
    if !ctx.loaded.extras.is_shared_channel {
        for req in &ctx.loaded.header.proposals {
            let r = format_proposal_batch_whole(req, ctx.agents);
            let meta = whole_outline.then(|| {
                let asked_ch =
                    chapter_for_time(&ctx.loaded.chapters, req.details.created_at).unwrap_or(ch);
                (
                    asked_ch.heading.number,
                    chapter_base_name(asked_ch, ctx.agents),
                    req.details.created_at,
                    req.details.id.clone(),
                )
            });
            tail.push((true, r, meta));
        }
        if is_live && let Some(mw) = meanwhile_block(&ctx.loaded.header.waits) {
            tail.push((false, mw.into(), None));
        }
    }
    for child in &ctx.loaded.header.children {
        let r = format_waiting_or_failed_child(child, ctx.agents);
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

fn format_checkpoint(cp: &Checkpoint, agents: AgentForms<'_>) -> Marked {
    let author = mark_agent(&cp.agent.name, Some(&cp.agent.id), agents);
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
    Marked::from("Checkpoint by ")
        .then(author)
        .then(agents.time(" · ", cp.at))
        .then(format!("{steps}{body}"))
}

fn format_result_line(res: &TaskResultVersion, agents: AgentForms<'_>) -> Marked {
    let author = mark_agent(&res.agent_name, Some(&res.agent_id), agents);
    let headline = res.result.headline.as_deref().unwrap_or_default();
    Marked::from(format!("Result v{}: {headline} — ", res.version))
        .then(author)
        .then(agents.time(" · ", res.created_at))
}

fn format_verdict_line(verdict: &TaskVerdict, agents: AgentForms<'_>) -> Marked {
    let by = match &verdict.relay {
        Some(relay) => Marked::from(format!("{} (relayed by ", verdict.by.name))
            .then(mark_agent(&relay.agent.name, Some(&relay.agent.id), agents))
            .then(")"),
        None => verdict.by.name.as_str().into(),
    };
    let head = Marked::from(format!(
        "Verdict on v{}: {} by ",
        verdict.version, verdict.words
    ));
    let mut parts = vec![agents.time("", verdict.at)];
    if let Some(reason) = &verdict.reason {
        parts.push(format!("reason: {reason}").into());
    }
    if let Some(decline_of) = &verdict.decline_of {
        parts.push(format!("of {}", decline_of.key).into());
    }
    if let Some(voided) = &verdict.voided_by {
        parts.push(format!("voided by {}", voided.name).into());
    }
    head.then(by).then(" · ").then(Marked::join(parts, " · "))
}

fn format_child_in_chapter(
    summary: &TaskSummary,
    ch: &Chapter,
    children_meta: &HashMap<Uuid, OutlineChildRow>,
    child_checkpoints: &HashMap<Uuid, Vec<(String, i64)>>,
    agents: AgentForms<'_>,
) -> Marked {
    let title = truncate_chars(&summary.title, BOUNDED_TITLE_CHARS);
    if ch.heading.state == TaskOutlineChapterState::Live {
        let agent = format_holder(summary, agents, false)
            .map(|a| Marked::from(" · ").then(a))
            .unwrap_or_default();
        let cp = summary
            .latest_checkpoint
            .as_ref()
            .map(|c| format!(" · {}", c.headline))
            .unwrap_or_default();
        return Marked::from(format!(
            "Child {}: {title} · {}",
            summary.key,
            task_state_word(summary.state)
        ))
        .then(agent)
        .then(cp);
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
    Marked::from(format!(
        "Child {}: {title} · {}{headline}",
        summary.key,
        task_state_word(state)
    ))
}

fn format_waiting_or_failed_child(child: &TaskSummary, agents: AgentForms<'_>) -> Marked {
    let detail = child
        .waiting_request
        .as_ref()
        .and_then(crate::RequestRead::full)
        .and_then(|req| {
            req.waits_on
                .as_ref()
                .map(|p| format!(" · waits on {} ({})", p.name, req.key))
        })
        .or_else(|| child.state_reason.as_ref().map(|r| format!(" · {r}")))
        .unwrap_or_default();
    let agent = format_holder(child, agents, false)
        .map(|a| Marked::from(" · ").then(a))
        .unwrap_or_default();
    Marked::from(format!(
        "Child {}: {} · {}",
        child.key,
        child.title,
        task_state_word(child.state)
    ))
    .then(agent)
    .then(detail)
}

fn format_waiting_request_whole(req: &PersonRequest, agents: AgentForms<'_>) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        agents,
    );
    let waits_on = truncate_chars(
        req.details
            .waits_on
            .as_ref()
            .map_or("unassigned", |p| p.name.as_str()),
        BOUNDED_NAME_CHARS,
    );
    let head = Marked::from(format!("- {key} · waiting on {waits_on} · asked by "))
        .then(author)
        .then(agents.time(" · ", req.details.created_at));
    let mut lines = Vec::new();
    let mut deadline = Marked::default();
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
            if let Some(f) = &q.if_no_answer {
                deadline = agents
                    .time("\n  If no answer by ", f.by.0.timestamp_millis())
                    .then(format!(": {}", f.text));
            }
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
    lines
        .into_iter()
        .fold(head, |all, line| all.then("\n").then(line))
        .then(deadline)
}

fn format_asked_request_line(req: &PersonRequest, agents: AgentForms<'_>) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        agents,
    );
    let summary = match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => format!("Question: {}", q.question),
        Some(RequestWords::Approval(a)) => format!("Approval: {}", a.action),
        Some(RequestWords::Result(r)) => format!("Result review v{}: {}", r.version, r.headline),
        _ => req.details.kind.clone(),
    };
    Marked::from(format!("- {key} · {summary} · asked by "))
        .then(author)
        .then(agents.time(" · ", req.details.created_at))
}

fn format_outcome_line(req: &PersonRequest, agents: AgentForms<'_>) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let time = req
        .decided_at
        .map(|at| agents.time("", at))
        .unwrap_or_default();
    if let Some(res) = &req.details.resolution {
        let decider = match (&res.by, &res.relay) {
            (Some(by), Some(relay)) => Marked::from(format!("{} (relayed by ", by.name))
                .then(mark_agent(&relay.agent.name, Some(&relay.agent.id), agents))
                .then(")"),
            (Some(by), None) => by.name.as_str().into(),
            (None, Some(relay)) => Marked::from("system (relayed by ")
                .then(mark_agent(&relay.agent.name, Some(&relay.agent.id), agents))
                .then(")"),
            (None, None) => "system".into(),
        };
        return Marked::from(format!("- {key} resolved by "))
            .then(decider)
            .then(format!(": {} · ", res.outcome))
            .then(time);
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
    Marked::from(format!("- {key} {status} by {decider} · ")).then(time)
}

fn format_proposal_line(
    req: &PersonRequest,
    p: &KnowledgeProposal,
    agents: AgentForms<'_>,
) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let target_key = p.target.key.as_deref().unwrap_or(&p.target.id);
    let author = format_requester(
        p.requester_agent_name.as_deref(),
        p.requester_agent_id.as_deref(),
        &p.requested_by,
        agents,
    );
    Marked::from(format!(
        "- {key} · proposal rev {} on {target_key} ({}) · by ",
        p.revision,
        p.erased.as_ref().map_or_else(
            || proposal_target_words(p),
            |erased| erased.words().english()
        )
    ))
    .then(author)
}

fn format_proposal_batch_whole(req: &PersonRequest, agents: AgentForms<'_>) -> Marked {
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
    let mut lines = vec![Marked::from(format!(
        "- {key} · waiting proposals (waits on {waits_on})"
    ))];
    for p in &req.details.proposals {
        if p.status != PersonRequestStatus::Pending {
            lines.push(Marked::from("  ").then(format_proposal_line(req, p, agents)));
            continue;
        }
        let target_key = p.target.key.as_deref().unwrap_or(&p.target.id);
        let author = format_requester(
            p.requester_agent_name.as_deref(),
            p.requester_agent_id.as_deref(),
            &p.requested_by,
            agents,
        );
        let who = if p.rule_change {
            "Owners or Admins"
        } else {
            "Owners, Admins, or Contributors"
        };
        let head = Marked::from(format!(
            "  * rev {} on {target_key} ({}) · by ",
            p.revision,
            proposal_target_words(p)
        ));
        lines.push(head.then(author).then(format!(" · who may decide: {who}")));
        lines.extend(
            p.rationale
                .as_ref()
                .map(|r| format!("    Rationale: {r}").into()),
        );
        if let Some(diff) = word_items.get(p.id.as_str()) {
            lines.extend(diff.iter().map(|row| format!("    Effect: {row}").into()));
        }
    }
    Marked::join(lines, "\n")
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
    agents: AgentForms<'_>,
    (whole_outline, ch_num): (bool, i64),
) -> Marked {
    let author = mark_agent(agent_name, Some(agent_id), agents);
    let clean = |s: &str| {
        if whole_outline {
            s.replace("\r\n", " ").replace(['\n', '\r'], " ")
        } else {
            s.to_owned()
        }
    };
    let mut parts = vec![clean(&item.choice)];
    for (prefix, opt) in [
        ("reason: ", &item.reason),
        ("ruled out: ", &item.alternatives_ruled_out),
        ("dead ends: ", &item.dead_ends),
    ] {
        if let Some(val) = opt {
            parts.push(format!("{prefix}{}", clean(val)));
        }
    }
    let line = Marked::from(format!("- {label} by "))
        .then(author)
        .then(format!(": {}", parts.join(" · ")));
    if whole_outline && line.chars() > WHOLE_DECISION_MAX_CHARS {
        let suffix = format!(" … (ask for chapter {ch_num})");
        let keep = WHOLE_DECISION_MAX_CHARS.saturating_sub(suffix.chars().count());
        return line.truncated(keep).then(suffix);
    }
    line
}

fn format_check(
    ver: Option<i64>,
    check: &VerifiedItem,
    (agent_id, agent_name): (&str, &str),
    agents: AgentForms<'_>,
) -> Marked {
    let state_line = if check.state_line == format!("{agent_name} says it passes") {
        let name = agents.name(Some(agent_id), agent_name);
        Marked::mark(
            format!("{name} says it passes"),
            "you say it passes",
            agents.is_viewer(agent_id),
        )
    } else if check.state_line == format!("failure reported by {agent_name}") {
        let reporter = Marked::from("failure reported by ");
        reporter.then(mark_agent(agent_name, Some(agent_id), agents))
    } else {
        check.state_line.as_str().into()
    };
    let ver_label = ver.map_or_else(|| "so far".to_owned(), |v| format!("v{v}"));
    let evidence = check
        .evidence_tombstone
        .as_ref()
        .map(|tombstone| tombstone.tombstone.as_str())
        .or(check.evidence.as_deref())
        .unwrap_or("no evidence linked");
    Marked::from(format!("- {} ({ver_label}): {} · ", check.key, check.what))
        .then(state_line)
        .then(format!(" · {evidence}"))
}

fn format_check_outcome(
    ver: i64,
    key: &str,
    o: &VerifiedOutcome,
    agents: AgentForms<'_>,
) -> Marked {
    let agent_id = (o.by.kind == VerifiedActorKind::Agent).then_some(o.by.id.as_str());
    let by = mark_agent(&o.by.name, agent_id, agents);
    let verdict = if o.pass { "pass" } else { "fail" };
    let evidence = o.evidence.as_deref().unwrap_or("no evidence linked");
    let note = o
        .note
        .as_deref()
        .map(|n| format!(" · {n}"))
        .unwrap_or_default();
    Marked::from(format!("- {key} (v{ver}) outcome: {verdict} by "))
        .then(by)
        .then(format!(" · {evidence}{note}"))
        .then(agents.time(" · ", o.at))
}

pub(super) fn pre_start_text(
    task_line: Marked,
    records: &Records,
    agents: AgentForms<'_>,
    newest: bool,
) -> String {
    let mut files: Vec<_> = records
        .values()
        .filter_map(|content| match content {
            Content::File(file) if file.file.added_by.is_some() => Some(file.as_ref()),
            _ => None,
        })
        .collect();
    if files.is_empty() {
        return task_line.written();
    }
    if newest {
        files.reverse();
    }
    let heading = Marked::from("\nFiles and links:");
    let omitted = Marked::from("More files are listed on the task.");
    let mut used = task_line.chars() + heading.chars() + omitted.chars() + 2;
    let mut lines = vec![task_line, heading];
    for file in files {
        let line = format_file_line(file, agents);
        used += line.chars() + 1;
        if used > OUTLINE_TEXT_MAX_CHARS {
            lines.push(omitted);
            break;
        }
        lines.push(line);
    }
    Marked::join(lines, "\n").written()
}

fn format_link_reports_line(reports: &[LinkReport], zone: &TimeZone) -> Option<String> {
    if reports.is_empty() {
        return None;
    }
    let names: Vec<String> = reports
        .iter()
        .map(|report| {
            if report.former {
                format!("{} · former member", report.name)
            } else {
                report.name.clone()
            }
        })
        .collect();
    let mut dates = Vec::new();
    for report in reports {
        let at = DateTime::from_timestamp_millis(report.reported_at).unwrap_or_default();
        let day = Timestamp::from_millisecond(at.timestamp_millis())
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(zone.clone())
            .strftime("%b %-d")
            .to_string();
        if !dates.contains(&day) {
            dates.push(day);
        }
    }
    let when = dates.join(", ");
    let who = match names.as_slice() {
        [one] => return Some(format!("{one} can't open this · {when}")),
        [first, last] => format!("{first} and {last}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
        [] => return None,
    };
    Some(format!("{who} can't open this · reported {when}"))
}

fn format_file_line(summary: &SpaceFileSummary, agents: AgentForms<'_>) -> Marked {
    let author = format_requester(
        summary.file.agent_name.as_deref(),
        summary.file.agent_id.as_deref(),
        summary
            .file
            .added_by
            .as_ref()
            .map_or("", |person| &person.name),
        agents,
    );
    if let Some(link) = &summary.file.link {
        let ver = link
            .version
            .as_deref()
            .map(|v| format!(" · {v}"))
            .unwrap_or_default();
        let reported = format_link_reports_line(&link.reports, agents.zone)
            .map(|line| format!(" · {line}"))
            .unwrap_or_default();
        return Marked::from(format!(
            "- {} · link {}{ver} · {} · by ",
            summary.file.key, link.address, summary.name
        ))
        .then(author)
        .then(reported);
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
    Marked::from(format!(
        "- {}{ver} · {}{role} · by ",
        summary.file.key, summary.name
    ))
    .then(author)
}

fn format_link_status_line(summary: &SpaceFileSummary, agents: AgentForms<'_>) -> Marked {
    let author = mark_agent(
        summary.file.agent_name.as_deref().unwrap_or_default(),
        summary.file.agent_id.as_deref(),
        agents,
    );
    let link = summary.file.link.as_ref();
    let status = link.and_then(|l| l.status.as_deref()).unwrap_or_default();
    let time = link
        .and_then(|l| l.status_at)
        .map(|at| agents.time(" · ", at))
        .unwrap_or_default();
    let reported = link
        .and_then(|l| format_link_reports_line(&l.reports, agents.zone))
        .map(|line| format!(" · {line}"))
        .unwrap_or_default();
    Marked::from(format!(
        "- {} link status: {status} · by ",
        summary.file.key
    ))
    .then(author)
    .then(time)
    .then(reported)
}

fn format_note(
    label: &str,
    note: &OpenNote,
    (agent_id, agent_name): (&str, &str),
    agents: AgentForms<'_>,
) -> Marked {
    let author = mark_agent(agent_name, Some(agent_id), agents);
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
    Marked::from(format!("- {label} ({kind}) by "))
        .then(author)
        .then(format!(": {}{if_happens}{passage}", note.text))
}

fn format_draft(
    draft: &TaskResult,
    (agent_id, agent_name): (&str, &str),
    agents: AgentForms<'_>,
    whole_ch: (bool, i64),
) -> Marked {
    let author = mark_agent(agent_name, Some(agent_id), agents);
    let head = Marked::from("Result so far by ").then(author).then(":");
    let mut lines: Vec<Marked> = Vec::new();
    lines.extend(
        draft
            .headline
            .as_ref()
            .map(|h| format!("Headline: {h}").into()),
    );
    lines.extend(draft.decisions.iter().enumerate().map(|(i, item)| {
        let label = format!("the {} decision so far", ordinal(i + 1));
        format_decision(&label, item, (agent_id, agent_name), agents, whole_ch)
    }));
    lines.extend(
        draft
            .verified
            .iter()
            .map(|c| format_check(None, c, (agent_id, agent_name), agents)),
    );
    lines.extend(draft.open.iter().enumerate().map(|(i, n)| {
        let label = format!("the {} note so far", ordinal(i + 1));
        format_note(&label, n, (agent_id, agent_name), agents)
    }));
    lines.extend(draft.next.as_ref().map(|n| format!("Next: {n}").into()));
    lines
        .into_iter()
        .fold(head, |all, line| all.then("\n  ").then(line))
}

fn format_holder(summary: &TaskSummary, agents: AgentForms<'_>, truncate: bool) -> Option<Marked> {
    let name = summary
        .holder
        .as_deref()
        .or(summary.agent_name.as_deref())?;
    let id = summary.holder_id.as_deref().or(summary.agent_id.as_deref());
    let name = agents.name(id, name);
    let name = if truncate {
        truncate_chars(name, BOUNDED_NAME_CHARS)
    } else {
        name.to_owned()
    };
    Some(marked_name(&name, id, agents))
}

fn format_requester(
    agent_name: Option<&str>,
    agent_id: Option<&str>,
    person: &str,
    agents: AgentForms<'_>,
) -> Marked {
    match agent_name {
        Some(agent) => mark_agent(agent, agent_id, agents),
        None => person.into(),
    }
}

fn mark_agent(recorded: &str, agent_id: Option<&str>, agents: AgentForms<'_>) -> Marked {
    marked_name(agents.name(agent_id, recorded), agent_id, agents)
}

fn marked_name(name: &str, agent_id: Option<&str>, agents: AgentForms<'_>) -> Marked {
    let name = Marked::from(name);
    match agent_id {
        Some(id) => name.then(Marked::mark("", " (you)", agents.is_viewer(id))),
        None => name,
    }
}

fn chapter_base_name(ch: &Chapter, agents: AgentForms<'_>) -> String {
    if ch.heading.number == 1 {
        agents.time("Starting · since ", ch.heading.at).written()
    } else {
        truncate_chars(&ch.heading.headline, BOUNDED_TITLE_CHARS)
    }
}

fn chapter_for_time(chapters: &[Chapter], at: i64) -> Option<&Chapter> {
    let num = OutlineRead::chapter_at(chapters, at);
    chapters.get(usize::try_from(num - 1).ok()?)
}

fn count_in_words(count: usize) -> String {
    match count {
        0 => "no records".to_owned(),
        1 => "1 record".to_owned(),
        n => format!("{} records", format_count(n)),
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
