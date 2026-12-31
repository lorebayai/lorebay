use std::collections::{BTreeSet, HashMap};
use std::mem::take;

use jiff::tz::TimeZone;
use lorebay_messages::{TimeStyle, message};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::fit::fit_whole_outline;
use self::render::{
    AgentForms, format_end_line, format_task_line, pre_start_text, render_chapters,
};
use self::revision::{RebuiltChanges, issue_revision, open_and_read_changes, reset_revision};
use super::super::agent_names::stored_agent_names;
use super::super::people::people_names;
use super::super::spaces::{space_identity, space_namespace};
use super::super::stored::wire_time;
use super::cursor::{invalid, number, text};
use super::records::{OutlineExtras, Records};
use super::{
    Chapter, KeyKind, OutlineRead, PageArgument, Position, STARTING_CHAPTER, TaskError,
    TaskOutlineChapterState, TaskOutlineContent as Content, TaskOutlineHeader, TaskTarget,
    assign_chapter_states, can_read_live_task, encode_task_id, format_key, readable_task,
    task_in_space,
};
use crate::domain::outline_text::fit::{OutlineMeta, fit_single_chapter};
use crate::domain::outline_text::marked::Marked;
use crate::domain::suggestions::{OutlineSuggestion, SuggestionOwnerRef, outline_suggestions};
use crate::repository::MemberSuggestionRepository;
use crate::{
    CallTarget, Caller, Checkpoint, KnowledgeProposal, LibraryState, PersonRequestPerson,
    PersonRequestStatus, SUGGESTIONS_SURFACE, TaskState, messages,
};

mod fit;
pub(in crate::domain) use self::render::ordinal;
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
    pub short_link: Option<String>,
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
                let zone = state.reader_zone(handle.transaction(), caller).await?;
                serve_outline_text(&full_read, &query, &zone).await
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
                detail: message!(messages, "core-validation-failed-outline-revision"),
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

struct LoadedOutline {
    chapters: Vec<Chapter>,
    header: TaskOutlineHeader,
    records: Records,
    extras: OutlineExtras,
    checkpoints: HashMap<Uuid, Checkpoint>,
    child_checkpoints: HashMap<Uuid, Vec<(String, i64)>>,
    suggestions: Vec<OutlineSuggestion>,
    slugs: (String, String),
    /// The same names for every reader, before marking their own agent.
    agent_names: HashMap<Uuid, String>,
}

async fn load_outline(read: &OutlineRead<'_>) -> Result<LoadedOutline, TaskError> {
    let chapters = read.chapters().await?;
    let (header_opt, records, extras) = read.records_with_extras(&chapters, None, None).await?;
    let header = header_opt.ok_or(TaskError::NotFound)?;
    let cp_ids = chapters
        .iter()
        .filter(|ch| ch.heading.number > STARTING_CHAPTER)
        .map(|ch| ch.id)
        .collect();
    let checkpoints = read.load_checkpoints(cp_ids).await?;
    let child_ids: Vec<Uuid> = extras.children_meta.keys().copied().collect();
    let mut child_checkpoints: HashMap<Uuid, Vec<(String, i64)>> = HashMap::new();
    for (task_id, headline, at) in read.repo().child_checkpoints(&child_ids).await? {
        child_checkpoints
            .entry(task_id)
            .or_default()
            .push((headline, wire_time(at)));
    }
    let slugs = if extras.is_shared_channel {
        let tx = read.handle.transaction();
        let ns = space_namespace(tx, &read.caller.tenant_id)
            .await
            .map_err(anyhow::Error::from)?;
        let space = space_identity(read.handle, &read.task.space_id.to_string()).await?;
        (ns.slug, space.slug)
    } else {
        (String::new(), String::new())
    };
    let agent_names = stored_agent_names(
        read.handle.transaction(),
        &read.caller.tenant_id,
        &[read.task.space_id],
    )
    .await?;
    let suggestions = load_outline_suggestions(read, !chapters.is_empty()).await?;
    Ok(LoadedOutline {
        agent_names,
        chapters,
        header,
        records,
        extras,
        checkpoints,
        child_checkpoints,
        suggestions,
        slugs,
    })
}

async fn load_outline_suggestions(
    read: &OutlineRead<'_>,
    has_chapters: bool,
) -> Result<Vec<OutlineSuggestion>, TaskError> {
    if !has_chapters || !read.state.settings().released.contains(SUGGESTIONS_SURFACE) {
        return Ok(Vec::new());
    }
    let rows = MemberSuggestionRepository::builder()
        .connection(read.handle.transaction())
        .build()
        .for_task(read.task.tenant_id, read.task.space_id, read.task.id)
        .await?;
    outline_suggestions(
        (read.state, read.handle.transaction()),
        read.caller,
        SuggestionOwnerRef::Task(read.task),
        rows,
    )
    .await
}

async fn serve_outline_text(
    read: &OutlineRead<'_>,
    query: &TextQuery,
    zone: &TimeZone,
) -> Result<TaskOutlineText, TaskError> {
    let zone_name = zone.iana_name().unwrap_or("UTC");
    let (rebuilt, rev) = match query.revision.as_deref() {
        Some(token) => {
            let changes = open_and_read_changes((read, zone_name), token).await?;
            let r = changes.revision.clone();
            (Some(changes), r)
        }
        None => (None, issue_revision((read, zone_name)).await?),
    };
    let mut loaded = load_outline(read).await?;
    let mut task_state = loaded.header.summary.state;
    if let Some(changes) = rebuilt {
        task_state = apply_rebuilt(read, &changes, query, &mut loaded).await?;
    } else if query
        .chapter
        .is_some_and(|n| !loaded.chapters.iter().any(|c| c.heading.number == n))
    {
        return Err(invalid("chapter"));
    }
    let viewer_id = read.caller.agent_id().map(|id| id.to_string());
    let agents = AgentForms {
        names: &loaded.agent_names,
        viewer: viewer_id.as_deref(),
        cut_title: read.state.settings().core.texts.cut_title,
        zone,
        time_style: TimeStyle::Offset,
    };
    let task_line = format_task_line(&loaded.header.summary, task_state, agents);
    let task_id = encode_task_id(read.task.random_id);
    let key = format_key(KeyKind::Task, read.task.number);
    let short_link = super::super::short_links::short_link(
        read.state.settings(),
        super::super::short_links::LinkKind::Task,
        &read.task.link_token,
    );
    if loaded.chapters.is_empty() {
        return (query.part == 1)
            .then_some(TaskOutlineText {
                kind: "task",
                task_id,
                key,
                short_link,
                revision: rev,
                part: 1,
                parts: 1,
                text: pre_start_text(task_line, &loaded.records, agents, query.newest),
                chapters: Vec::new(),
            })
            .ok_or_else(|| invalid("part"));
    }
    build_started_text(
        read,
        query,
        (rev, task_id, key, task_line),
        (&loaded, agents),
    )
}

fn build_started_text(
    read: &OutlineRead<'_>,
    query: &TextQuery,
    (rev, task_id, key, task_line): (String, String, String, Marked),
    (loaded, agents): (&LoadedOutline, AgentForms<'_>),
) -> Result<TaskOutlineText, TaskError> {
    let end_line = loaded
        .chapters
        .iter()
        .all(|ch| ch.heading.state == TaskOutlineChapterState::Closed)
        .then(|| format_end_line(&loaded.header.summary, read.task, agents))
        .flatten();
    let rendered = render_chapters(read, query, loaded, agents);
    let mut chapters: Vec<TaskOutlineTextChapter> = rendered
        .iter()
        .map(|ch| TaskOutlineTextChapter {
            number: ch.number,
            name: ch.name_with_counts.clone(),
            state: ch.state,
        })
        .collect();
    if query.newest {
        chapters.reverse();
    }
    let meta = OutlineMeta {
        revision: rev.clone(),
        newest: query.newest,
        task_line,
        end_line,
    };
    let fitted = match query.chapter {
        Some(target_ch) => {
            let selected = rendered
                .into_iter()
                .find(|ch| ch.number == target_ch)
                .ok_or_else(|| invalid("chapter"))?;
            fit_single_chapter(meta, selected.whole, query.part, "chapter")
        }
        None => fit_whole_outline(
            meta,
            rendered.into_iter().map(|c| c.whole).collect(),
            query.part,
        ),
    }
    .ok_or_else(|| invalid("part"))?;
    Ok(TaskOutlineText {
        kind: "task",
        task_id,
        key,
        short_link: super::super::short_links::short_link(
            read.state.settings(),
            super::super::short_links::LinkKind::Task,
            &read.task.link_token,
        ),
        revision: rev,
        part: query.part,
        parts: fitted.parts,
        text: fitted.text,
        chapters,
    })
}

async fn apply_rebuilt(
    read: &OutlineRead<'_>,
    changes: &RebuiltChanges,
    query: &TextQuery,
    loaded: &mut LoadedOutline,
) -> Result<TaskState, TaskError> {
    // A chapter and part 1 show the task and its children as they stand; later parts list waiting records alone.
    let shows_task = query.chapter.is_some() || query.part == 1;
    if (shows_task && changes.task_changed)
        || (changes.task_waiting_changed && !loaded.suggestions.is_empty())
        || suggestion_anchor_changed(&loaded.suggestions, changes)
    {
        return Err(reset_revision());
    }
    let task_state = changes
        .restored_state
        .unwrap_or(loaded.header.summary.state);
    loaded.header.summary.state = task_state;
    loaded
        .chapters
        .retain(|ch| !changes.dropped_checkpoints.contains(&ch.id));
    for id in &changes.dropped_checkpoints {
        loaded.checkpoints.remove(id);
    }
    assign_chapter_states(
        &mut loaded.chapters,
        matches!(task_state, TaskState::Working | TaskState::Waiting),
        read.task.ended_at.map(wire_time),
    );
    drop_new_records(
        changes,
        &mut loaded.header,
        &mut loaded.records,
        &mut loaded.extras,
    );
    let last_ch = loaded.chapters.last().map(|ch| ch.heading.number);
    let shows_live = query.chapter.map_or(query.part == 1, |num| {
        loaded.chapters.iter().any(|ch| {
            ch.heading.number == num
                && (ch.heading.state == TaskOutlineChapterState::Live
                    || (last_ch == Some(num) && !loaded.header.children.is_empty()))
        })
    });
    if shows_live && changes.child_worked {
        return Err(reset_revision());
    }
    if let Some(num) = query.chapter
        && !loaded.chapters.iter().any(|ch| ch.heading.number == num)
    {
        return Err(invalid("chapter"));
    }
    reopen_resolved_requests(read, changes, loaded).await?;
    let old = take(&mut loaded.records);
    for ((_, order, at, id), content) in old {
        loaded.records.insert(
            (OutlineRead::chapter_at(&loaded.chapters, at), order, at, id),
            content,
        );
    }
    Ok(task_state)
}

fn suggestion_anchor_changed(suggestions: &[OutlineSuggestion], changes: &RebuiltChanges) -> bool {
    suggestions.iter().any(|s| {
        let Some(suggestion) = s.item.full() else {
            return false;
        };
        suggestion
            .on
            .iter()
            .any(|anchor| match anchor.kind.as_str() {
                "file" => anchor.record.parse::<Uuid>().is_ok_and(|id| {
                    changes.dropped_files.contains(&id)
                        || changes
                            .dropped_file_versions
                            .iter()
                            .any(|(fid, _)| *fid == id)
                }),
                "decision" | "verified_item" => changes.task_changed,
                _ => false,
            })
    })
}

fn drop_new_records(
    changes: &RebuiltChanges,
    header: &mut TaskOutlineHeader,
    records: &mut Records,
    extras: &mut OutlineExtras,
) {
    let mut dropped_outcomes = BTreeSet::new();
    for (&(ver, ref item_key), &count) in &changes.dropped_outcome_counts {
        let matching: Vec<Position> = records
            .iter()
            .filter_map(|(&pos, content)| {
                matches!(content, Content::VerificationOutcome(v, k, _) if *v == ver && k == item_key)
                    .then_some(pos)
            })
            .collect();
        dropped_outcomes.extend(
            matching
                .iter()
                .skip(matching.len().saturating_sub(count))
                .copied(),
        );
    }
    records.retain(|pos, content| {
        !dropped_outcomes.contains(pos) && keep_record(changes, pos.3, content)
    });
    for list in [&mut header.waits, &mut header.proposals] {
        list.retain(|req| {
            req.details
                .id
                .parse::<Uuid>()
                .map_or(true, |id| !changes.dropped_requests.contains(&id))
        });
    }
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

fn keep_record(changes: &RebuiltChanges, id: Uuid, content: &Content) -> bool {
    match content {
        Content::Child(_) => !changes.dropped_children.contains(&id),
        Content::Request(_) | Content::RequestLink(_) | Content::Outcome(_) => {
            !changes.dropped_requests.contains(&id)
        }
        Content::File(file) | Content::LinkStatus(file) => {
            file.file.id.parse::<Uuid>().map_or(true, |fid| {
                !changes.dropped_files.contains(&fid)
                    && file
                        .file
                        .version
                        .is_none_or(|ver| !changes.dropped_file_versions.contains(&(fid, ver)))
            })
        }
        Content::Verdict(verdict) => !changes.dropped_verdicts.contains(&verdict.id),
        Content::Checkpoint(_)
        | Content::Decision(_, _)
        | Content::OpenNote(_, _)
        | Content::Result(_)
        | Content::Verification(_, _)
        | Content::VerificationOutcome(_, _, _) => true,
    }
}

async fn reopen_resolved_requests(
    read: &OutlineRead<'_>,
    changes: &RebuiltChanges,
    loaded: &mut LoadedOutline,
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
    loaded.records.retain(|pos, content| {
        !(matches!(content, Content::Outcome(_)) && reopen_ids.contains(&pos.3))
    });
    if loaded.extras.is_shared_channel {
        for (&(_, _, at, id), content) in loaded.records.iter() {
            if let Content::RequestLink(key) = content
                && reopen_ids.contains(&id)
                && !loaded
                    .extras
                    .shared_waiting_requests
                    .iter()
                    .any(|(e, _, _)| *e == id)
            {
                loaded
                    .extras
                    .shared_waiting_requests
                    .push((id, at, key.clone()));
            }
        }
        return Ok(());
    }
    let missing_ids: Vec<String> = changes
        .reopened_requests
        .iter()
        .filter(|(id, _)| reopen_ids.contains(id))
        .filter_map(|(_, person)| person.map(|p| p.to_string()))
        .collect();
    let names = if missing_ids.is_empty() {
        HashMap::new()
    } else {
        people_names(
            read.handle.transaction(),
            &read.caller.tenant_id,
            &missing_ids,
        )
        .await?
    };
    reopen_direct_requests(
        changes,
        &reopen_ids,
        &names,
        &mut loaded.header,
        &mut loaded.records,
    );
    Ok(())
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
                former: false,
            });
        }
        if req.details.kind == "proposal" {
            reopen_last_proposal(&mut req.details.proposals);
            header.proposals.push((**req).clone());
        } else {
            header.waits.push((**req).clone());
        }
    }
    for list in [&mut header.waits, &mut header.proposals] {
        list.sort_by(|a, b| {
            (a.details.created_at, &a.details.id).cmp(&(b.details.created_at, &b.details.id))
        });
    }
}

fn reopen_last_proposal(proposals: &mut [KnowledgeProposal]) {
    let last_id = proposals
        .iter()
        .filter(|p| p.status != PersonRequestStatus::Pending)
        .max_by_key(|p| (p.decided_at, p.id.clone()))
        .map(|p| p.id.clone());
    if let Some(last_id) = last_id {
        for p in proposals.iter_mut().filter(|p| p.id == last_id) {
            p.status = PersonRequestStatus::Pending;
            p.decided_by = None;
            p.decided_at = None;
        }
    }
}
