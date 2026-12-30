use std::cmp::Reverse;
use std::collections::HashMap;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_file_reports::LinkReports;
use super::agent_files::file_person_names;
use super::agent_names::agent_names_for_caller;
use super::file_text_index::{FILE_SEARCH_SURFACE, file_text_limit};
use super::key::{KeyKind, format_key, parse_key};
use super::knowledge_snippet::matching_snippet;
use super::live::{ReadRecord, readable_live_goals, readable_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::search::{QUERY_MAX_WORDS, acquire_search_slot, typos::Typed};
use super::space_access::{READ_ROLES, check_space};
use super::space_files::{FileVisibility, FilterResolution, file_summary, resolve_file_filters};
use super::stored::wire_time;
use super::task_marks::{add_agent_marks, file_slot};
use super::turned_down::TurnedDown;
use crate::entity::{space_agent_file, space_task};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalRepository, RESULT_BATCH, TaskRepository,
    agent_file_version::SearchVersionInfo, file_text::FileTextRepository, unique_uuids,
};
use crate::search_text::{fold, fold_letters, folded_words};
use crate::{
    AgentFileError, CallTarget, Caller, CallerError, FileTaskIdentity, FileVersionState,
    LibraryState, OperationHandle, PageOptions, SearchError, SpaceFileFilters, SpaceFileSummary,
    SpaceIdentity, TargetKind,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileSearchSort {
    #[default]
    Best,
    Newest,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileSearchQuery {
    pub q: String,
    pub filters: SpaceFileFilters,
    pub sort: FileSearchSort,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileMatchPlace {
    Agent,
    Description,
    Key,
    Link,
    LinkTitle,
    Name,
    Names,
    Rendition,
    Task,
    Text,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileMatch {
    pub place: FileMatchPlace,
    pub version: Option<u64>,
    pub by: Option<String>,
    pub snippet: String,
    pub searched_bytes: Option<u64>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned: Option<bool>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<FileVersionState>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileHit {
    pub file: SpaceFileSummary,
    pub found: FileMatch,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileHitGroup {
    pub task: FileTaskIdentity,
    pub files: Vec<FileHit>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileMatchCount {
    pub task_id: String,
    pub key: String,
    pub count: usize,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileSearchPage {
    pub items: Vec<FileHitGroup>,
    pub matches: Vec<FileMatchCount>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Error)]
pub enum FileSearchError {
    #[error(transparent)]
    File(#[from] AgentFileError),
    #[error(transparent)]
    Search(#[from] SearchError),
    #[error("{}", SearchError::Unsupported.message().english())]
    Unsupported,
}

impl From<anyhow::Error> for FileSearchError {
    fn from(error: anyhow::Error) -> Self {
        SearchError::from(error).into()
    }
}

impl From<CallerError> for FileSearchError {
    fn from(error: CallerError) -> Self {
        AgentFileError::from(error).into()
    }
}

/// Searches readable task files and links in one space, with counts over the full match set.
pub async fn search_space_files(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    query: FileSearchQuery,
) -> Result<FileSearchPage, FileSearchError> {
    if !state.settings().released.contains(FILE_SEARCH_SURFACE) {
        return Err(FileSearchError::Unsupported);
    }
    caller.person()?;
    options
        .validate(state.settings().core.pages.largest)
        .map_err(AgentFileError::from)?;
    crate::check_length(query.q.trim(), state.settings().core.texts.search)
        .map_err(SearchError::TooLong)?;
    let words = Words::new(&query.q)?;
    let slot = acquire_search_slot(state).await?;
    state
        .run_read(
            caller,
            "search_files",
            CallTarget::Space(space),
            async move |handle| {
                let (scope, candidates, turned_down, binding) =
                    read_candidates(state, handle, caller, space, (&query, &words)).await?;
                let sort = query.sort;
                let characters = state.settings().core.knowledge_snippet_characters.get();
                let (slot, words, ranked) = spawn_blocking(move || {
                    // A cancelled request still counts against the limit until ranking ends.
                    let page = rank_page(candidates, &words, &binding, options, (sort, characters));
                    (slot, words, page)
                })
                .await
                .map_err(anyhow::Error::from)?;
                let (mut page, texts) = ranked?;
                fill_snippets(
                    state,
                    handle.transaction(),
                    scope,
                    (&words, &texts, turned_down.as_ref()),
                    &mut page,
                )
                .await?;
                drop(slot);
                Ok(page)
            },
        )
        .await
}

struct Words {
    names: Vec<String>,
    text: Vec<String>,
    key: Option<(KeyKind, i64)>,
}

impl Words {
    fn new(query: &str) -> Result<Self, SearchError> {
        let query = query.trim();
        if query.is_empty() || query.contains('\0') {
            return Err(SearchError::InvalidQuery);
        }
        let folded = fold(query);
        let names = folded
            .split_whitespace()
            .take(QUERY_MAX_WORDS)
            .map(str::to_owned)
            .collect();
        let mut text = folded_words(query);
        text.truncate(QUERY_MAX_WORDS);
        if text.is_empty() {
            return Err(SearchError::InvalidQuery);
        }
        let key = folded.split_at_checked(1).and_then(|(kind, number)| {
            let canonical = format!("{}-{}", kind.to_ascii_uppercase(), number.trim_start());
            [KeyKind::File, KeyKind::Task, KeyKind::Goal]
                .into_iter()
                .find_map(|kind| parse_key(kind, &canonical).map(|number| (kind, number)))
        });
        Ok(Self { names, text, key })
    }
}

struct Candidate {
    group: Uuid,
    number: i64,
    task: FileTaskIdentity,
    file: SpaceFileSummary,
    fields: Vec<(FileMatchPlace, String)>,
    goal_key: Option<String>,
    latest: Option<Uuid>,
    text: Option<ContentMatch>,
}

struct ContentMatch {
    version_id: Uuid,
    version: i64,
    at: i64,
    searched_bytes: Option<u64>,
    rendition: Option<String>,
}

type Scope = (Uuid, Uuid);
type Candidates = (Scope, Vec<Candidate>, Option<TurnedDown>, CursorBinding);

async fn read_candidates(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (query, words): (&FileSearchQuery, &Words),
) -> Result<Candidates, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let identity = authorized.identity(handle).await?;
    let scope = (authorized.space.tenant_id, authorized.space.id);
    let tx = handle.transaction();
    let filters = resolve_filters(state, tx, caller, scope, &query.filters).await?;
    let binding_input = serde_json::to_string(&(scope, &filters, query.q.trim(), query.sort))
        .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("file-search:{}", sha256_hex(&binding_input)),
        1,
        caller,
    );
    let Some(filters) = filters else {
        return Ok((scope, Vec::new(), None, binding));
    };
    let files =
        readable_candidates(state, tx, caller, scope, (filters.0, filters.1.as_deref())).await?;
    let (candidates, turned_down) =
        candidate_details(state, handle, caller, (scope, identity, words), files).await?;
    Ok((scope, candidates, Some(turned_down), binding))
}

async fn readable_candidates(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    scope: Scope,
    filters: (Option<Uuid>, Option<&[Uuid]>),
) -> Result<Vec<space_agent_file::Model>, AgentFileError> {
    let repo = AgentFileRepository::builder().connection(tx).build();
    let mut files = repo.search_candidates(scope, filters).await?;
    let records = files
        .iter()
        .map(|file| ReadRecord {
            tenant_id: scope.0,
            space_id: scope.1,
            id: file.id,
            target_id: file.id.to_string(),
        })
        .collect();
    let allowed = readable_records(
        state,
        tx,
        Some(caller),
        ("get_file", TargetKind::File),
        records,
    )
    .await?;
    files.retain(|file| allowed.contains(&file.id));
    Ok(files)
}

async fn candidate_details(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (scope, identity, words): (Scope, SpaceIdentity, &Words),
    mut files: Vec<space_agent_file::Model>,
) -> Result<(Vec<Candidate>, TurnedDown), AgentFileError> {
    let tx = handle.transaction();
    let versions = FileVisibility::load_for_search(tx, &files).await?;
    files.retain(|file| versions.visible(file));
    let tasks = files
        .iter()
        .filter_map(|file| file.task_id)
        .collect::<Vec<_>>();
    let owners = search_owners(state, tx, caller, &tasks).await?;
    let ids = files.iter().map(|file| file.id).collect::<Vec<_>>();
    let mut contents = file_contents(state, handle, scope, &ids, words).await?;
    let names = agent_names_for_caller(tx, &[scope.1], caller).await?;
    let people = file_person_names(tx, &caller.tenant_id, &files, versions.rows()).await?;
    let turned_down = TurnedDown::load(tx, &files).await?;
    let reports = LinkReports::load(tx, &files).await?;
    let mut candidates = Vec::with_capacity(files.len());
    for file in files {
        let Some(owner) = file.task_id.and_then(|task| owners.get(&task)) else {
            continue;
        };
        let id = file.id;
        let number = file.number;
        let mut summary = file_summary(
            file,
            versions.version(id),
            owner.0.number,
            (&names, &people),
            state.settings(),
        )?;
        summary.space = Some(identity.clone());
        turned_down.mark(id, &mut summary.file);
        reports.mark(id, &mut summary.file);
        let task = FileTaskIdentity::from_model(owner.0.clone(), state.settings());
        let fields = name_fields(&summary, &task, owner.1.as_ref());
        let goal_key = owner.1.as_ref().map(|(key, _)| key.clone());
        candidates.push(Candidate {
            group: owner.0.id,
            number,
            task,
            file: summary,
            fields,
            goal_key,
            latest: versions.version(id).map(|row| row.id),
            text: contents.remove(&id),
        });
    }
    let slots = candidates
        .iter_mut()
        .filter_map(|row| file_slot(&mut row.file.file))
        .collect();
    add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
    Ok((candidates, turned_down))
}

type FilterIds = (Option<Uuid>, Option<Vec<Uuid>>);

async fn resolve_filters(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    scope: Scope,
    filters: &SpaceFileFilters,
) -> Result<Option<FilterIds>, AgentFileError> {
    match resolve_file_filters(tx, scope, filters).await? {
        FilterResolution::Matched(task, files) => Ok(Some((task, files))),
        FilterResolution::Empty => Ok(None),
        FilterResolution::Mismatch(ids) => {
            let readable =
                readable_candidates(state, tx, caller, scope, (None, Some(&ids))).await?;
            if readable.is_empty() {
                return Ok(None);
            }
            Err(AgentFileError::InvalidFilter("name"))
        }
    }
}

type Owner = (space_task::Model, Option<(String, String)>);

async fn search_owners(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Owner>, AgentFileError> {
    let tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(ids)
        .await?;
    let goals = tasks
        .iter()
        .filter_map(|task| task.goal_id)
        .collect::<Vec<_>>();
    let goal_repo = GoalRepository::builder().connection(tx).build();
    let mut goal_rows = Vec::new();
    for ids in unique_uuids(&goals).chunks(RESULT_BATCH) {
        goal_rows.extend(goal_repo.by_ids(ids).await?);
    }
    let allowed =
        readable_live_goals(state.caller_policy(), tx, Some(caller), goal_rows.iter()).await?;
    let goals = goal_rows
        .into_iter()
        .filter(|row| allowed.contains(&row.id))
        .map(|row| (row.id, (format_key(KeyKind::Goal, row.number), row.title)))
        .collect::<HashMap<_, _>>();
    Ok(tasks
        .into_iter()
        .map(|task| {
            let goal = task.goal_id.and_then(|id| goals.get(&id)).cloned();
            (task.id, (task, goal))
        })
        .collect())
}

async fn file_contents(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    scope: Scope,
    ids: &[Uuid],
    words: &Words,
) -> Result<HashMap<Uuid, ContentMatch>, AgentFileError> {
    let tx = handle.transaction();
    let limit = i64::try_from(file_text_limit(state)).map_err(anyhow::Error::from)?;
    let mut found = HashMap::new();
    let matches = FileTextRepository(tx)
        .matching(scope, ids, &words.text, limit)
        .await?;
    for (version_id, file, version, at, cut) in matches {
        retain_content(
            &mut found,
            file,
            ContentMatch {
                version_id,
                version,
                at: wire_time(at),
                searched_bytes: cut.and_then(|bytes| u64::try_from(bytes).ok()),
                rendition: None,
            },
        );
    }
    let characters = state.settings().core.knowledge_snippet_characters.get();
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .visit_search_renditions(scope, ids, |(version_id, file, version, at, rendition)| {
            if found.get(&file).is_none_or(|old| old.version < version)
                && contains_words(&rendition, &words.text)
            {
                found.insert(
                    file,
                    ContentMatch {
                        version_id,
                        version,
                        at: wire_time(at),
                        searched_bytes: None,
                        rendition: Some(file_snippet(&rendition, &words.text[0], characters)),
                    },
                );
            }
        })
        .await?;
    Ok(found)
}

fn retain_content(found: &mut HashMap<Uuid, ContentMatch>, file: Uuid, hit: ContentMatch) {
    if found.get(&file).is_none_or(|old| old.version < hit.version) {
        found.insert(file, hit);
    }
}

fn name_fields(
    file: &SpaceFileSummary,
    task: &FileTaskIdentity,
    goal: Option<&(String, String)>,
) -> Vec<(FileMatchPlace, String)> {
    use FileMatchPlace::*;
    let mut fields = vec![
        (Key, file.file.key.clone()),
        (Task, task.key.clone()),
        (Task, task.title.clone()),
    ];
    if let Some((key, title)) = goal {
        fields.extend([(Task, key.clone()), (Task, title.clone())]);
    }
    if let Some(link) = &file.file.link {
        if let Some(title) = &link.title {
            fields.push((LinkTitle, title.clone()));
        }
        if let Ok(address) = Url::parse(&link.address)
            && let Some(host) = address.host_str()
        {
            fields.push((Link, host.to_owned()));
        }
        if let Some(version) = &link.version {
            fields.push((Link, version.clone()));
        }
    } else {
        fields.push((Name, file.title.clone()));
    }
    fields
}

fn contains_words(haystack: &str, words: &[String]) -> bool {
    let folded = fold_letters(haystack);
    !words.is_empty() && words.iter().all(|word| folded.contains(word))
}

#[derive(Clone, Copy, Eq, Ord, PartialOrd, PartialEq, Deserialize, Serialize)]
struct Rank(u8, usize, Reverse<usize>, Reverse<i64>, Uuid);

struct RankedHit {
    priority: u8,
    mistakes: usize,
    number: i64,
    at: i64,
    hit: FileHit,
    text: HitText,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct HitText {
    latest: Option<Uuid>,
    matched: Option<Uuid>,
    snippet: bool,
}

fn score(
    mut candidate: Candidate,
    words: &Words,
    typed: &mut Typed<'_>,
    characters: usize,
) -> Option<RankedHit> {
    use FileMatchPlace::*;
    let file = &candidate.file.file;
    if let Some(name) = &file.agent_name {
        candidate.fields.push((Agent, name.clone()));
    }
    if let Some(mark) = &file.agent_mark {
        candidate.fields.extend([
            (Agent, mark.vendor.name.clone()),
            (Agent, mark.sponsor.name.clone()),
        ]);
    }
    let name = name_match(&candidate, words, typed);
    let (priority, mistakes, place, snippet, by) =
        if let Some((priority, mistakes, place, text)) = name {
            (
                priority,
                mistakes,
                place,
                file_snippet(&text, &words.text[0], characters),
                None,
            )
        } else if let Some(summary) = &file.summary
            && contains_words(summary, &words.text)
        {
            (
                2,
                0,
                Description,
                file_snippet(summary, &words.text[0], characters),
                file.agent_name.clone(),
            )
        } else {
            return score_content(candidate);
        };
    let found = FileMatch {
        place,
        version: file.version,
        by,
        snippet,
        searched_bytes: None,
        scanned: file.scanned,
        state: file.state,
    };
    Some(RankedHit {
        priority,
        mistakes,
        number: candidate.number,
        at: file.completed_at,
        hit: FileHit {
            file: candidate.file,
            found,
        },
        text: HitText {
            latest: candidate.latest,
            matched: candidate.latest,
            snippet: false,
        },
    })
}

fn score_content(candidate: Candidate) -> Option<RankedHit> {
    let content = candidate.text?;
    let text = HitText {
        latest: candidate.latest,
        matched: Some(content.version_id),
        snippet: content.rendition.is_none(),
    };
    let (place, snippet) = content
        .rendition
        .map_or((FileMatchPlace::Text, String::new()), |snippet| {
            (FileMatchPlace::Rendition, snippet)
        });
    let found = FileMatch {
        place,
        snippet,
        by: None,
        version: u64::try_from(content.version).ok(),
        searched_bytes: content.searched_bytes,
        scanned: None,
        state: None,
    };
    Some(RankedHit {
        priority: 3,
        mistakes: 0,
        number: candidate.number,
        at: content.at,
        hit: FileHit {
            file: candidate.file,
            found,
        },
        text,
    })
}

fn file_snippet(content: &str, word: &str, characters: usize) -> String {
    matching_snippet(content, word, characters)
        .unwrap_or_else(|| content.trim().chars().take(characters).collect())
}

fn name_match(
    candidate: &Candidate,
    words: &Words,
    typed: &mut Typed<'_>,
) -> Option<(u8, usize, FileMatchPlace, String)> {
    if let Some((kind, number)) = words.key {
        let key = format_key(kind, number);
        let exact = match kind {
            KeyKind::File if key == candidate.file.file.key => {
                Some((0, 0, FileMatchPlace::Key, key))
            }
            KeyKind::Task if key == candidate.task.key => Some((0, 0, FileMatchPlace::Task, key)),
            KeyKind::Goal if candidate.goal_key.as_ref() == Some(&key) => {
                Some((0, 0, FileMatchPlace::Task, key))
            }
            _ => None,
        };
        if exact.is_some() {
            return exact;
        }
    }
    if words.names.is_empty() {
        return None;
    }
    let fields = candidate
        .fields
        .iter()
        .filter(|(place, _)| words.key.is_none() || !matches!(place, FileMatchPlace::Key));
    let single = fields
        .clone()
        .filter_map(|(place, value)| {
            typed
                .mistakes(&fold(value))
                .map(|mistakes| (mistakes, *place, value))
        })
        .min_by_key(|(mistakes, _, _)| *mistakes);
    if let Some((mistakes, place, value)) = single {
        return Some((1, mistakes, place, value.clone()));
    }
    let combined = fields
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    typed
        .mistakes(&fold(&combined))
        .map(|mistakes| (1, mistakes, FileMatchPlace::Names, combined))
}

type PageTexts = HashMap<String, HitText>;

fn rank_page(
    candidates: Vec<Candidate>,
    words: &Words,
    binding: &CursorBinding,
    options: PageOptions,
    (sort, characters): (FileSearchSort, usize),
) -> Result<(FileSearchPage, PageTexts), AgentFileError> {
    let after = after_rank(binding, options.cursor.as_deref())?;
    let groups = rank_groups(candidates, words, sort, characters);
    collect_page(groups, binding, after, options.page_size)
}

type RankedGroup = (Rank, FileTaskIdentity, Vec<RankedHit>);

fn rank_groups(
    candidates: Vec<Candidate>,
    words: &Words,
    sort: FileSearchSort,
    characters: usize,
) -> Vec<RankedGroup> {
    let mut typed = Typed::new(&words.names);
    let mut groups = HashMap::<Uuid, (FileTaskIdentity, Vec<RankedHit>)>::new();
    for candidate in candidates {
        let group = candidate.group;
        let task = candidate.task.clone();
        if let Some(hit) = score(candidate, words, &mut typed, characters) {
            groups
                .entry(group)
                .or_insert_with(|| (task, Vec::new()))
                .1
                .push(hit);
        }
    }
    let mut groups = groups
        .into_iter()
        .map(|(id, (task, mut hits))| {
            hits.sort_by(|left, right| file_order(left, sort).cmp(&file_order(right, sort)));
            let rank = group_rank(id, &hits, sort);
            (rank, task, hits)
        })
        .collect::<Vec<_>>();
    groups.sort_by_key(|(rank, _, _)| *rank);
    groups
}

fn collect_page(
    groups: Vec<RankedGroup>,
    binding: &CursorBinding,
    after: Option<Rank>,
    page_size: u64,
) -> Result<(FileSearchPage, PageTexts), AgentFileError> {
    let matches = groups
        .iter()
        .map(|(_, task, hits)| FileMatchCount {
            task_id: task.task_id.clone(),
            key: task.key.clone(),
            count: hits.len(),
        })
        .collect();
    let mut groups = groups
        .into_iter()
        .filter(|(rank, _, _)| after.is_none_or(|after| *rank > after));
    let rows = groups.by_ref().take(page_size as usize).collect::<Vec<_>>();
    let next_cursor = rows
        .last()
        .filter(|_| groups.next().is_some())
        .map(|(rank, _, _)| {
            serde_json::to_string(rank)
                .map(|key| encode_keyset(binding, SortKey::Text(key), rank.4))
        })
        .transpose()
        .map_err(anyhow::Error::from)?;
    let mut texts = HashMap::new();
    let items = rows
        .into_iter()
        .map(|(_, task, hits)| FileHitGroup {
            task,
            files: hits
                .into_iter()
                .map(|hit| {
                    if hit.text.latest.is_some() || hit.text.matched.is_some() {
                        texts.insert(hit.hit.file.file.id.clone(), hit.text);
                    }
                    hit.hit
                })
                .collect(),
        })
        .collect();
    Ok((
        FileSearchPage {
            items,
            matches,
            next_cursor,
        },
        texts,
    ))
}

fn after_rank(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<Rank>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(key) = position.sort_key else {
        return Err(AgentFileError::InvalidCursor);
    };
    let rank: Rank = serde_json::from_str(&key).map_err(|_| AgentFileError::InvalidCursor)?;
    if rank.4 != position.id || rank.0 > 3 {
        return Err(AgentFileError::InvalidCursor);
    }
    Ok(Some(rank))
}

fn file_order(hit: &RankedHit, sort: FileSearchSort) -> (u8, usize, Reverse<i64>, i64, &str) {
    let (priority, mistakes, time, number) = match sort {
        FileSearchSort::Best => (hit.priority, hit.mistakes, Reverse(0), hit.number),
        FileSearchSort::Newest => (0, 0, Reverse(hit.at), 0),
    };
    (priority, mistakes, time, number, &hit.hit.file.file.id)
}

fn group_rank(group: Uuid, hits: &[RankedHit], sort: FileSearchSort) -> Rank {
    let newest = hits.iter().map(|hit| hit.at).max().unwrap_or_default();
    match sort {
        FileSearchSort::Best => Rank(
            hits[0].priority,
            hits[0].mistakes,
            Reverse(hits.len()),
            Reverse(newest),
            group,
        ),
        FileSearchSort::Newest => Rank(0, 0, Reverse(0), Reverse(newest), group),
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SnippetFill {
    snippets: HashMap<Uuid, String>,
    limits: HashMap<Uuid, i64>,
    renditions: HashMap<Uuid, String>,
    older_versions: HashMap<Uuid, SearchVersionInfo>,
}

fn matched_older_state(
    file_id: Uuid,
    info: &SearchVersionInfo,
    turned_down: Option<&TurnedDown>,
) -> Option<FileVersionState> {
    let stored = info
        .state
        .as_deref()
        .and_then(|raw| FileVersionState::from_db(raw).ok());
    if info.agent_id.is_none() {
        return stored;
    }
    let version = info
        .version_number
        .and_then(|number| u64::try_from(number).ok());
    turned_down.map_or(stored, |td| td.state(file_id, version, stored))
}

fn apply_hit_text(
    hit: &mut FileHit,
    text: &HitText,
    turned_down: Option<&TurnedDown>,
    fill: &mut SnippetFill,
) {
    if let Some(id) = text.latest {
        hit.file.file.text = fill.renditions.remove(&id);
    }
    if let Some(snippet) = text.matched.and_then(|id| fill.snippets.get(&id)) {
        hit.found.snippet.clone_from(snippet);
    }
    hit.found.searched_bytes = text
        .matched
        .and_then(|id| fill.limits.get(&id))
        .and_then(|limit| u64::try_from(*limit).ok())
        .or(hit.found.searched_bytes);
    if let Some(id) = text.matched {
        if Some(id) == text.latest {
            hit.found.scanned = hit.file.file.scanned;
            hit.found.state = hit.file.file.state;
        } else if let Some(info) = fill.older_versions.get(&id) {
            hit.found.scanned = info.scanned;
            let file_id = Uuid::try_parse(&hit.file.file.id).ok();
            hit.found.state = file_id.and_then(|fid| matched_older_state(fid, info, turned_down));
        }
    }
}

async fn fill_snippets(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    scope: Scope,
    (words, texts, turned_down): (&Words, &PageTexts, Option<&TurnedDown>),
    page: &mut FileSearchPage,
) -> Result<(), AgentFileError> {
    let ids = texts
        .values()
        .filter(|text| text.snippet)
        .filter_map(|text| text.matched)
        .collect::<Vec<_>>();
    let versions = texts
        .values()
        .filter_map(|text| text.matched)
        .collect::<Vec<_>>();
    let latest = texts
        .values()
        .filter_map(|text| text.latest)
        .collect::<Vec<_>>();
    let older_ids = texts
        .values()
        .filter_map(|text| text.matched.filter(|id| Some(*id) != text.latest))
        .collect::<Vec<_>>();
    let limit = i64::try_from(file_text_limit(state)).map_err(anyhow::Error::from)?;
    let characters = state.settings().core.knowledge_snippet_characters.get();
    let repo = FileTextRepository(tx);
    let version_repo = AgentFileVersionRepository::builder().connection(tx).build();
    let mut fill = SnippetFill::builder()
        .snippets(
            repo.snippets(scope, &ids, limit, |text| {
                file_snippet(text, &words.text[0], characters)
            })
            .await?,
        )
        .limits(repo.cut_limits(scope, &versions, limit).await?)
        .renditions(version_repo.rendition_texts(scope, &latest).await?)
        .older_versions(version_repo.search_version_info(&older_ids).await?)
        .build();
    for hit in page.items.iter_mut().flat_map(|group| &mut group.files) {
        if let Some(text) = texts.get(&hit.file.file.id) {
            apply_hit_text(hit, text, turned_down, &mut fill);
        }
    }
    Ok(())
}
