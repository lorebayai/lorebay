use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::Result;
use jiff::tz::TimeZone;
use lorebay_core::{InboxRecordFact, InboxScope};
use lorebay_http::ApiTime;
use serde::Serialize;
use serde_json::Value;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::repository::notification::StoredUpdate;
use crate::{
    Fields, NotificationsState, RenderContext, RenderedText, UpdateKind, with_moment_facts,
};

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxActionResponse {
    pub(crate) label: String,
    pub(crate) url: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxListItemResponse {
    pub(crate) account: bool,
    #[schema(required = true)]
    pub(crate) agent: Option<InboxNamedResponse>,
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) occurred_at: ApiTime,
    #[schema(required = true)]
    pub(crate) org: Option<InboxNamedResponse>,
    pub(crate) position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) read: Option<bool>,
    #[schema(required = true)]
    pub(crate) record_key: Option<String>,
    #[schema(required = true)]
    pub(crate) short_link: Option<String>,
    #[schema(required = true)]
    pub(crate) space: Option<InboxSpaceResponse>,
    pub(crate) text: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxNamedResponse {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxPageResponse {
    pub(crate) items: Vec<InboxListItemResponse>,
    pub(crate) namespace: InboxSpaceResponse,
    #[schema(required = true)]
    pub(crate) next_cursor: Option<String>,
    pub(crate) total: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxRecordResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<String>,
    pub(crate) key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) read_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxSpaceResponse {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) slug: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct InboxUpdateResponse {
    pub(crate) account: bool,
    #[schema(required = true)]
    pub(crate) action: Option<InboxActionResponse>,
    #[schema(required = true)]
    pub(crate) agent: Option<InboxNamedResponse>,
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    #[schema(required = true)]
    pub(crate) not_me: Option<Value>,
    #[schema(required = true)]
    pub(crate) not_me_command: Option<String>,
    pub(crate) occurred_at: ApiTime,
    #[schema(required = true)]
    pub(crate) org: Option<InboxNamedResponse>,
    #[schema(required = true)]
    pub(crate) record_key: Option<String>,
    pub(crate) records: Vec<InboxRecordResponse>,
    #[schema(required = true)]
    pub(crate) short_link: Option<String>,
    #[schema(required = true)]
    pub(crate) space: Option<InboxSpaceResponse>,
    pub(crate) text: String,
}

pub(crate) async fn render_context_for(
    state: &NotificationsState,
    scope: &InboxScope,
    account_id: Uuid,
) -> Result<RenderContext> {
    let zones = state.directory.time_zones(&[account_id]).await?;
    let zone = zones
        .get(&account_id)
        .and_then(|n| TimeZone::get(n).ok())
        .unwrap_or(TimeZone::UTC);
    let released = state.released.clone();
    Ok(RenderContext::builder()
        .zone(zone)
        .web_base(state.web_base.clone())
        .released(Arc::new(move |s| released.contains(s)))
        .offers_email(false)
        .slugs(BTreeMap::from([(
            scope.tenant_id,
            scope.tenant_slug.clone(),
        )]))
        .build())
}

pub(crate) fn render_text(
    (state, base): (&NotificationsState, &RenderContext),
    update: &StoredUpdate,
    fields: &Fields,
    current: BTreeMap<Uuid, String>,
    kept: &HashMap<Uuid, BTreeMap<Uuid, String>>,
) -> Option<(BTreeMap<Uuid, String>, RenderedText)> {
    let row = &update.row;
    let names = with_moment_facts(&row.type_key, current, kept.get(&row.event_id));
    let ctx = RenderContext {
        names: names.clone(),
        ..base.clone()
    };
    Some((names, state.registry.render(&row.type_key, fields, &ctx)?))
}

pub(crate) fn build_list_item(
    (update, scope): (&StoredUpdate, &InboxScope),
    (fields, kind): (&Fields, &UpdateKind),
    (names, rendered): (&BTreeMap<Uuid, String>, &RenderedText),
    (position, include_read): (String, bool),
) -> InboxListItemResponse {
    let (account, org, space, agent) = actors(update, scope, names);
    let row = &update.row;
    InboxListItemResponse {
        account,
        agent,
        id: row.code.clone(),
        kind: kind.key().to_owned(),
        label: kind.label().to_owned(),
        occurred_at: ApiTime(row.occurred_at.to_utc()),
        org,
        position,
        read: include_read.then_some(update.read),
        record_key: record_key(fields),
        short_link: None,
        space,
        text: rendered.lines.join("\n"),
    }
}

pub(crate) fn build_update_detail(
    (update, scope): (&StoredUpdate, &InboxScope),
    (fields, kind): (&Fields, &UpdateKind),
    (names, rendered): (&BTreeMap<Uuid, String>, &RenderedText),
    (records, web_base): (Vec<InboxRecordResponse>, Option<&Url>),
) -> InboxUpdateResponse {
    let action = rendered
        .action
        .as_ref()
        .and_then(|a| a.link.as_ref())
        .filter(|l| is_local_action(&l.url, web_base))
        .map(|l| InboxActionResponse {
            label: l.label.clone(),
            url: l.url.to_string(),
        });
    let (account, org, space, agent) = actors(update, scope, names);
    let row = &update.row;
    InboxUpdateResponse {
        account,
        action,
        agent,
        id: row.code.clone(),
        kind: kind.key().to_owned(),
        label: kind.label().to_owned(),
        not_me: None,
        not_me_command: None,
        occurred_at: ApiTime(row.occurred_at.to_utc()),
        org,
        record_key: record_key(fields),
        records,
        short_link: None,
        space,
        text: rendered.lines.join("\n"),
    }
}

pub(crate) fn record_key(fields: &Fields) -> Option<String> {
    ["entry_key", "task_key", "request_key", "record_key"]
        .into_iter()
        .find_map(|k| fields.text(k))
        .map(ToOwned::to_owned)
}

pub(crate) fn record_response(fact: InboxRecordFact) -> InboxRecordResponse {
    InboxRecordResponse {
        id: fact.id,
        key: fact.key,
        kind: fact.kind,
        read_command: None,
        short_link: None,
        state: fact.state,
        title: fact.title,
    }
}

type Actors = (
    bool,
    Option<InboxNamedResponse>,
    Option<InboxSpaceResponse>,
    Option<InboxNamedResponse>,
);

fn actors(update: &StoredUpdate, scope: &InboxScope, names: &BTreeMap<Uuid, String>) -> Actors {
    let row = &update.row;
    let account = row.tenant_id.is_none();
    let org = (!account).then(|| InboxNamedResponse {
        id: scope.tenant_id.to_string(),
        name: scope.tenant_name.clone(),
    });
    let space = row
        .space_id
        .and_then(|id| scope.spaces.get(&id))
        .map(|s| InboxSpaceResponse {
            id: s.id.to_string(),
            name: s.name.clone(),
            slug: s.slug.clone(),
        });
    let agent = row.agent_id.and_then(|id| {
        names.get(&id).map(|n| InboxNamedResponse {
            id: id.to_string(),
            name: n.clone(),
        })
    });
    (account, org, space, agent)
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
