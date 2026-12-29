use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::entity::space;
use crate::operation::{OperationAccess, OperationHandle};
use crate::repository::{
    KnowledgeListRequest, KnowledgeListRow, KnowledgeRepository, folded_entry_name,
};
use crate::{
    CallTarget, Caller, KNOWLEDGE_SEARCH_SURFACE, LibraryState, TargetKind, fold_letters,
    folded_words,
};

use super::key::{KeyKind, format_key};
use super::knowledge_input::validate_knowledge_path;
use super::knowledge_snippet::matching_snippet;
use super::live::{ReadRecord, readable_records};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::space_access::{READ_ROLES, check_space};
use super::{KnowledgeError, Page, PageOptions, TaskKeyword};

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
    /// Where a keyword matched the text, when the name and summary don't hold every word.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Lists a space's entries by folder, or those holding every word of a keyword, best first.
pub async fn list_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: KnowledgeFilters,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    TaskKeyword::check_length(filters.keyword.as_ref(), state.settings().core.texts.search)
        .map_err(KnowledgeError::KeywordTooLong)?;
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
                let request = KnowledgeListRequest {
                    tenant: &caller.tenant_id,
                    space: &id,
                    prefix: filters.prefix.as_deref(),
                    keyword: filters.keyword.as_ref().map(TaskKeyword::as_str),
                    after: after.as_deref(),
                    limit: options.page_size + 1,
                };
                let mut rows = listed_rows((state, caller), handle, &found.space, request).await?;
                let has_more = rows.len() > options.page_size as usize;
                rows.truncate(options.page_size as usize);
                let next_cursor = rows.last().filter(|_| has_more).map(|row| {
                    encode_keyset(&binding, SortKey::Text(row.position.clone()), row.id)
                });
                let identity = found.identity(handle).await?;
                let listed = Listed::new(&filters, &identity, state.settings());
                Ok(Page {
                    items: rows.into_iter().map(|row| listed.item(row)).collect(),
                    next_cursor,
                })
            },
        )
        .await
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

/// Up to `limit` rows; a keyword's matches are text, so it keeps only entries the caller may read.
async fn listed_rows(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: &space::Model,
    request: KnowledgeListRequest<'_>,
) -> Result<Vec<KnowledgeListRow>, KnowledgeError> {
    let repository = KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build();
    if request.keyword.is_none() {
        return Ok(repository.list(request).await?);
    }
    let wanted = usize::try_from(request.limit).unwrap_or(usize::MAX);
    let mut kept = Vec::new();
    let mut after = request.after.map(str::to_owned);
    loop {
        let next = KnowledgeListRequest {
            after: after.as_deref(),
            ..request.clone()
        };
        let mut rows = repository.list(next).await?;
        let exhausted = rows.len() < wanted;
        after = rows.last().map(|row| row.position.clone());
        let records = rows
            .iter()
            .map(|row| ReadRecord {
                tenant_id: space.tenant_id,
                space_id: space.id,
                id: row.id,
                target_id: row.id.to_string(),
            })
            .collect();
        let read = ("get_knowledge", TargetKind::KnowledgeEntry);
        let tx = handle.transaction();
        let readable = readable_records(state, tx, Some(caller), read, records).await?;
        rows.retain(|row| readable.contains(&row.id));
        kept.append(&mut rows);
        if exhausted || kept.len() >= wanted {
            kept.truncate(wanted);
            return Ok(kept);
        }
    }
}

fn decode_knowledge_cursor(
    caller: &Caller,
    space: &str,
    options: &PageOptions,
    filters: &KnowledgeFilters,
) -> Result<(CursorBinding, Option<String>), KnowledgeError> {
    let keyword = filters.keyword.as_ref().map(TaskKeyword::as_str);
    let scope =
        serde_json::to_string(&(space, &filters.prefix, keyword)).map_err(anyhow::Error::from)?;
    // A keyword's positions lead with their rank, which the older path positions lack.
    let version = if keyword.is_some() { 2 } else { 1 };
    let binding = cursor_binding(format!("knowledge:{}", sha256_hex(&scope)), version, caller);
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        KnowledgeError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Text(after) if !after.is_empty() => Some(after),
            _ => return Err(KnowledgeError::InvalidCursor),
        },
        None => None,
    };
    Ok((binding, after))
}

/// How one answer's rows become its items.
struct Listed<'a> {
    level: usize,
    /// A keyword's folded words; absent for a listing by folder.
    words: Option<Vec<String>>,
    space: &'a super::SpaceIdentity,
    settings: &'a crate::LibrarySettings,
}

impl<'a> Listed<'a> {
    fn new(
        filters: &KnowledgeFilters,
        space: &'a super::SpaceIdentity,
        settings: &'a crate::LibrarySettings,
    ) -> Self {
        Self {
            level: filters
                .prefix
                .as_ref()
                .map_or(0, |prefix| prefix.split('/').count()),
            words: filters
                .keyword
                .as_ref()
                .map(|keyword| folded_words(keyword.as_str())),
            space,
            settings,
        }
    }

    fn item(&self, row: KnowledgeListRow) -> KnowledgeListItem {
        let level = self.level;
        let levels: Vec<_> = row.path.split('/').collect();
        if self.words.is_none() && levels.len() > level + 1 {
            return KnowledgeListItem {
                space: Some(self.space.clone()),
                id: None,
                path: format!("{}/", levels[..=level].join("/")),
                name: super::knowledge_input::derive_knowledge_display_name(levels[level]),
                key: None,
                short_link: None,
                summary: None,
                snippet: None,
            };
        }
        let snippet = self.snippet(&row);
        KnowledgeListItem {
            space: Some(self.space.clone()),
            id: Some(row.id.to_string()),
            name: super::knowledge::display_name_or_derived(
                &row.path,
                row.display_name.as_deref(),
                row.derived_display_name.as_deref(),
            ),
            path: row.path,
            key: Some(format_key(KeyKind::Knowledge, row.number)),
            short_link: super::short_links::short_link(
                self.settings,
                super::short_links::LinkKind::Knowledge,
                &row.link_token,
            ),
            summary: Some(row.summary),
            snippet,
        }
    }

    fn snippet(&self, row: &KnowledgeListRow) -> Option<String> {
        let words = self.words.as_ref()?;
        let name = folded_entry_name(&row.path, row.display_name.as_deref());
        let summary = fold_letters(&row.summary);
        let word = words
            .iter()
            .find(|word| !name.contains(word.as_str()) && !summary.contains(word.as_str()))?;
        let characters = self.settings.core.knowledge_snippet_characters.get();
        matching_snippet(row.content.as_deref()?, word, characters)
    }
}
