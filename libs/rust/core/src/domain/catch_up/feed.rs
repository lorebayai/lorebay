use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::feed_query::{FeedSpace, Selection, feed_access, space_in};
use super::feed_render::{Hydrated, hydrate, space_scope, tenant_scope};
use super::mutes::ActiveMutes;
use crate::domain::goals::{GoalHealthValue, GoalReading, GoalState, GoalTarget};
use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::stored::require_stored_id;
use crate::entity::{member, space, space_person};
use crate::repository::{addressable_space, agent_active_spaces, reader_active_spaces};
use crate::{
    Caller, CallerError, KnowledgeProposalVendor, LibraryState, NamespaceIdentity, RequestAudience,
    SpaceAccessError, TenantError, messages,
};

pub const FEED_SURFACE: lorebay_types::Surface = lorebay_types::Surface("feed");
pub const ACTIVITY_SURFACE: lorebay_types::Surface = lorebay_types::Surface("activity");
pub(super) const LIST_FEED: &str = "list_feed";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedFilters {
    #[builder(default = None)]
    pub space: Option<String>,
    #[builder(default = None)]
    pub goal: Option<String>,
    #[builder(default = None)]
    pub agent: Option<Uuid>,
    #[builder(default = None)]
    pub person: Option<Uuid>,
    #[builder(default = BTreeSet::new())]
    pub kinds: BTreeSet<String>,
    #[builder(default = None)]
    pub since: Option<DateTime<Utc>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within: Option<(DateTime<Utc>, DateTime<Utc>)>,
    #[builder(default = None)]
    pub cards: Option<BTreeSet<Uuid>>,
    #[builder(default = false)]
    pub include_muted: bool,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedPosition {
    #[builder(default = None)]
    pub limit: Option<usize>,
    #[builder(default = None)]
    pub cursor: Option<String>,
    #[builder(default = None)]
    pub before: Option<DateTime<Utc>>,
    #[builder(default = None)]
    pub before_card: Option<Uuid>,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FeedError {
    #[error("{}", .0.english())]
    BrowserOnly(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", .1.english())]
    Invalid(&'static str, Message),
    #[error("{}", self.message().english())]
    MutesUnsupported,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    PersonOnly(Option<String>),
    #[error("{}", self.message().english())]
    SeenStateUnsupported,
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    Timeout,
    #[error("{}", self.message().english())]
    TooManyMutes { count: usize, namespace: String },
}

impl FeedError {
    pub fn message(&self) -> Message {
        match self {
            Self::BrowserOnly(detail) | Self::Invalid(_, detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::MutesUnsupported => message!(messages, "core-server-feature-unsupported-mutes"),
            Self::NotFound => message!(messages, "core-not-found-generic-feed"),
            Self::PersonOnly(Some(sponsor)) => message!(
                messages,
                "core-caller-person-only-feed",
                sponsor = MessageValue::Text(sponsor.clone())
            ),
            Self::PersonOnly(None) => message!(messages, "core-caller-person-only-feed-generic"),
            Self::SeenStateUnsupported => {
                message!(messages, "core-server-feature-unsupported-seen-state")
            }
            Self::Space(error) => error.message(),
            Self::Tenant(error) => error.message(),
            Self::Timeout => message!(messages, "core-server-timeout-seen-mark"),
            Self::TooManyMutes { count, namespace } => message!(
                messages,
                "mutes-too-many",
                count = MessageValue::Count(i64::try_from(*count).unwrap_or(i64::MAX)),
                namespace = MessageValue::Text(namespace.clone())
            ),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedPage {
    pub namespace: NamespaceIdentity,
    pub space: Option<FeedIdentity>,
    pub items: Vec<FeedCard>,
    pub total: usize,
    pub next_cursor: Option<String>,
    pub next_before: Option<FeedBefore>,
    #[serde(skip)]
    pub shared_channel: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedIdentity {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedBefore {
    #[schema(format = DateTime)]
    pub at: String,
    #[schema(value_type = Option<String>, format = "uuid")]
    pub card: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedCard {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type = Vec<String>)]
    pub requested_ids: Vec<Uuid>,
    pub space: FeedIdentity,
    pub record: FeedAnchor,
    #[schema(format = DateTime)]
    pub newest_at: String,
    #[schema(format = DateTime)]
    pub first_at: String,
    pub count: usize,
    pub lines: Vec<FeedLine>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedAnchor {
    pub kind: String,
    pub id: String,
    pub key: Option<String>,
    pub title: String,
    pub state: Option<String>,
    /// `changes_requested` or `declined` when a done task's result was sent back.
    pub review: Option<String>,
    pub short_link: Option<String>,
    #[schema(required = true)]
    pub goal: Option<FeedGoal>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedGoal {
    pub state: GoalState,
    #[schema(required = true)]
    pub health: Option<GoalHealthValue>,
    pub checks_passed: usize,
    pub checks_total: usize,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedLine {
    pub kind: &'static str,
    pub actor: Option<FeedActor>,
    pub text: String,
    /// Set in web answers when the sentence already names its agent actor.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub text_names_actor: Option<bool>,
    #[schema(format = DateTime)]
    pub at: String,
    pub records: Vec<FeedRecord>,
    pub counts: BTreeMap<String, usize>,
    #[schema(value_type = Vec<String>)]
    pub changes: Vec<Uuid>,
    #[schema(no_recursion)]
    pub folded: Vec<FeedLine>,
    /// An open request's kind and blocking status in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub request: Option<FeedAsk>,
    /// A delivery or verdict's result in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub result: Option<FeedResult>,
    /// The count stated by a fold's label in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub label_count: Option<usize>,
    /// The permitted task failure reason in the author's words in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub failure_reason: Option<String>,
    /// The previous goal owner on a pass-on line in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub from: Option<FeedPerson>,
    /// The new goal owner on a pass-on line in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub to: Option<FeedPerson>,
    /// A target check reading and its target definition in a web answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub measure: Option<FeedMeasure>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedAsk {
    pub kind: String,
    pub blocking: bool,
    /// The short recorded question or prompt when present and readable.
    #[schema(required = true)]
    pub question: Option<String>,
}

/// A target check reading paired with its wording-version target definition.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedMeasure {
    pub reading: GoalReading,
    pub target: GoalTarget,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedResult {
    /// Only a live delivery can name the headline.
    #[schema(required = true)]
    pub headline: Option<String>,
    pub removed: bool,
    /// First uploaded requested deliverable the reader can open on a live delivery.
    #[schema(required = true)]
    pub file: Option<FeedRecord>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedActor {
    pub kind: &'static str,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    /// Present only when a person actor has left or was removed from the tenant.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
    pub sponsor: Option<FeedPerson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub vendor: Option<KnowledgeProposalVendor>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct FeedPerson {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    /// Present only when the person has left or was removed from the tenant.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedRecord {
    pub kind: String,
    pub id: String,
    pub version: Option<i64>,
    pub key: Option<String>,
    pub path: Option<String>,
    pub short_link: Option<String>,
}

pub(super) type FeedKey = (i64, Uuid);
pub(super) const CHANGE_KINDS: [&str; 5] = [
    "goal_updates",
    "results",
    "answers",
    "knowledge",
    "people_and_live_views",
];

#[derive(Deserialize, Serialize)]
struct FeedCursor {
    at: i64,
    total: usize,
}

pub(super) struct FeedPageRequest {
    pub limit: usize,
    pub boundary: Option<FeedKey>,
    pub total: Option<usize>,
    binding: CursorBinding,
}

impl FeedPageRequest {
    pub fn cursor(&self, (ms, id): FeedKey) -> String {
        encode_keyset(&self.binding, SortKey::Integer(ms), id)
    }

    pub fn feed_cursor(&self, (ms, id): FeedKey, total: usize) -> Result<String, FeedError> {
        let position =
            serde_json::to_string(&FeedCursor { at: ms, total }).map_err(anyhow::Error::from)?;
        Ok(encode_keyset(&self.binding, SortKey::Text(position), id))
    }
}

pub(super) fn wire_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl FeedFilters {
    pub(super) fn validate(&self, filter_ids: usize) -> Result<(), FeedError> {
        if self.goal.is_some() && self.space.is_none() {
            return Err(FeedError::Invalid(
                "goal",
                message!(messages, "core-validation-failed-feed-goal"),
            ));
        }
        if self
            .cards
            .as_ref()
            .is_some_and(|ids| ids.len() > filter_ids)
        {
            return Err(FeedError::Invalid(
                "cards",
                message!(
                    messages,
                    "core-validation-failed-feed-cards",
                    max = MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
                ),
            ));
        }
        if self
            .kinds
            .iter()
            .any(|kind| !CHANGE_KINDS.contains(&kind.as_str()))
        {
            return Err(FeedError::Invalid(
                "kind",
                message!(messages, "core-validation-failed-feed-kind"),
            ));
        }
        Ok(())
    }
}

impl FeedPosition {
    pub(super) fn validate_limit(
        &self,
        (default, largest): (u16, u16),
    ) -> Result<usize, FeedError> {
        let limit = self.limit.unwrap_or(default.into());
        if !(1..=largest.into()).contains(&limit) {
            let largest = MessageValue::Count(largest.into());
            return Err(FeedError::Invalid(
                "limit",
                message!(
                    messages,
                    "core-validation-failed-feed-limit",
                    largest = largest
                ),
            ));
        }
        Ok(limit)
    }

    pub(super) fn page(
        &self,
        caller: &Caller,
        name: &str,
        filters: &impl Serialize,
        bounds: (u16, u16),
    ) -> Result<FeedPageRequest, FeedError> {
        let limit = self.validate_limit(bounds)?;
        let scope =
            serde_json::to_string(&(&caller.tenant_id, filters)).map_err(anyhow::Error::from)?;
        let binding = cursor_binding(format!("{name}:{}", sha256_hex(&scope)), 1, caller);
        let (boundary, total) = self.boundary(&binding)?;
        Ok(FeedPageRequest {
            limit,
            boundary,
            total,
            binding,
        })
    }

    fn boundary(
        &self,
        binding: &CursorBinding,
    ) -> Result<(Option<FeedKey>, Option<usize>), FeedError> {
        if self.before.is_none() && self.before_card.is_some() {
            return Err(FeedError::Invalid(
                "before_card",
                message!(messages, "core-validation-failed-feed-before-card"),
            ));
        }
        let invalid = FeedError::Invalid(
            "cursor",
            message!(messages, "core-validation-failed-feed-cursor-selection"),
        );
        if self.cursor.is_some() && self.before.is_some() {
            return Err(FeedError::Invalid(
                "before",
                message!(messages, "core-validation-failed-feed-before-or-cursor"),
            ));
        }
        if let Some(position) = decode_keyset(binding, self.cursor.as_deref(), invalid)? {
            return match position.sort_key {
                SortKey::Integer(ms) => Ok((Some((ms, position.id)), None)),
                SortKey::Text(value) => {
                    let cursor = serde_json::from_str::<FeedCursor>(&value).map_err(|_| {
                        FeedError::Invalid(
                            "cursor",
                            message!(messages, "core-validation-failed-feed-cursor"),
                        )
                    })?;
                    Ok((Some((cursor.at, position.id)), Some(cursor.total)))
                }
                _ => Err(FeedError::Invalid(
                    "cursor",
                    message!(messages, "core-validation-failed-feed-cursor"),
                )),
            };
        }
        if self
            .before
            .is_some_and(|at| !at.timestamp_subsec_nanos().is_multiple_of(1_000_000))
        {
            return Err(FeedError::Invalid(
                "before",
                message!(messages, "core-validation-failed-feed-before-precision"),
            ));
        }
        Ok((
            self.before.map(|time| {
                (
                    time.timestamp_millis(),
                    self.before_card.unwrap_or(Uuid::nil()),
                )
            }),
            None,
        ))
    }
}

/// Reads Feed cards in one tenant using the caller's current space and record access.
pub async fn list_feed(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    filters: FeedFilters,
    position: FeedPosition,
) -> Result<FeedPage, FeedError> {
    filters.validate(state.settings().core.filter_ids)?;
    let pages = state.settings().core.pages;
    let bounds = (pages.list, pages.largest);
    position.validate_limit(bounds)?;
    state
        .run_server_read(async |handle| {
            let (mut access, namespace) = feed_access(
                handle,
                state,
                caller,
                namespace,
                (filters.space.as_deref(), LIST_FEED),
            )
            .await?;
            access.shared_channel = is_shared_channel(state, handle.transaction(), caller).await?;
            let mut spaces = access.spaces(&filters, LIST_FEED, None).await?;
            if !caller.is_agent()
                && !filters.include_muted
                && let Some(mutes) =
                    ActiveMutes::load(handle.transaction(), caller, access.tenant, true)
                        .await?
                        .map(Arc::new)
            {
                for space in &mut spaces {
                    space.mutes = Some(mutes.clone());
                }
            }
            let resolved_space = filters.space.as_ref().and_then(|_| spaces.first());
            let space = resolved_space.map(|space| space.identity.clone());
            // Bind cursors to resolved IDs and effective audience, never mutable slugs or keys.
            let (list, bound) = cursor_scope(&filters, resolved_space, access.shared_channel);
            let page = position.page(caller, list, &bound, bounds)?;
            let mut selection = Selection::read(&access, &spaces, &filters, &page).await?;
            let Hydrated { items, words } =
                hydrate(&access, &mut selection, &spaces, &filters, page.limit).await?;
            let namespace = words.namespace(namespace, [tenant_scope(access.tenant)]);
            let space = space.map(|space| {
                let id = space.id;
                words.identity(space, [tenant_scope(access.tenant), space_scope(id)])
            });
            let total = page.total.unwrap_or(selection.total);
            let next = selection.next();
            finish_page(
                (namespace, space),
                items,
                (total, access.shared_channel),
                next,
                &page,
            )
        })
        .await
}

async fn is_shared_channel(
    state: &LibraryState,
    tx: &sea_orm::DatabaseTransaction,
    caller: &Caller,
) -> Result<bool, FeedError> {
    if !caller.is_agent() {
        return Ok(false);
    }
    let audience = state
        .request_audience(tx, caller)
        .await
        .map_err(audience_error)?;
    Ok(audience == RequestAudience::SharedChannel)
}

fn cursor_scope(
    filters: &FeedFilters,
    space: Option<&FeedSpace>,
    shared_channel: bool,
) -> (&'static str, FeedFilters) {
    let mut bound = filters.clone();
    if let Some(resolved) = space {
        bound.space = Some(resolved.identity.id.to_string());
        if let Some(goal) = resolved.goal {
            bound.goal = Some(goal.to_string());
        }
    }
    let list = if shared_channel {
        "feed:shared"
    } else {
        "feed"
    };
    (list, bound)
}

/// Reports whether the caller's person has active non-archived spaces the agent hasn't joined.
pub async fn has_other_spaces(state: &LibraryState, caller: &Caller) -> Result<bool, FeedError> {
    if !caller.is_agent() {
        return Ok(false);
    }
    state
        .run_server_read(async |handle| {
            let tenant = require_stored_id(&caller.tenant_id)?;
            let person = require_stored_id(caller.person_id())?;
            let agent = require_stored_id(caller.agent()?)?;
            let mut person_spaces = reader_active_spaces(person);
            person_spaces
                .and_where(member::Column::TenantId.eq(tenant))
                .and_where(
                    member::Column::SpaceId
                        .not_in_subquery(agent_active_spaces(tenant, person, agent)),
                );
            let exists = space::Entity::find()
                .select_only()
                .expr(Expr::val(1))
                .filter(space::Column::TenantId.eq(tenant))
                .filter(space::Column::State.eq("active"))
                .filter(addressable_space((space::Entity, space::Column::Id)))
                .filter(space::Column::Id.in_subquery(person_spaces))
                .limit(1)
                .into_tuple::<i32>()
                .one(handle.transaction())
                .await?
                .is_some();
            Ok(exists)
        })
        .await
}

fn audience_error(error: anyhow::Error) -> FeedError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => error.into(),
    }
}

pub(super) async fn check_people_filters(
    tx: &sea_orm::DatabaseTransaction,
    tenant: Uuid,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
) -> Result<(), FeedError> {
    if let Some(person) = filters.person
        && space_person::Entity::find_by_id(person)
            .filter(space_person::Column::TenantId.eq(tenant))
            .one(tx)
            .await?
            .is_none()
    {
        return Err(FeedError::NotFound);
    }
    if let Some(agent) = filters.agent {
        if spaces.is_empty() {
            return Err(FeedError::NotFound);
        }
        let exists = member::Entity::find()
            .filter(member::Column::TenantId.eq(tenant))
            .filter(member::Column::AgentId.eq(agent))
            .filter(space_in(member::Column::SpaceId, spaces))
            .one(tx)
            .await?
            .is_some();
        if !exists {
            return Err(FeedError::NotFound);
        }
    }
    Ok(())
}

fn finish_page(
    (namespace, space): (NamespaceIdentity, Option<FeedIdentity>),
    items: Vec<(FeedKey, FeedCard)>,
    (total, shared_channel): (usize, bool),
    next: Option<FeedKey>,
    page: &FeedPageRequest,
) -> Result<FeedPage, FeedError> {
    let next = if let Some((&((ms, id), _), (next_ms, _))) = items.last().zip(next) {
        let second = ms.div_euclid(1000) * 1000;
        let timestamp = if second > next_ms { second } else { ms };
        let at = DateTime::from_timestamp_millis(timestamp)
            .ok_or_else(|| anyhow::anyhow!("Feed position is outside the timestamp range"))?
            .to_rfc3339_opts(
                if second > next_ms {
                    SecondsFormat::Secs
                } else {
                    SecondsFormat::Millis
                },
                true,
            );
        let before = FeedBefore {
            at,
            card: (ms == next_ms).then_some(id),
        };
        Some((page.feed_cursor((ms, id), total)?, before))
    } else {
        None
    };
    let (next_cursor, next_before) = next.map_or((None, None), |(cursor, before)| {
        (Some(cursor), Some(before))
    });
    Ok(FeedPage {
        namespace,
        space,
        items: items.into_iter().map(|(_, item)| item).collect(),
        total,
        next_cursor,
        next_before,
        shared_channel,
    })
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    #[test]
    fn cursor_scope_normalizes_space_and_goal_ids() {
        let space_id = Uuid::now_v7();
        let goal_id = Uuid::now_v7();
        let space = FeedSpace {
            identity: FeedIdentity {
                id: space_id,
                slug: "alpha".into(),
                name: "Alpha".into(),
            },
            token: "tok".into(),
            members: true,
            history: true,
            requests: true,
            joined_at: None,
            goal: Some(goal_id),
            mutes: None,
        };
        let by_key = FeedFilters {
            space: Some("alpha".into()),
            goal: Some("G-1".into()),
            ..Default::default()
        };
        let by_id = FeedFilters {
            space: Some(space_id.to_string()),
            goal: Some(goal_id.to_string()),
            ..Default::default()
        };
        let (list_key, bound_key) = cursor_scope(&by_key, Some(&space), false);
        let (list_id, bound_id) = cursor_scope(&by_id, Some(&space), false);
        assert_eq!(list_key, list_id);
        assert_eq!(bound_key.space, bound_id.space);
        assert_eq!(bound_key.goal, bound_id.goal);
        assert_eq!(
            bound_key.goal.as_deref(),
            Some(goal_id.to_string()).as_deref()
        );
    }
}
