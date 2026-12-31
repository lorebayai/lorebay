use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::Result;
use jiff::tz::TimeZone;
use lorebay_core::{InboxRecordFact, InboxRecords, InboxScope, NamespaceIdentity, ProposalFacts};
use lorebay_http::ApiTime;
use lorebay_messages::{Locale, Message, Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::email::action_url;
use crate::entity::notification;
use crate::repository::notification::StoredUpdate;
use crate::types::{
    ANSWER_NOT_SENT_KEY, SPACES_ARCHIVED, SPACES_FORMER_OWNER_RETURNED, open_label, task_activity,
};
use crate::{
    Channel, CommentNoticeFacts, DecisionFacts, Fields, GoalNoticeFacts, NotificationsState,
    RenderContext, RenderedText, UpdateKind, messages, with_moment_facts,
};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxActionResponse {
    pub(crate) label: String,
    pub(crate) url: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxAgentResponse {
    pub(crate) id: String,
    pub(crate) name: String,
    /// The agent's person; null once that person was erased.
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) sponsor: Option<InboxNamedResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxListItemResponse {
    pub(crate) account: bool,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) agent: Option<InboxAgentResponse>,
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    /// The holder's active Not me hold for this update's exact decision.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) not_me: Option<Value>,
    pub(crate) occurred_at: ApiTime,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) org: Option<InboxNamedResponse>,
    pub(crate) position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) read: Option<bool>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) record_id: Option<String>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) record_key: Option<String>,
    /// The title of the task the update is about; null when it is about none.
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) record_title: Option<String>,
    /// The short link of the record the update names first; null when it names none, the record is removed or erased, the reader can't open its space, or short links aren't released.
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) short_link: Option<String>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) space: Option<InboxSpaceResponse>,
    /// Who did what, for a task whose title the list can show separately.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) task_activity: Option<String>,
    pub(crate) text: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxNamedResponse {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxPageResponse {
    pub(crate) items: Vec<InboxListItemResponse>,
    pub(crate) namespace: NamespaceIdentity,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) next_cursor: Option<String>,
    pub(crate) total: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxRecordResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) id: Option<String>,
    pub(crate) key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) read_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub(crate) title: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxSpaceResponse {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) slug: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxUpdateResponse {
    pub(crate) account: bool,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) action: Option<InboxActionResponse>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) agent: Option<InboxAgentResponse>,
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) not_me: Option<Value>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) not_me_command: Option<String>,
    pub(crate) occurred_at: ApiTime,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) org: Option<InboxNamedResponse>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) record_id: Option<String>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) record_key: Option<String>,
    pub(crate) records: Vec<InboxRecordResponse>,
    /// The short link of the record the update names first; null when it names none, the record is removed or erased, the reader can't open its space, or short links aren't released.
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) short_link: Option<String>,
    #[schema(required = true)]
    #[builder(default = None)]
    pub(crate) space: Option<InboxSpaceResponse>,
    pub(crate) text: String,
}

pub(crate) struct RenderCandidate<'a> {
    pub(crate) agent_person: Option<String>,
    pub(crate) comment: Option<Box<CommentNoticeFacts>>,
    pub(crate) current: BTreeMap<Uuid, MessageValue>,
    pub(crate) decision: Option<Box<DecisionFacts>>,
    pub(crate) fields: &'a Fields,
    pub(crate) goal: Option<Box<GoalNoticeFacts>>,
    pub(crate) kept: &'a HashMap<Uuid, BTreeMap<Uuid, MessageValue>>,
    pub(crate) operator_reason: Option<String>,
    pub(crate) proposal: Option<ProposalFacts>,
    pub(crate) update: &'a StoredUpdate,
}

pub(crate) struct RenderedUpdate<'a> {
    pub(crate) agent_sponsor: Option<&'a (Uuid, String)>,
    pub(crate) context: &'a RenderContext,
    pub(crate) fields: &'a Fields,
    pub(crate) kind: &'a UpdateKind,
    pub(crate) record_id: Option<String>,
    pub(crate) record_title: Option<String>,
    pub(crate) short_link: Option<String>,
    pub(crate) rendered: &'a RenderedText,
    pub(crate) update: &'a StoredUpdate,
}

pub(crate) async fn render_context_for(
    state: &NotificationsState,
    account_id: Uuid,
) -> Result<RenderContext> {
    let zones = state.directory.time_zones(&[account_id]).await?;
    Ok(build_render_context(state, account_id, &zones))
}

pub(crate) async fn render_context_in(
    tx: &DatabaseTransaction,
    state: &NotificationsState,
    account_id: Uuid,
) -> Result<RenderContext> {
    let zones = state.directory.time_zones_in(tx, &[account_id]).await?;
    Ok(build_render_context(state, account_id, &zones))
}

fn build_render_context(
    state: &NotificationsState,
    account_id: Uuid,
    zones: &HashMap<Uuid, String>,
) -> RenderContext {
    let zone = zones
        .get(&account_id)
        .and_then(|n| TimeZone::get(n).ok())
        .unwrap_or(TimeZone::UTC);
    let released = state.released.clone();
    RenderContext::builder()
        .zone(zone)
        .web_base(state.web_base.clone())
        .released(Arc::new(move |s| released.contains(s)))
        .quote(state.emails.quote)
        .offers_email(
            state
                .notifier
                .capabilities()
                .channels
                .contains(&Channel::Email),
        )
        .build()
}

pub(crate) fn render_text(
    state: &NotificationsState,
    base: &RenderContext,
    candidate: RenderCandidate<'_>,
) -> Option<(RenderContext, RenderedText)> {
    let row = &candidate.update.row;
    let names = with_moment_facts(
        &row.type_key,
        candidate.current,
        candidate.kept.get(&row.event_id),
    );
    let ctx = RenderContext {
        names,
        recipient_person_id: row.person_id,
        comment: candidate.comment,
        decision: candidate.decision,
        goal: candidate.goal,
        proposal: candidate.proposal,
        agent_person: candidate.agent_person,
        operator_reason: candidate.operator_reason,
        ..base.clone()
    };
    let rendered = state
        .registry
        .render(&row.type_key, candidate.fields, &ctx)?;
    Some((ctx, rendered))
}

pub(crate) fn build_list_item(
    scope: &InboxScope,
    item: &RenderedUpdate<'_>,
    position: String,
    include_read: bool,
    locale: &Locale,
) -> InboxListItemResponse {
    let actor_info = actors(scope, item);
    let row = &item.update.row;
    let activity = item
        .record_title
        .as_ref()
        .and_then(|_| task_activity(&row.type_key, item.fields, item.context));
    let record_id = visible_record_id(row, item, actor_info.space.is_some());
    InboxListItemResponse {
        account: actor_info.account,
        agent: actor_info.agent,
        id: row.code.clone(),
        kind: item.kind.key().to_owned(),
        label: worded(&item.kind.label(), locale),
        not_me: None,
        occurred_at: ApiTime(row.occurred_at.to_utc()),
        org: actor_info.org,
        position,
        read: include_read.then_some(item.update.read),
        record_id,
        record_key: record_key(item.fields),
        record_title: item.record_title.clone(),
        short_link: item.short_link.clone().or_else(|| {
            (*item.kind == UpdateKind::Goal)
                .then(|| {
                    item.context
                        .goal
                        .as_ref()
                        .and_then(|goal| goal.short_link.clone())
                })
                .flatten()
        }),
        space: actor_info.space,
        task_activity: activity.as_ref().map(|note| worded(note, locale)),
        text: body(item.rendered, locale),
    }
}

pub(crate) fn build_update_detail(
    scope: &InboxScope,
    item: &RenderedUpdate<'_>,
    records: Vec<InboxRecordResponse>,
    web_base: Option<&Url>,
    locale: &Locale,
) -> InboxUpdateResponse {
    let actor_info = actors(scope, item);
    let row = &item.update.row;
    let action = detail_action(scope, item, actor_info.space.as_ref(), web_base, locale);
    let record_id = visible_record_id(row, item, actor_info.space.is_some());
    InboxUpdateResponse {
        account: actor_info.account,
        action,
        agent: actor_info.agent,
        id: row.code.clone(),
        kind: item.kind.key().to_owned(),
        label: worded(&item.kind.label(), locale),
        not_me: None,
        not_me_command: None,
        occurred_at: ApiTime(row.occurred_at.to_utc()),
        org: actor_info.org,
        record_id,
        record_key: record_key(item.fields),
        records,
        short_link: item.short_link.clone().or_else(|| {
            (*item.kind == UpdateKind::Goal)
                .then(|| {
                    item.context
                        .goal
                        .as_ref()
                        .and_then(|goal| goal.short_link.clone())
                })
                .flatten()
        }),
        space: actor_info.space,
        text: body(item.rendered, locale),
    }
}

fn detail_action(
    scope: &InboxScope,
    item: &RenderedUpdate<'_>,
    space: Option<&InboxSpaceResponse>,
    web_base: Option<&Url>,
    locale: &Locale,
) -> Option<InboxActionResponse> {
    let row = &item.update.row;
    if row.type_key == SPACES_ARCHIVED {
        let space = space?;
        let url = action_url(
            web_base?,
            &format!("{}/{}", scope.namespace.slug, space.slug),
        )?;
        return Some(InboxActionResponse {
            label: worded(&open_label(MessageValue::Text(space.name.clone())), locale),
            url: url.to_string(),
        });
    }
    if row.type_key == SPACES_FORMER_OWNER_RETURNED {
        let space = space?;
        let url = action_url(
            web_base?,
            &format!("{}/{}/members", scope.namespace.slug, space.slug),
        )?;
        return Some(InboxActionResponse {
            label: worded(&message!(messages, "notifications-open-members"), locale),
            url: url.to_string(),
        });
    }
    matches!(*item.kind, UpdateKind::Security | UpdateKind::Goal)
        .then_some(item.rendered.action.as_ref())
        .flatten()
        .and_then(|a| a.link.as_ref())
        .filter(|l| is_local_action(&l.url, web_base))
        .map(|l| InboxActionResponse {
            label: worded(&l.label, locale),
            url: l.url.to_string(),
        })
}

fn visible_record_id(
    row: &notification::Model,
    item: &RenderedUpdate<'_>,
    has_space: bool,
) -> Option<String> {
    (row.type_key != ANSWER_NOT_SENT_KEY || row.space_id.is_none() || has_space)
        .then(|| item.record_id.clone())
        .flatten()
}

fn body(rendered: &RenderedText, locale: &Locale) -> String {
    let lines: Vec<_> = rendered
        .lines
        .iter()
        .map(|line| worded(line, locale))
        .collect();
    lines.join("\n")
}

/// Empty only where the catalog can't word it even in English, which it logs.
fn worded(message: &Message, locale: &Locale) -> String {
    message.render_notice(locale).unwrap_or_default()
}

pub(crate) fn record_key(fields: &Fields) -> Option<String> {
    let keys = [
        "entry_key",
        "file_key",
        "task_key",
        "request_key",
        "record_key",
    ];
    keys.into_iter()
        .chain(["proposal_key", "goal_key"])
        .find_map(|k| fields.text(k))
        .map(ToOwned::to_owned)
}

/// The ID of the record an update names by key, unset once it's gone; a task's is its public ID.
pub(crate) fn record_id(
    fields: &Fields,
    stored: Option<Uuid>,
    comment: Option<&CommentNoticeFacts>,
    records: &InboxRecords,
) -> Option<String> {
    record_key(fields)?;
    // A comment names a record its update doesn't keep, as a proposal comment names its entry.
    if let Some(comment) = comment {
        return comment.records.first()?.id.clone();
    }
    let stored = stored?;
    match records.tasks.get(&stored) {
        Some(task) => Some(task.id.clone()),
        None => (fields.text("task_key").is_none() && !records.gone.contains(&stored))
            .then(|| stored.to_string()),
    }
}

pub(crate) fn record_response(fact: InboxRecordFact) -> InboxRecordResponse {
    InboxRecordResponse {
        id: fact.id,
        key: fact.key,
        kind: fact.kind,
        read_command: fact.read_command,
        short_link: fact.short_link,
        state: fact.state,
        title: fact.title,
    }
}

struct Actors {
    account: bool,
    agent: Option<InboxAgentResponse>,
    org: Option<InboxNamedResponse>,
    space: Option<InboxSpaceResponse>,
}

fn actors(scope: &InboxScope, item: &RenderedUpdate<'_>) -> Actors {
    let row = &item.update.row;
    let names = &item.context.names;
    let account = row.tenant_id.is_none();
    let org = if *item.kind == UpdateKind::Org {
        item.fields
            .uuid("tenant_id")
            .filter(|id| *id != scope.tenant_id)
            .and_then(|id| {
                names.get(&id).map(|name| InboxNamedResponse {
                    id: id.to_string(),
                    name: english(name),
                })
            })
    } else {
        None
    };
    let space = row
        .space_id
        .and_then(|id| scope.spaces.get(&id))
        .map(|s| InboxSpaceResponse {
            id: s.id.to_string(),
            name: s.name.clone(),
            slug: s.slug.clone(),
        });
    let agent = row.agent_id.and_then(|id| {
        names.get(&id).map(|name| InboxAgentResponse {
            id: id.to_string(),
            name: english(name),
            sponsor: item.agent_sponsor.map(|(id, name)| InboxNamedResponse {
                id: id.to_string(),
                name: name.clone(),
            }),
        })
    });
    Actors {
        account,
        agent,
        org,
        space,
    }
}

/// A name field of an answer, which stays English.
fn english(name: &MessageValue) -> String {
    name.render(&Locale::ENGLISH).unwrap_or_default()
}

fn is_local_action(url: &Url, web_base: Option<&Url>) -> bool {
    let Some(base) = web_base else { return false };
    if !url.username().is_empty() || url.password().is_some() || url.origin() != base.origin() {
        return false;
    }
    let prefix = base.path().trim_end_matches('/');
    prefix.is_empty()
        || url.path() == prefix
        || url
            .path()
            .strip_prefix(prefix)
            .is_some_and(|r| r.starts_with('/'))
}
