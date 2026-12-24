use std::collections::{BTreeSet, HashMap};
use std::mem::take;

use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::fit::{SingleChapterInput, WholeOutlineInput, fit_single_chapter, fit_whole_outline};
use self::render::{
    RenderInput, format_end_line, format_task_line, render_chapters, render_waiting_blocks,
};
use self::revision::{RebuiltChanges, issue_revision, open_and_read_changes};
use super::super::people::people_names;
use super::super::spaces::{space_identity, space_namespace};
use super::super::stored::wire_time;
use super::cursor::{invalid, number, text};
use super::records::{OutlineExtras, Records};
use super::{
    Chapter, KeyKind, OutlineRead, PageArgument, Position, STARTING_CHAPTER, TaskError,
    TaskOutlineChapterState, TaskOutlineContent as Content, TaskOutlineHeader, TaskTarget,
    can_read_live_task, encode_task_id, format_key, named_checkpoint, readable_task, task_in_space,
};
use crate::repository::OutlineChildRow;
use crate::{
    CallTarget, Caller, Checkpoint, LibraryState, PersonRequestPerson, PersonRequestStatus,
    TaskState,
};

mod fit;
mod render;
mod revision;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub struct TaskOutlineTextInput {
    pub chapter: Option<PageArgument>,
    pub part: Option<PageArgument>,
    pub revision: Option<PageArgument>,
    pub order: Option<PageArgument>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutlineTextChapter {
    pub number: i64,
    pub name: String,
    pub state: TaskOutlineChapterState,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutlineText {
    pub kind: &'static str,
    pub task_id: String,
    pub key: String,
    pub revision: String,
    pub part: usize,
    pub parts: usize,
    pub text: String,
    pub chapters: Vec<TaskOutlineTextChapter>,
}

/// Reads a task's outline as capped text, one chapter, or one part of a saved revision.
pub async fn read_task_outline_text(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: TaskOutlineTextInput,
) -> Result<TaskOutlineText, TaskError> {
    state
        .run_read(
            caller,
            "get_task_outline",
            CallTarget::from(target),
            async |handle| {
                let task = match target.path_space {
                    Some(space) => task_in_space(handle, caller, space, target.task_id).await?,
                    None => readable_task(handle, caller, target.task_id).await?,
                };
                if !can_read_live_task(state, handle, caller, &task).await? {
                    return Err(TaskError::NotFound);
                }
                let query = TextQuery::parse(&input)?;
                let full_read = OutlineRead {
                    handle,
                    state,
                    caller,
                    chapter: None,
                    task: &task,
                };
                serve_outline_text(&full_read, &query).await
            },
        )
        .await
}

struct TextQuery {
    chapter: Option<i64>,
    part: usize,
    revision: Option<String>,
    newest: bool,
}

impl TextQuery {
    fn parse(input: &TaskOutlineTextInput) -> Result<Self, TaskError> {
        let chapter = number(input.chapter.as_ref(), "chapter", i64::MAX as u64)?.map(|n| n as i64);
        let part = number(input.part.as_ref(), "part", i64::MAX as u64)?
            .map(|n| n as usize)
            .unwrap_or(1);
        let revision = text(&input.revision, "revision")?.map(str::to_owned);
        let newest = match text(&input.order, "order")? {
            None | Some("oldest") => false,
            Some("newest") => true,
            _ => return Err(invalid("order")),
        };
        if part > 1 && revision.is_none() {
            return Err(TaskError::Validation {
                field: "revision",
                code: "required",
                detail: "Send a revision to read part 2 or later.".into(),
            });
        }
        Ok(Self {
            chapter,
            part,
            revision,
            newest,
        })
    }
}

async fn resolve_revision(
    read: &OutlineRead<'_>,
    encoded: Option<&str>,
) -> Result<(Option<RebuiltChanges>, String), TaskError> {
    let rebuilt = match encoded {
        Some(token) => Some(open_and_read_changes(read, token).await?),
        None => None,
    };
    let rev = match &rebuilt {
        Some(changes) => changes.revision.clone(),
        None => issue_revision(read).await?,
    };
    Ok((rebuilt, rev))
}

async fn serve_outline_text(
    read: &OutlineRead<'_>,
    query: &TextQuery,
) -> Result<TaskOutlineText, TaskError> {
    let (rebuilt, rev) = resolve_revision(read, query.revision.as_deref()).await?;
    let mut chapters = read.chapters().await?;
    let (header_opt, mut records, mut extras) =
        read.records_with_extras(&chapters, None, None).await?;
    let mut header = header_opt.ok_or(TaskError::NotFound)?;
    let mut checkpoints = load_checkpoints(read, &chapters).await?;
    let child_checkpoints = load_child_checkpoints(read, &extras.children_meta).await?;
    let (tenant_slug, space_slug) = load_slugs_if_needed(read, extras.is_shared_channel).await?;
    let mut task_state = header.summary.state;

    if let Some(changes) = rebuilt {
        let mutables = (
            &mut chapters,
            &mut header,
            &mut records,
            &mut extras,
            &mut checkpoints,
        );
        task_state = apply_rebuilt(read, &changes, query, mutables).await?;
    } else if query
        .chapter
        .is_some_and(|num| !chapters.iter().any(|ch| ch.heading.number == num))
    {
        return Err(invalid("chapter"));
    }

    let viewer_id = read
        .caller
        .is_agent()
        .then(|| read.caller.agent_id().map(|id| id.to_string()))
        .flatten();
    let task_line = format_task_line(&header.summary, task_state, viewer_id.as_deref());
    let ids = (
        encode_task_id(read.task.random_id),
        format_key(KeyKind::Task, read.task.number),
    );
    if chapters.is_empty() {
        return unstarted_response(ids.0, ids.1, rev, task_line, query.part);
    }

    let view = (
        read,
        query,
        rev.as_str(),
        task_line.as_str(),
        viewer_id.as_deref(),
        (tenant_slug.as_str(), space_slug.as_str()),
    );
    let data = (
        chapters.as_slice(),
        &checkpoints,
        &records,
        &extras,
        &child_checkpoints,
        &header,
    );
    build_started_response(view, data, ids)
}

fn unstarted_response(
    task_id: String,
    key: String,
    revision: String,
    text: String,
    part: usize,
) -> Result<TaskOutlineText, TaskError> {
    if part > 1 {
        return Err(invalid("part"));
    }
    Ok(TaskOutlineText {
        kind: "task",
        task_id,
        key,
        revision,
        part: 1,
        parts: 1,
        text,
        chapters: Vec::new(),
    })
}

type OutlineView<'a> = (
    &'a OutlineRead<'a>,
    &'a TextQuery,
    &'a str,
    &'a str,
    Option<&'a str>,
    (&'a str, &'a str),
);

type OutlineData<'a> = (
    &'a [Chapter],
    &'a HashMap<Uuid, Checkpoint>,
    &'a Records,
    &'a OutlineExtras,
    &'a HashMap<Uuid, Vec<(String, i64)>>,
    &'a TaskOutlineHeader,
);

fn build_started_response(
    (read, query, rev, task_line, viewer_agent_id, (tenant_slug, space_slug)): OutlineView<'_>,
    (chapters, checkpoints, records, extras, child_checkpoints, header): OutlineData<'_>,
    (task_id, key): (String, String),
) -> Result<TaskOutlineText, TaskError> {
    let end_line = if chapters
        .iter()
        .all(|ch| ch.heading.state == TaskOutlineChapterState::Closed)
    {
        format_end_line(&header.summary, read.task)
    } else {
        None
    };
    let render_input = RenderInput {
        chapters,
        checkpoints,
        records,
        children_meta: &extras.children_meta,
        child_checkpoints,
        waits: &header.waits,
        proposals: &header.proposals,
        draft: header.draft.as_ref(),
        draft_author: extras.draft_author.as_ref(),
        waiting_children: &header.children,
        shared_waiting: &extras.shared_waiting_requests,
        is_shared_channel: extras.is_shared_channel,
        web_base: &read.state.settings().web_base,
        tenant_slug,
        space_slug,
        viewer_agent_id,
        newest: query.newest,
        whole_outline: query.chapter.is_none(),
    };
    let rendered = render_chapters(&render_input);
    let mut chapter_list: Vec<TaskOutlineTextChapter> = rendered
        .iter()
        .map(|ch| TaskOutlineTextChapter {
            number: ch.number,
            name: ch.name_with_counts.clone(),
            state: ch.state,
        })
        .collect();
    if query.newest {
        chapter_list.reverse();
    }
    let fitted = fit_rendered(&render_input, rendered, query, (rev, task_line), end_line)?;
    Ok(TaskOutlineText {
        kind: "task",
        task_id,
        key,
        revision: rev.to_owned(),
        part: query.part,
        parts: fitted.parts,
        text: fitted.text,
        chapters: chapter_list,
    })
}

fn fit_rendered(
    render_input: &RenderInput<'_>,
    rendered: Vec<render::RenderedChapter>,
    query: &TextQuery,
    (rev, task_line): (&str, &str),
    end_line: Option<String>,
) -> Result<fit::FittedPart, TaskError> {
    if let Some(target_ch) = query.chapter {
        let selected = rendered
            .into_iter()
            .find(|ch| ch.number == target_ch)
            .ok_or_else(|| invalid("chapter"))?;
        fit_single_chapter(
            SingleChapterInput {
                revision: rev.to_owned(),
                chapter_number: target_ch,
                newest: query.newest,
                task_line: task_line.to_owned(),
                chapter_heading: selected.heading_line,
                items: selected.single_blocks,
            },
            query.part,
        )
    } else {
        let live_heading = rendered
            .iter()
            .find(|ch| ch.state == TaskOutlineChapterState::Live)
            .or_else(|| rendered.last())
            .map(|ch| ch.heading_line.clone())
            .unwrap_or_default();
        let waiting_blocks = render_waiting_blocks(render_input);
        fit_whole_outline(
            WholeOutlineInput {
                revision: rev.to_owned(),
                newest: query.newest,
                task_line: task_line.to_owned(),
                live_chapter_heading: live_heading,
                chapters: rendered.into_iter().map(|ch| ch.whole_input).collect(),
                waiting_blocks,
                end_line,
            },
            query.part,
        )
    }
    .ok_or_else(|| invalid("part"))
}

async fn apply_rebuilt(
    read: &OutlineRead<'_>,
    changes: &RebuiltChanges,
    query: &TextQuery,
    (chapters, header, records, extras, checkpoints): (
        &mut Vec<Chapter>,
        &mut TaskOutlineHeader,
        &mut Records,
        &mut OutlineExtras,
        &mut HashMap<Uuid, Checkpoint>,
    ),
) -> Result<TaskState, TaskError> {
    let was_live_now = query.chapter.is_some_and(|num| {
        chapters
            .iter()
            .any(|ch| ch.heading.number == num && ch.heading.state == TaskOutlineChapterState::Live)
    });
    let task_state = changes.restored_state.unwrap_or(header.summary.state);
    header.summary.state = task_state;

    if !changes.dropped_checkpoints.is_empty() {
        chapters.retain(|ch| !changes.dropped_checkpoints.contains(&ch.id));
        for id in &changes.dropped_checkpoints {
            checkpoints.remove(id);
        }
    }
    recompute_chapter_states(chapters, task_state, read.task.ended_at.map(wire_time));

    let active_scope = match query.chapter {
        None => query.part == 1,
        Some(num) => {
            let live_at_rev = chapters.iter().any(|ch| {
                ch.heading.number == num && ch.heading.state == TaskOutlineChapterState::Live
            });
            live_at_rev || was_live_now
        }
    };
    changes.check_live_scope(active_scope)?;
    if let Some(num) = query.chapter
        && !chapters.iter().any(|ch| ch.heading.number == num)
    {
        return Err(invalid("chapter"));
    }

    drop_new_records(changes, header, records, extras);
    reopen_resolved_requests(read, changes, header, records, extras).await?;
    rekey_records_by_chapter(chapters, records);
    Ok(task_state)
}

fn recompute_chapter_states(chapters: &mut [Chapter], state: TaskState, ended_at: Option<i64>) {
    let running = matches!(state, TaskState::Working | TaskState::Waiting);
    let len = chapters.len();
    for idx in 0..len {
        let next_at = chapters.get(idx + 1).map(|next| next.heading.at);
        let is_live = idx + 1 == len && running;
        chapters[idx].heading.state = if is_live {
            TaskOutlineChapterState::Live
        } else {
            TaskOutlineChapterState::Closed
        };
        chapters[idx].heading.closed_at = if is_live { None } else { next_at.or(ended_at) };
    }
}

fn drop_new_records(
    changes: &RebuiltChanges,
    header: &mut TaskOutlineHeader,
    records: &mut Records,
    extras: &mut OutlineExtras,
) {
    let dropped_outcomes = dropped_outcome_positions(changes, records);
    records.retain(|pos, content| {
        !dropped_outcomes.contains(pos) && keep_record(changes, pos.3, content)
    });
    header.waits.retain(|req| {
        req.details
            .id
            .parse::<Uuid>()
            .map_or(true, |id| !changes.dropped_requests.contains(&id))
    });
    header.proposals.retain(|req| {
        req.details
            .id
            .parse::<Uuid>()
            .map_or(true, |id| !changes.dropped_requests.contains(&id))
    });
    extras
        .shared_waiting_requests
        .retain(|(id, _, _)| !changes.dropped_requests.contains(id));
    header.children.retain(|child| {
        !extras.children_meta.iter().any(|(id, meta)| {
            changes.dropped_children.contains(id)
                && encode_task_id(meta.random_id) == child.task_id.expose().as_str()
        })
    });
}

fn dropped_outcome_positions(changes: &RebuiltChanges, records: &Records) -> BTreeSet<Position> {
    let mut dropped = BTreeSet::new();
    for (&(ver, ref item_key), &count) in &changes.dropped_outcome_counts {
        let matching: Vec<Position> = records
            .iter()
            .filter_map(|(&pos, content)| {
                matches!(content, Content::VerificationOutcome(v, k, _) if *v == ver && k == item_key)
                    .then_some(pos)
            })
            .collect();
        let skip = matching.len().saturating_sub(count);
        dropped.extend(matching.into_iter().skip(skip));
    }
    dropped
}

fn keep_record(changes: &RebuiltChanges, id: Uuid, content: &Content) -> bool {
    match content {
        Content::Child(summary) => {
            !changes.dropped_children.contains(&id) && !summary.task_id.expose().is_empty()
        }
        Content::Request(_) | Content::RequestLink(_) | Content::Outcome(_) => {
            !changes.dropped_requests.contains(&id)
        }
        Content::File(file) | Content::LinkStatus(file) => {
            let Ok(file_uuid) = file.file.id.parse::<Uuid>() else {
                return true;
            };
            if changes.dropped_files.contains(&file_uuid) {
                return false;
            }
            file.file
                .version
                .is_none_or(|ver| !changes.dropped_file_versions.contains(&(file_uuid, ver)))
        }
        Content::Result(res) => !changes.dropped_results.contains(&res.version),
        Content::Decision(ver, _) | Content::OpenNote(ver, _) | Content::Verification(ver, _) => {
            !changes.dropped_results.contains(ver)
        }
        Content::Verdict(verdict) => !changes.dropped_verdicts.contains(&verdict.id),
        Content::VerificationOutcome(_, _, _) | Content::Checkpoint(_) => true,
    }
}

async fn reopen_resolved_requests(
    read: &OutlineRead<'_>,
    changes: &RebuiltChanges,
    header: &mut TaskOutlineHeader,
    records: &mut Records,
    extras: &mut OutlineExtras,
) -> Result<(), TaskError> {
    let reopen_ids: BTreeSet<Uuid> = changes
        .reopened_requests
        .keys()
        .copied()
        .filter(|id| !changes.dropped_requests.contains(id))
        .collect();
    if reopen_ids.is_empty() {
        return Ok(());
    }
    let names = load_missing_waiter_names(read, changes, &reopen_ids).await?;
    records.retain(|pos, content| {
        !(matches!(content, Content::Outcome(_)) && reopen_ids.contains(&pos.3))
    });
    if extras.is_shared_channel {
        reopen_shared_requests(records, &reopen_ids, extras);
        return Ok(());
    }
    reopen_direct_requests(changes, &reopen_ids, &names, header, records);
    Ok(())
}

async fn load_missing_waiter_names(
    read: &OutlineRead<'_>,
    changes: &RebuiltChanges,
    reopen_ids: &BTreeSet<Uuid>,
) -> Result<HashMap<String, String>, TaskError> {
    let missing_ids: Vec<String> = changes
        .reopened_requests
        .iter()
        .filter(|(id, _)| reopen_ids.contains(id))
        .filter_map(|(_, person)| person.map(|p| p.to_string()))
        .collect();
    if missing_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(people_names(
        read.handle.transaction(),
        &read.caller.tenant_id,
        &missing_ids,
    )
    .await?)
}

fn reopen_shared_requests(
    records: &Records,
    reopen_ids: &BTreeSet<Uuid>,
    extras: &mut OutlineExtras,
) {
    for (&(_, _, at, id), content) in records {
        if let Content::RequestLink(key) = content
            && reopen_ids.contains(&id)
            && !extras
                .shared_waiting_requests
                .iter()
                .any(|(existing, _, _)| *existing == id)
        {
            extras.shared_waiting_requests.push((id, at, key.clone()));
        }
    }
}

fn reopen_direct_requests(
    changes: &RebuiltChanges,
    reopen_ids: &BTreeSet<Uuid>,
    names: &HashMap<String, String>,
    header: &mut TaskOutlineHeader,
    records: &mut Records,
) {
    for (&(_, _, _, id), content) in records.iter_mut() {
        let Content::Request(req) = content else {
            continue;
        };
        if !reopen_ids.contains(&id) {
            continue;
        }
        req.details.status = PersonRequestStatus::Pending;
        req.details.resolution = None;
        req.decided_by = None;
        req.decided_at = None;
        if req.details.waits_on.is_none()
            && let Some(Some(person_id)) = changes.reopened_requests.get(&id)
            && let Some(name) = names.get(&person_id.to_string())
        {
            req.details.waits_on = Some(PersonRequestPerson {
                id: person_id.to_string(),
                name: name.clone(),
            });
        }
        if req.details.kind == "proposal" {
            reopen_last_proposal(&mut req.details.proposals);
            header.proposals.push((**req).clone());
        } else {
            header.waits.push((**req).clone());
        }
    }
}

fn reopen_last_proposal(proposals: &mut [crate::KnowledgeProposal]) {
    let last_id = proposals
        .iter()
        .filter(|p| p.status != PersonRequestStatus::Pending)
        .max_by_key(|p| (p.decided_at, p.id.clone()))
        .map(|p| p.id.clone());
    if let Some(last_id) = last_id {
        for proposal in proposals {
            if proposal.id == last_id {
                proposal.status = PersonRequestStatus::Pending;
                proposal.decided_by = None;
                proposal.decided_at = None;
            }
        }
    }
}

fn rekey_records_by_chapter(chapters: &[Chapter], records: &mut Records) {
    if chapters.is_empty() {
        records.clear();
        return;
    }
    let old = take(records);
    for ((_, order, at, id), content) in old {
        let ch = OutlineRead::chapter_at(chapters, at);
        records.insert((ch, order, at, id), content);
    }
}

async fn load_checkpoints(
    read: &OutlineRead<'_>,
    chapters: &[Chapter],
) -> Result<HashMap<Uuid, Checkpoint>, TaskError> {
    let ids: Vec<Uuid> = chapters
        .iter()
        .filter(|ch| ch.heading.number > STARTING_CHAPTER)
        .map(|ch| ch.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let tx = read.handle.transaction();
    let names = super::agent_names(tx, &[read.task.space_id]).await?;
    let mut map = HashMap::new();
    for row in read.repo().checkpoints(ids).await? {
        let id = row.id;
        map.insert(id, named_checkpoint(&names, row)?);
    }
    Ok(map)
}

async fn load_child_checkpoints(
    read: &OutlineRead<'_>,
    children_meta: &HashMap<Uuid, OutlineChildRow>,
) -> Result<HashMap<Uuid, Vec<(String, i64)>>, TaskError> {
    let ids: Vec<Uuid> = children_meta.keys().copied().collect();
    let mut map: HashMap<Uuid, Vec<(String, i64)>> = HashMap::new();
    for (task_id, headline, at) in read.repo().child_checkpoints(&ids).await? {
        map.entry(task_id)
            .or_default()
            .push((headline, wire_time(at)));
    }
    Ok(map)
}

async fn load_slugs_if_needed(
    read: &OutlineRead<'_>,
    needed: bool,
) -> Result<(String, String), TaskError> {
    if !needed {
        return Ok((String::new(), String::new()));
    }
    let tx = read.handle.transaction();
    let ns = space_namespace(tx, &read.caller.tenant_id)
        .await
        .map_err(anyhow::Error::from)?;
    let space = space_identity(tx, &read.task.space_id.to_string()).await?;
    Ok((ns.slug, space.slug))
}
