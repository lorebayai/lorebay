use std::collections::HashMap;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space;
use crate::operation::{OperationAccess, OperationHandle};
use crate::repository::{
    KnowledgeListRequest, KnowledgeListRow, KnowledgeRepository, KnowledgeSearchRow, RESULT_BATCH,
    folded_entry_name,
};
use crate::{CallTarget, Caller, KNOWLEDGE_SEARCH_SURFACE, LibraryState, TargetKind, fold_letters};

use super::key::{KeyKind, format_key};
use super::knowledge_input::validate_knowledge_path;
use super::knowledge_search::{KnowledgeSearch, SearchHit, SearchSnapshot};
use super::knowledge_snippet::matching_snippet_by;
use super::live::{ReadRecord, readable_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::space_access::{READ_ROLES, check_space};
use super::{KnowledgeError, Page, PageOptions, TaskKeyword};

// Keyword cursors carry (sort_key, cutoff_number, cutoff_version_id, entry_id), distinct from folder text cursors.
const KEYWORD_CURSOR_VERSION: u16 = 3;
const FOLDER_CURSOR_VERSION: u16 = 1;

#[derive(Clone, Debug)]
pub struct KnowledgeFilters {
    prefix: Option<String>,
    keyword: Option<TaskKeyword>,
}

impl KnowledgeFilters {
    pub fn new(prefix: Option<String>, keyword: Option<String>) -> Result<Self, KnowledgeError> {
        if prefix.is_some() && keyword.is_some() {
            return Err(KnowledgeError::InvalidFilter);
        }
        let prefix = prefix
            .map(|prefix| {
                let prefix = prefix.strip_suffix('/').unwrap_or(&prefix);
                validate_knowledge_path(prefix).map_err(|_| KnowledgeError::InvalidFilter)?;
                Ok::<_, KnowledgeError>(prefix.to_lowercase())
            })
            .transpose()?;
        let keyword = keyword
            .map(|keyword| {
                TaskKeyword::try_from(keyword).map_err(|_| KnowledgeError::InvalidFilter)
            })
            .transpose()?;
        Ok(Self { prefix, keyword })
    }

    /// A search's words, held to one folder when it is named.
    pub fn search(words: String, folder: Option<String>) -> Result<Self, KnowledgeError> {
        let folder = Self::new(folder, None)?.prefix;
        let mut filters = Self::new(None, Some(words))?;
        filters.prefix = folder;
        Ok(filters)
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeListItem {
    #[builder(default = None)]
    pub space: Option<super::SpaceIdentity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Where a keyword matched the body, when the name and summary don't hold every matched word.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Lists a space's entries by folder, or those holding at least one word of a keyword, best first.
pub async fn list_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: KnowledgeFilters,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_knowledge",
            CallTarget::Space(space),
            async |handle| {
                let access = OperationAccess::Read(handle);
                let found = check_space(access, caller, space, READ_ROLES).await?;
                let id = found.space.id.to_string();
                // A keyword's cursor names the space itself, since a slug can pass to another.
                let scope = filters.keyword.as_ref().map_or(space, |_| &id);
                let (binding, after) = decode_knowledge_cursor(caller, scope, &options, &filters)?;
                let identity = found.identity(handle).await?;
                if let Some(keyword) = filters.keyword.as_ref().map(TaskKeyword::as_str) {
                    let context = SearchContext {
                        state,
                        caller,
                        space: &found.space,
                        filters: &filters,
                        identity: &identity,
                    };
                    return list_by_keyword(context, handle, keyword, (&binding, after), &options)
                        .await;
                }
                let after_folder = match after {
                    Some(ListCursor::Folder(path)) => Some(path),
                    _ => None,
                };
                list_by_folder(
                    (state, caller, &id),
                    handle,
                    (&filters, &identity),
                    (&binding, after_folder.as_deref()),
                    options.page_size,
                )
                .await
            },
        )
        .await
}

struct SearchContext<'a> {
    state: &'a LibraryState,
    caller: &'a Caller,
    space: &'a space::Model,
    filters: &'a KnowledgeFilters,
    identity: &'a super::SpaceIdentity,
}

async fn list_by_keyword(
    context: SearchContext<'_>,
    handle: OperationHandle<'_>,
    keyword: &str,
    (binding, after): (&CursorBinding, Option<ListCursor>),
    options: &PageOptions,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    let search = KnowledgeSearch::new(keyword);
    let after_hit = match after {
        Some(ListCursor::Keyword(hit, snapshot)) => Some((hit, snapshot)),
        _ => None,
    };
    if search.is_empty() {
        return if after_hit.is_some() {
            Err(KnowledgeError::InvalidCursor)
        } else {
            Ok(Page {
                items: Vec::new(),
                next_cursor: None,
            })
        };
    }
    let (mut rows, snapshot) = search_rows(
        (context.state, context.caller),
        handle,
        (context.space, context.filters.prefix.as_deref()),
        (&search, after_hit),
        options.page_size + 1,
    )
    .await?;
    let has_more = rows.len() > options.page_size as usize;
    rows.truncate(options.page_size as usize);
    let next_cursor = match (rows.last().filter(|_| has_more), snapshot) {
        (Some((hit, _)), Some(snapshot)) => Some(encode_keyset(
            binding,
            SortKey::Text(hit.encode_cursor(snapshot)),
            hit.id,
        )),
        _ => None,
    };
    let listed = Listed::new(
        context.filters,
        Some(&search),
        context.identity,
        context.state.settings(),
    );
    Ok(Page {
        items: rows
            .into_iter()
            .map(|(_, row)| listed.search_item(row))
            .collect(),
        next_cursor,
    })
}

async fn list_by_folder(
    (state, caller, space_id): (&LibraryState, &Caller, &str),
    handle: OperationHandle<'_>,
    (filters, identity): (&KnowledgeFilters, &super::SpaceIdentity),
    (binding, after): (&CursorBinding, Option<&str>),
    page_size: u64,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    let request = KnowledgeListRequest {
        tenant: &caller.tenant_id,
        space: space_id,
        prefix: filters.prefix.as_deref(),
        after,
        limit: page_size + 1,
    };
    let mut rows = KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build()
        .list(request)
        .await?;
    let has_more = rows.len() > page_size as usize;
    rows.truncate(page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_keyset(binding, SortKey::Text(row.position.clone()), row.id));
    let listed = Listed::new(filters, None, identity, state.settings());
    Ok(Page {
        items: rows
            .into_iter()
            .map(|row| listed.folder_item(row))
            .collect(),
        next_cursor,
    })
}

/// A person's search: the keyword list, served where Knowledge search is released.
pub async fn search_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: KnowledgeFilters,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    if !state.settings().released.contains(KNOWLEDGE_SEARCH_SURFACE) {
        return Err(KnowledgeError::Unsupported);
    }
    list_knowledge(state, caller, space, options, filters).await
}

enum ListCursor {
    Folder(String),
    Keyword(SearchHit, SearchSnapshot),
}

/// Streams and ranks keyword matches at a stable snapshot, then fetches one readable page.
async fn search_rows(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    (space, prefix): (&space::Model, Option<&str>),
    (search, after): (&KnowledgeSearch, Option<(SearchHit, SearchSnapshot)>),
    limit: u64,
) -> Result<(Vec<(SearchHit, KnowledgeSearchRow)>, Option<SearchSnapshot>), KnowledgeError> {
    let repository = KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build();
    let after_snapshot = after.map(|(_, snapshot)| snapshot);
    let (mut hits, max_version_id) =
        score_hits(&repository, space, prefix, search, after_snapshot).await?;
    hits.sort_unstable();
    let after_hit = after.map(|(hit, _)| hit);
    let eligible: Vec<SearchHit> = hits
        .into_iter()
        .filter(|hit| after_hit.is_none_or(|cursor| *hit > cursor))
        .collect();
    let wanted = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut chosen = Vec::new();
    for chunk in eligible.chunks(RESULT_BATCH) {
        chosen.extend(filter_readable((state, caller), handle, space, chunk).await?);
        if chosen.len() >= wanted {
            chosen.truncate(wanted);
            break;
        }
    }
    let snapshot = match after_snapshot {
        Some(snapshot) => Some(snapshot),
        None if chosen.len() >= wanted => {
            let version_id = if prefix.is_some() {
                repository
                    .latest_version_id(space.tenant_id, space.id)
                    .await?
            } else {
                max_version_id
            };
            version_id.map(|version_id| SearchSnapshot {
                number: space.next_knowledge_number,
                version_id,
            })
        }
        None => None,
    };
    let ids: Vec<Uuid> = chosen.iter().map(|hit| hit.id).collect();
    let fetched = repository
        .search_rows_by_ids(&space.tenant_id.to_string(), &space.id.to_string(), &ids)
        .await?;
    let mut by_id: HashMap<Uuid, KnowledgeSearchRow> =
        fetched.into_iter().map(|row| (row.id, row)).collect();
    let rows = chosen
        .into_iter()
        .filter_map(|hit| by_id.remove(&hit.id).map(|row| (hit, row)))
        .collect();
    Ok((rows, snapshot))
}

async fn score_hits(
    repository: &KnowledgeRepository<'_, sea_orm::DatabaseTransaction>,
    space: &space::Model,
    prefix: Option<&str>,
    search: &KnowledgeSearch,
    snapshot: Option<SearchSnapshot>,
) -> Result<(Vec<SearchHit>, Option<Uuid>), KnowledgeError> {
    let mut hits = Vec::new();
    let mut max_version_id: Option<Uuid> = None;
    if let Some(snapshot) = snapshot {
        repository
            .visit_snapshot_texts(
                (space.tenant_id, space.id),
                (snapshot.number, snapshot.version_id),
                prefix,
                |row| {
                    let name = folded_entry_name(&row.path, row.display_name.as_deref());
                    let summary = row.summary.as_deref().unwrap_or("");
                    let content = row.content.as_deref().unwrap_or("");
                    let text = fold_letters(&format!("{summary}\n{content}"));
                    let newlines = summary.bytes().filter(|&b| b == b'\n').count();
                    if let Some(sort_key) = search.score(&name, &text, newlines) {
                        hits.push(SearchHit {
                            sort_key,
                            id: row.id,
                        });
                    }
                },
            )
            .await?;
        return Ok((hits, Some(snapshot.version_id)));
    }
    repository
        .visit_search_texts((space.tenant_id, space.id), prefix, |row| {
            max_version_id = max_version_id.max(Some(row.version_id));
            let text = row.text_folded.as_deref().unwrap_or("");
            let summary_newlines = row
                .summary
                .as_deref()
                .map_or(0, |summary| summary.bytes().filter(|&b| b == b'\n').count());
            if let Some(sort_key) = search.score(&row.name_folded, text, summary_newlines) {
                hits.push(SearchHit {
                    sort_key,
                    id: row.id,
                });
            }
        })
        .await?;
    Ok((hits, max_version_id))
}

async fn filter_readable(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: &space::Model,
    chunk: &[SearchHit],
) -> Result<Vec<SearchHit>, KnowledgeError> {
    let records = chunk
        .iter()
        .map(|hit| ReadRecord {
            tenant_id: space.tenant_id,
            space_id: space.id,
            id: hit.id,
            target_id: hit.id.to_string(),
        })
        .collect();
    let read = ("get_knowledge", TargetKind::KnowledgeEntry);
    let readable =
        readable_records(state, handle.transaction(), Some(caller), read, records).await?;
    Ok(chunk
        .iter()
        .copied()
        .filter(|hit| readable.contains(&hit.id))
        .collect())
}

fn decode_knowledge_cursor(
    caller: &Caller,
    space: &str,
    options: &PageOptions,
    filters: &KnowledgeFilters,
) -> Result<(CursorBinding, Option<ListCursor>), KnowledgeError> {
    let keyword = filters.keyword.as_ref().map(TaskKeyword::as_str);
    let scope =
        serde_json::to_string(&(space, &filters.prefix, keyword)).map_err(anyhow::Error::from)?;
    let version = if keyword.is_some() {
        KEYWORD_CURSOR_VERSION
    } else {
        FOLDER_CURSOR_VERSION
    };
    let binding = cursor_binding(format!("knowledge:{}", sha256_hex(&scope)), version, caller);
    let Some(position) = decode_keyset(
        &binding,
        options.cursor.as_deref(),
        KnowledgeError::InvalidCursor,
    )?
    else {
        return Ok((binding, None));
    };
    let after = match (keyword.is_some(), position.sort_key) {
        (true, SortKey::Text(raw)) => {
            let (hit, snapshot) =
                SearchHit::parse_cursor(&raw, position.id).ok_or(KnowledgeError::InvalidCursor)?;
            ListCursor::Keyword(hit, snapshot)
        }
        (false, SortKey::Text(after)) if !after.is_empty() => ListCursor::Folder(after),
        _ => return Err(KnowledgeError::InvalidCursor),
    };
    Ok((binding, Some(after)))
}

/// How one answer's rows become its items.
struct Listed<'a> {
    level: usize,
    search: Option<&'a KnowledgeSearch>,
    space: &'a super::SpaceIdentity,
    settings: &'a crate::LibrarySettings,
}

impl<'a> Listed<'a> {
    fn new(
        filters: &KnowledgeFilters,
        search: Option<&'a KnowledgeSearch>,
        space: &'a super::SpaceIdentity,
        settings: &'a crate::LibrarySettings,
    ) -> Self {
        Self {
            level: filters
                .prefix
                .as_ref()
                .map_or(0, |prefix| prefix.split('/').count()),
            search,
            space,
            settings,
        }
    }

    fn folder_item(&self, row: KnowledgeListRow) -> KnowledgeListItem {
        let levels: Vec<_> = row.path.split('/').collect();
        if levels.len() > self.level + 1 {
            return KnowledgeListItem {
                space: Some(self.space.clone()),
                id: None,
                path: format!("{}/", levels[..=self.level].join("/")),
                name: super::knowledge_input::derive_knowledge_display_name(levels[self.level]),
                key: None,
                short_link: None,
                summary: None,
                snippet: None,
            };
        }
        self.entry_item(
            (row.id, row.number, row.link_token),
            (row.path, row.display_name, row.derived_display_name),
            row.summary,
            None,
        )
    }

    fn search_item(&self, row: KnowledgeSearchRow) -> KnowledgeListItem {
        let snippet = self.snippet(&row);
        self.entry_item(
            (row.id, row.number, row.link_token),
            (row.path, row.display_name, row.derived_display_name),
            row.summary,
            snippet,
        )
    }

    fn entry_item(
        &self,
        (id, number, link_token): (Uuid, i64, String),
        (path, display_name, derived_display_name): (String, Option<String>, Option<String>),
        summary: String,
        snippet: Option<String>,
    ) -> KnowledgeListItem {
        KnowledgeListItem {
            space: Some(self.space.clone()),
            id: Some(id.to_string()),
            name: super::knowledge::display_name_or_derived(
                &path,
                display_name.as_deref(),
                derived_display_name.as_deref(),
            ),
            path,
            key: Some(format_key(KeyKind::Knowledge, number)),
            short_link: super::short_links::short_link(
                self.settings,
                super::short_links::LinkKind::Knowledge,
                &link_token,
            ),
            summary: Some(summary),
            snippet,
        }
    }

    fn snippet(&self, row: &KnowledgeSearchRow) -> Option<String> {
        let search = self.search?;
        let content = row.content.as_deref()?;
        let name = folded_entry_name(&row.path, row.display_name.as_deref());
        let summary = fold_letters(&row.summary);
        let body = fold_letters(content);
        let term = search.snippet_term(&name, &summary, &body)?;
        let characters = self.settings.core.knowledge_snippet_characters.get();
        matching_snippet_by(content, characters, |folded| {
            term.find_snippet_match(folded)
        })
    }
}
