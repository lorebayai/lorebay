use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::operation::OperationAccess;
use crate::repository::{KnowledgeListRequest, KnowledgeListRow, KnowledgeRepository};
use crate::{CallTarget, Caller, LibraryState};

use super::key::{KeyKind, format_key};
use super::knowledge_input::validate_knowledge_path;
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
}

pub async fn list_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: KnowledgeFilters,
) -> Result<Page<KnowledgeListItem>, KnowledgeError> {
    options.validate(state.settings().core.pages.largest)?;
    let (binding, after) = decode_knowledge_cursor(caller, space, &options, &filters)?;
    state
        .run_read(
            caller,
            "list_knowledge",
            CallTarget::Space(space),
            async |handle| {
                let access = OperationAccess::Read(handle);
                let space = check_space(access, caller, space, READ_ROLES).await?;
                let mut rows = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .list(KnowledgeListRequest {
                        space: &space.space.id.to_string(),
                        prefix: filters.prefix.as_deref(),
                        keyword: filters.keyword.as_ref().map(TaskKeyword::as_str),
                        after: after.as_deref(),
                        limit: options.page_size + 1,
                    })
                    .await?;
                let has_more = rows.len() > options.page_size as usize;
                rows.truncate(options.page_size as usize);
                let next_cursor = rows.last().filter(|_| has_more).map(|row| {
                    encode_keyset(&binding, SortKey::Text(row.position.clone()), row.id)
                });
                let level = filters
                    .prefix
                    .as_ref()
                    .map_or(0, |prefix| prefix.split('/').count());
                let identity = space.identity(handle).await?;
                Ok(Page {
                    items: rows
                        .into_iter()
                        .map(|row| {
                            listed_item(
                                row,
                                level,
                                filters.keyword.is_some(),
                                (&identity, state.settings()),
                            )
                        })
                        .collect(),
                    next_cursor,
                })
            },
        )
        .await
}

fn decode_knowledge_cursor(
    caller: &Caller,
    space: &str,
    options: &PageOptions,
    filters: &KnowledgeFilters,
) -> Result<(CursorBinding, Option<String>), KnowledgeError> {
    let scope = serde_json::to_string(&(
        space,
        &filters.prefix,
        filters.keyword.as_ref().map(TaskKeyword::as_str),
    ))
    .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("knowledge:{}", sha256_hex(&scope)), 1, caller);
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

fn listed_item(
    row: KnowledgeListRow,
    level: usize,
    search: bool,
    (space, settings): (&super::SpaceIdentity, &crate::LibrarySettings),
) -> KnowledgeListItem {
    let levels: Vec<_> = row.path.split('/').collect();
    if !search && levels.len() > level + 1 {
        KnowledgeListItem {
            space: Some(space.clone()),
            id: None,
            path: format!("{}/", levels[..=level].join("/")),
            name: super::knowledge_input::derive_knowledge_display_name(levels[level]),
            key: None,
            short_link: None,
            summary: None,
        }
    } else {
        KnowledgeListItem {
            space: Some(space.clone()),
            id: Some(row.id.to_string()),
            name: super::knowledge::display_name_or_derived(
                &row.path,
                row.display_name.as_deref(),
                row.derived_display_name.as_deref(),
            ),
            path: row.path,
            key: Some(format_key(KeyKind::Knowledge, row.number)),
            short_link: super::short_links::short_link(
                settings,
                super::short_links::LinkKind::Knowledge,
                &row.link_token,
            ),
            summary: Some(row.summary),
        }
    }
}
