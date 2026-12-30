use crate::token_policy::space_refusal;
use lorebay_types::{CursorBinding, KeysetPosition, SortKey, decode_keyset_cursor};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    CURSOR_VERSION, Space, SpaceError, SpaceView, SpaceVisibility, build_space, check_space,
    person_for, space_cursor_scope, space_page_in, space_position, tenant_space,
    valid_space_position,
};
use crate::domain::space_state::space_hold_at;
use crate::domain::{
    TaskKeyword, check_active_person,
    pagination::{cursor_binding, encode_keyset},
};
use crate::members::{SpaceMemberCounts, may_join_open};
use crate::operation::OperationAccess;
use crate::repository::{MemberRepository, OutsideSpaceRow, OutsideSpaces, SpaceRepository};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, MembershipPosition, OperationHandle, Page,
    PageOptions, SpaceAccessError, TenantKind,
};

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
#[expect(
    clippy::large_enum_variant,
    reason = "Hosts match the full Space record by value."
)]
pub enum ListedSpace {
    Found(FoundSpace),
    Member(Space),
    Open(OpenSpace),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FoundSpace {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub visibility: SpaceVisibility,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OpenSpace {
    #[serde(flatten)]
    pub identity: FoundSpace,
    pub about: Option<String>,
    pub counts: OpenSpaceCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joinable: Option<bool>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OpenSpaceCounts {
    pub people: u64,
    pub agents: u64,
}

impl From<SpaceMemberCounts> for OpenSpaceCounts {
    fn from(counts: SpaceMemberCounts) -> Self {
        Self {
            people: counts.people,
            agents: counts.agents,
        }
    }
}

pub async fn list_spaces(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
) -> Result<Page<ListedSpace>, SpaceError> {
    list_spaces_in(state, caller, options, q, SpaceView::Active).await
}

pub async fn list_spaces_in(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
    view: SpaceView,
) -> Result<Page<ListedSpace>, SpaceError> {
    list_spaces_filtered(state, caller, options, q, (view, None)).await
}

/// Lists memberships first, then eligible Open spaces and identities accessible through Reach.
pub async fn list_spaces_filtered(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    q: Option<&TaskKeyword>,
    (view, visibility): (SpaceView, Option<SpaceVisibility>),
) -> Result<Page<ListedSpace>, SpaceError> {
    options.validate(state.settings().core.pages.largest)?;
    TaskKeyword::check_length(q, state.settings().core.texts.search)
        .map_err(SpaceError::KeywordTooLong)?;
    let hash = space_cursor_scope(caller, q, view, visibility)?;
    let member_binding = cursor_binding(format!("spaces:{hash}"), CURSOR_VERSION, caller);
    let found_binding = cursor_binding(format!("spaces-outside:{hash}"), CURSOR_VERSION, caller);
    let found_position = options
        .cursor
        .as_deref()
        .and_then(|cursor| decode_keyset_cursor(&found_binding, cursor).ok());
    state
        .run_read(caller, "list_spaces", CallTarget::None, async |handle| {
            let limit = options.page_size;
            let outside = caller.token_space().is_none()
                && !caller.is_agent()
                && caller.tenant_kind == TenantKind::Org
                && view == SpaceView::Active;
            if outside || found_position.is_some() {
                check_active_person(handle, caller).await?;
            }
            if found_position.is_some() && !outside {
                return Err(SpaceError::InvalidCursor);
            }
            let mut page = if found_position.is_some() {
                Page {
                    items: Vec::new(),
                    next_cursor: None,
                }
            } else {
                let position = space_position(&member_binding, &options)?;
                let page = space_page_in(
                    state,
                    handle,
                    caller,
                    (options, (q, visibility), view, "list_spaces"),
                    (&member_binding, position),
                )
                .await?;
                Page {
                    items: page.items.into_iter().map(ListedSpace::Member).collect(),
                    next_cursor: page.next_cursor,
                }
            };
            if outside && page.next_cursor.is_none() {
                let sees_open = state.sees_open_spaces(handle.transaction(), caller).await?;
                let found = found_space_page(
                    handle,
                    caller,
                    (limit - page.items.len() as u64, sees_open),
                    (q, visibility),
                    (&found_binding, found_position),
                )
                .await?;
                page.items.extend(found.items);
                page.next_cursor = found.next_cursor;
            }
            Ok(page)
        })
        .await
}

/// Reads the space at the caller's current level of access.
pub async fn get_space_with_reach(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
) -> Result<ListedSpace, SpaceError> {
    state
        .run_read(
            caller,
            "get_space",
            CallTarget::Space(slug),
            async |handle| read_directory_space(state, handle, caller, slug, true).await,
        )
        .await
}

pub(in crate::domain) async fn read_directory_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    slug: &str,
    include_summary: bool,
) -> Result<ListedSpace, SpaceError> {
    match check_space(
        OperationAccess::Read(handle),
        caller,
        slug,
        super::READ_ROLES,
    )
    .await
    {
        Ok(authorized) => Ok(ListedSpace::Member(
            build_space(
                handle.transaction(),
                state.settings(),
                &caller.tenant_id,
                authorized,
                person_for(handle, caller).await?,
            )
            .await?,
        )),
        Err(SpaceAccessError::NotFound)
            if !caller.is_agent() && caller.tenant_kind == TenantKind::Org =>
        {
            let outside = read_outside_space(handle, caller, slug, include_summary).await?;
            if let Some(token) = caller.token.as_ref().filter(|token| token.space.is_some()) {
                return Err(CallerError::Refused(
                    space_refusal(handle.transaction(), token).await?,
                )
                .into());
            }
            Ok(outside)
        }
        Err(error) => Err(error.into()),
    }
}

async fn found_space_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (limit, sees_open): (u64, bool),
    filters: (Option<&TaskKeyword>, Option<SpaceVisibility>),
    (binding, position): (&CursorBinding, Option<KeysetPosition>),
) -> Result<Page<ListedSpace>, SpaceError> {
    let after = match position {
        None => None,
        Some(position) => match position.sort_key {
            SortKey::Integer(0) if position.id.is_nil() => None,
            SortKey::Text(name) if valid_space_position(&name, position.id) => {
                Some((name, position.id.to_string()))
            }
            _ => return Err(SpaceError::InvalidCursor),
        },
    };
    let person = person_for(handle, caller).await?;
    if !sees_open && !person.reach {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    }
    let tx = handle.transaction();
    let mut found = SpaceRepository::builder()
        .connection(tx)
        .build()
        .outside_page(
            OutsideSpaces {
                tenant: &caller.tenant_id,
                person: person.id,
                reach: person.reach,
                open: sees_open,
            },
            after.as_ref().map(|(name, id)| MembershipPosition {
                space_name: name,
                space_id: id,
            }),
            limit + 1,
            filters,
        )
        .await?;
    let has_more = found.len() as u64 > limit;
    found.truncate(limit as usize);
    let next_cursor = has_more.then(|| {
        let (key, id) = found.last().map_or_else(
            || (SortKey::Integer(0), Uuid::nil()),
            |row| (SortKey::Text(row.name_folded.clone()), row.id),
        );
        encode_keyset(binding, key, id)
    });
    let items = build_found_spaces(handle, caller, found).await?;
    Ok(Page { items, next_cursor })
}

async fn build_found_spaces(
    handle: OperationHandle<'_>,
    caller: &Caller,
    found: Vec<OutsideSpaceRow>,
) -> Result<Vec<ListedSpace>, SpaceError> {
    let open_ids: Vec<_> = found
        .iter()
        .filter(|row| row.joinable)
        .map(|row| row.id)
        .collect();
    let mut counts = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .space_member_counts(&caller.tenant_id, &open_ids)
        .await?;
    found
        .into_iter()
        .map(|row| {
            let identity = FoundSpace {
                id: row.id.to_string(),
                slug: row.slug,
                name: row.name,
                visibility: SpaceVisibility::try_from(row.visibility.as_str())?,
            };
            Ok(if row.joinable {
                ListedSpace::Open(OpenSpace {
                    identity,
                    about: row.about,
                    counts: counts.remove(&row.id).unwrap_or_default().into(),
                    joinable: None,
                })
            } else {
                ListedSpace::Found(identity)
            })
        })
        .collect()
}

async fn read_outside_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
    include_summary: bool,
) -> Result<ListedSpace, SpaceError> {
    check_active_person(handle, caller).await?;
    let tx = handle.transaction();
    let (space, slug) = tenant_space(tx, caller, reference).await?;
    let members = MemberRepository::builder().connection(tx).build();
    let membership = members
        .any_by_space_and_account(&space.id.to_string(), caller.person_id())
        .await?;
    let visibility =
        super::stored_visibility(space.visibility.as_deref())?.ok_or(SpaceAccessError::NotFound)?;
    let joinable = may_join_open(&space, membership.as_ref())?
        && space.state == "active"
        && space_hold_at(tx, &space).await?.is_none();
    let identity = FoundSpace {
        id: space.id.to_string(),
        slug,
        name: space.name,
        visibility,
    };
    if joinable && include_summary {
        let counts = members
            .space_member_counts(&caller.tenant_id, &[space.id])
            .await?
            .remove(&space.id)
            .unwrap_or_default()
            .into();
        return Ok(ListedSpace::Open(OpenSpace {
            identity,
            about: space.about,
            counts,
            joinable: Some(true),
        }));
    }
    if joinable || person_for(handle, caller).await?.reach {
        return Ok(ListedSpace::Found(identity));
    }
    Err(SpaceAccessError::NotFound.into())
}
