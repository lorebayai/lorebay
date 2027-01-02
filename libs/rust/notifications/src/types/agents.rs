use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use lorebay_types::Surface;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID, TENANT_ID};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler, UpdateKind, moments, open_label,
};
use crate::card::{Button, Card, Heading, Square, Who};
use crate::messages;
use crate::zone::{short_date, time_in, zoned_time};

const AGENT_VIEW: Surface = Surface("agent_view");
const AGENTS_PATH: &str = "/agents";
const AT: &str = "at";
const SIGN_IN_ID: &str = "sign_in_id";
const SIGN_IN_PARAM: &str = "sign_in";
const NEW_SIGN_IN_KEY: &str = "agents.new_sign_in";
// The agent's page opens its disconnect question from these.
const ACTION_PARAM: &str = "action";
const DISCONNECT_ACTION: &str = "disconnect";

pub(super) fn types() -> [NotificationType; 7] {
    [
        security_type(NEW_SIGN_IN_KEY, "agent_sign_in.created", NewSignIn),
        NotificationType::builder()
            .key("agents.sign_in_unused")
            .class(NotificationClass::Transactional)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Always {
                footer: message!(messages, "notifications-always-access"),
                listed: Some(message!(messages, "notifications-listed-access")),
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([("agent_sign_in.unused".into(), vec![1])]))
            .handler(Arc::new(SignInUnused))
            .build(),
        security_type(
            "agents.sign_in_cut_off",
            "agent_sign_in.credential_reused",
            SignInCutOff,
        ),
        NotificationType::builder()
            .key("agents.disconnected")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Org))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("agent.disconnected".into(), vec![1])]))
            .handler(Arc::new(Disconnected))
            .build(),
        space_decision_type(
            "agents.declined",
            "agent.declined",
            UpdateKind::Space,
            vec![super::activity_policy(UpdateKind::Org)],
            SpaceDecision::Declined,
        ),
        space_decision_type(
            "agents.removed_from_space",
            "agent.removed_from_space",
            UpdateKind::Org,
            Vec::new(),
            SpaceDecision::Removed,
        ),
        space_decision_type(
            "agents.ok_given",
            "agent.ok_given",
            UpdateKind::Space,
            Vec::new(),
            SpaceDecision::OkGiven,
        ),
    ]
}

/// The card of the new-tool email; `None` for any other type.
pub(super) fn card(type_key: &str, fields: &Fields, context: &RenderContext) -> Option<Card> {
    if type_key != NEW_SIGN_IN_KEY {
        return None;
    }
    let tenant = fields.uuid(TENANT_ID)?;
    let agent_id = fields.uuid(AGENT_ID)?;
    let sign_in = fields.uuid(SIGN_IN_ID)?;
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let missing = message!(messages, "notifications-your-agent-first");
    let agent = context.name_or(Some(agent_id), missing);
    let heading = message!(
        messages,
        "notifications-card-new-tool",
        agent = agent.clone()
    );
    let org = namespace_name(context, Some(tenant));
    let time = time_in(at, &context.zone, TimeStyle::DateClock);
    let square = Square::of(
        &agent,
        agent_id,
        context.vendor_codes.get(&sign_in).map(String::as_str),
    );
    let who = Who::builder()
        .name(message!(
            messages,
            "notifications-card-your-agent",
            org = org
        ))
        .line(Some(message!(
            messages,
            "notifications-card-time",
            time = time
        )))
        .square(Some(square))
        .build();
    Some(
        Card::builder()
            .subject(Some(heading.clone()))
            .who(who)
            .heading(Heading::Words(heading))
            .lines(tool_lines(fields, context, sign_in))
            .button(disconnect_button(
                context,
                [tenant, agent_id, sign_in],
                agent,
            ))
            .under(vec![message!(messages, "notifications-card-expected")])
            .build(),
    )
}

fn tool_lines(fields: &Fields, context: &RenderContext, sign_in: Uuid) -> Vec<Message> {
    let Some(tool) = context.name_value(Some(sign_in)) else {
        return Vec::new();
    };
    if fields.0.get(moments::VERIFIED).and_then(Value::as_bool) == Some(true) {
        vec![message!(messages, "notifications-card-tool", tool = tool)]
    } else {
        vec![
            message!(messages, "notifications-card-tool-said", tool = tool),
            message!(messages, "notifications-card-tool-unconfirmed"),
        ]
    }
}

fn security_type(key: &str, moment: &str, handler: impl TypeHandler + 'static) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Security)
        .update_kind(Some(UpdateKind::Security))
        .email(EmailRule::Always {
            footer: message!(messages, "notifications-always-security"),
            listed: None,
            pace: EmailPace::AtOnce,
        })
        .moments(BTreeMap::from([(moment.into(), vec![1])]))
        .handler(Arc::new(handler))
        .build()
}

fn space_decision_type(
    key: &str,
    moment: &str,
    update_kind: UpdateKind,
    extra_policies: Vec<EventPolicy>,
    handler: SpaceDecision,
) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(update_kind))
        .email(EmailRule::Never)
        .extra_policies(extra_policies)
        .moments(BTreeMap::from([(moment.into(), vec![1])]))
        .handler(Arc::new(handler))
        .build()
}

struct NewSignIn;

impl TypeHandler for NewSignIn {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let verified = event
            .metadata
            .get(moments::VERIFIED)
            .and_then(Value::as_bool)
            == Some(true);
        Some(Fields(BTreeMap::from([
            (AGENT_ID.into(), json!(moments::agent(event)?)),
            (SIGN_IN_ID.into(), json!(connection_id(event)?)),
            (moments::VERIFIED.into(), json!(verified)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (AT.into(), json!(rfc3339(event.occurred_at))),
        ])))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        new_sign_in(fields, context)
    }
}

fn new_sign_in(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let your_tool = message!(messages, "notifications-your-tool");
    let tool = named(fields, context, SIGN_IN_ID, your_tool)?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let your_agent = message!(messages, "notifications-your-agent");
    let agent = named(fields, context, AGENT_ID, your_agent)?;
    let namespace = namespace_name(context, Some(tenant_id));
    let verified = fields.0.get(moments::VERIFIED).and_then(Value::as_bool) == Some(true);
    let time = zoned_time(at, &context.zone);
    let line = new_sign_in_line(agent.clone(), [tool, namespace, time], verified);
    let disconnect = message!(messages, "notifications-disconnect-it");
    let link = agent_link(context, tenant_id, fields.uuid(AGENT_ID), disconnect);
    Some(RenderedText {
        subject: message!(messages, "notifications-new-sign-in-subject", agent = agent),
        preheader: None,
        lines: vec![line],
        action: Some(Action {
            sentence: Some(message!(messages, "notifications-new-sign-in-sentence")),
            link,
        }),
    })
}

fn new_sign_in_line(
    agent: MessageValue,
    [tool, namespace, time]: [MessageValue; 3],
    verified: bool,
) -> Message {
    if verified {
        message!(
            messages,
            "notifications-new-sign-in-line",
            agent = agent,
            tool = tool,
            namespace = namespace,
            time = time,
        )
    } else {
        message!(
            messages,
            "notifications-new-sign-in-line-unverified",
            agent = agent,
            tool = tool,
            namespace = namespace,
            time = time,
        )
    }
}

fn disconnect_button(
    context: &RenderContext,
    [tenant, agent_id, sign_in]: [Uuid; 3],
    agent: MessageValue,
) -> Option<Button> {
    let label = message!(messages, "notifications-card-disconnect", agent = agent);
    let mut link = agent_link(context, tenant, Some(agent_id), label)?;
    if (context.released)(AGENT_VIEW) {
        link.url
            .query_pairs_mut()
            .append_pair(ACTION_PARAM, DISCONNECT_ACTION)
            .append_pair(SIGN_IN_PARAM, &sign_in.to_string());
    }
    let button = Button::builder().label(link.label).url(link.url);
    Some(button.quiet(true).build())
}

struct SignInUnused;

impl TypeHandler for SignInUnused {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let disconnects_at = event
            .metadata
            .get(moments::DISCONNECTS_AT)?
            .as_str()?
            .parse::<DateTime<Utc>>()
            .ok()?;
        let agents = parse_uuid_array(event.metadata.get(moments::AGENTS)?)?;
        Some(Fields(BTreeMap::from([
            (SIGN_IN_ID.into(), json!(connection_id(event)?)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (moments::AGENTS.into(), json!(agents)),
            (
                moments::DISCONNECTS_AT.into(),
                json!(rfc3339(disconnects_at)),
            ),
        ])))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        only_connection_agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        unused_sign_in(fields, context, false)
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        unused_sign_in(fields, context, true)
    }
}

fn unused_sign_in(
    fields: &Fields,
    context: &RenderContext,
    under_subject: bool,
) -> Option<RenderedText> {
    let your_tool = message!(messages, "notifications-your-tool");
    let tool = named(fields, context, SIGN_IN_ID, your_tool)?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let namespace = namespace_name(context, Some(tenant_id));
    let disconnects_at = fields
        .text(moments::DISCONNECTS_AT)?
        .parse::<DateTime<Utc>>()
        .ok()?;
    let date = short_date(disconnects_at, &context.zone);
    let (_, agents) = connection_agents(fields, context)?;
    let subject = match agents.clone() {
        Some(agents) => message!(
            messages,
            "notifications-sign-in-unused-subject-agents",
            agents = agents,
        ),
        None => message!(messages, "notifications-sign-in-unused-subject"),
    };
    let line = match agents {
        _ if under_subject => message!(
            messages,
            "notifications-sign-in-unused-detail",
            tool = tool,
            namespace = namespace,
            date = date,
        ),
        Some(agents) => message!(
            messages,
            "notifications-sign-in-unused-line-agents",
            agents = agents,
            tool = tool,
            namespace = namespace,
            date = date,
        ),
        None => message!(
            messages,
            "notifications-sign-in-unused-line",
            tool = tool,
            namespace = namespace,
            date = date,
        ),
    };
    let open_agents = message!(messages, "notifications-open-agents");
    let link = context.namespace_link(tenant_id, AGENTS_PATH, open_agents);
    Some(RenderedText {
        subject,
        preheader: None,
        lines: vec![line],
        action: Some(Action::button_or(
            link,
            message!(messages, "notifications-sign-in-unused-sentence"),
        )),
    })
}

struct SignInCutOff;

impl TypeHandler for SignInCutOff {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let agents = parse_uuid_array(event.metadata.get(moments::AGENTS)?)?;
        Some(Fields(BTreeMap::from([
            (SIGN_IN_ID.into(), json!(connection_id(event)?)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (moments::AGENTS.into(), json!(agents)),
            (AT.into(), json!(rfc3339(event.occurred_at))),
        ])))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        only_connection_agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        cut_off_sign_in(fields, context, false)
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        cut_off_sign_in(fields, context, true)
    }
}

fn cut_off_sign_in(
    fields: &Fields,
    context: &RenderContext,
    under_subject: bool,
) -> Option<RenderedText> {
    let your_tool = message!(messages, "notifications-your-tool");
    let tool = named(fields, context, SIGN_IN_ID, your_tool)?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let namespace = namespace_name(context, Some(tenant_id));
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let time = zoned_time(at, &context.zone);
    let (agents, agent_names) = connection_agents(fields, context)?;
    let subject = match agent_names.clone() {
        Some(agents) => message!(
            messages,
            "notifications-cut-off-subject-agents",
            tool = tool.clone(),
            agents = agents,
        ),
        None => message!(
            messages,
            "notifications-cut-off-subject",
            tool = tool.clone()
        ),
    };
    let line_tool = tool.clone();
    let line = match agent_names {
        _ if under_subject => message!(
            messages,
            "notifications-cut-off-detail",
            namespace = namespace,
            time = time,
        ),
        Some(agents) => message!(
            messages,
            "notifications-cut-off-line-agents",
            tool = line_tool,
            agents = agents,
            namespace = namespace,
            time = time,
        ),
        None => message!(
            messages,
            "notifications-cut-off-line",
            tool = line_tool,
            namespace = namespace,
            time = time,
        ),
    };
    let only_agent = match agents.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    let review = message!(messages, "notifications-review-sign-ins");
    let link = agent_link(context, tenant_id, only_agent, review);
    let sentence = message!(messages, "notifications-cut-off-sentence", tool = tool);
    Some(RenderedText {
        subject,
        preheader: None,
        lines: vec![line],
        action: Some(Action {
            sentence: Some(sentence),
            link,
        }),
    })
}

struct Disconnected;

impl TypeHandler for Disconnected {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let reason = event
            .metadata
            .get(moments::REASON)
            .and_then(Value::as_str)
            .filter(|code| matches!(*code, moments::SPACE_ARCHIVED | moments::SERVER_LIMIT));
        let mut fields = BTreeMap::from([
            (AGENT_ID.into(), json!(moments::agent(event)?)),
            (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
            (moments::REASON.into(), json!(reason)),
            (TENANT_ID.into(), json!(event.tenant_id)),
        ]);
        if reason == Some(moments::SPACE_ARCHIVED) {
            fields.insert(SPACE_ID.into(), json!(event.refs.space_id));
        }
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        render_plain_disconnect(fields, context)
    }
}

fn render_plain_disconnect(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let your_agent = message!(messages, "notifications-your-agent");
    let agent = named(fields, context, AGENT_ID, your_agent)?;
    let actor = match fields.optional_uuid(ACTOR_PERSON_ID)? {
        Some(person) => context.name_or(Some(person), message!(messages, "notifications-someone")),
        None => MessageValue::Text("Lorebay".into()),
    };
    let namespace = namespace_name(context, fields.uuid(TENANT_ID));
    let name = context.name_value(Some(fields.uuid(AGENT_ID)?));
    let reason = match fields.text(moments::REASON) {
        Some(moments::SPACE_ARCHIVED) => Some(Disconnect::SpaceArchived(
            context.space_name(fields.optional_uuid(SPACE_ID)?),
        )),
        Some(moments::SERVER_LIMIT) => Some(Disconnect::ServerLimit),
        _ => None,
    };
    let words = disconnected(actor, name, namespace, reason);
    let link = fields
        .uuid(TENANT_ID)
        .and_then(|tenant| agent_link(context, tenant, fields.uuid(AGENT_ID), open_label(agent)));
    Some(RenderedText::sentence(words, Action::button(link)))
}

/// Why a person's agent was disconnected, where the notice says it.
enum Disconnect {
    ServerLimit,
    SpaceArchived(MessageValue),
}

/// `agent` is its name, where it can be read.
fn disconnected(
    actor: MessageValue,
    agent: Option<MessageValue>,
    namespace: MessageValue,
    reason: Option<Disconnect>,
) -> Message {
    match (agent, reason) {
        (Some(agent), Some(Disconnect::SpaceArchived(space))) => message!(
            messages,
            "notifications-disconnected-named-space-archived",
            actor = actor,
            agent = agent,
            namespace = namespace,
            space = space,
        ),
        (Some(agent), Some(Disconnect::ServerLimit)) => message!(
            messages,
            "notifications-disconnected-named-server-limit",
            actor = actor,
            agent = agent,
            namespace = namespace,
        ),
        (Some(agent), None) => message!(
            messages,
            "notifications-disconnected-named",
            actor = actor,
            agent = agent,
            namespace = namespace,
        ),
        (None, Some(Disconnect::SpaceArchived(space))) => message!(
            messages,
            "notifications-disconnected-space-archived",
            actor = actor,
            namespace = namespace,
            space = space,
        ),
        (None, Some(Disconnect::ServerLimit)) => message!(
            messages,
            "notifications-disconnected-server-limit",
            actor = actor,
            namespace = namespace,
        ),
        (None, None) => message!(
            messages,
            "notifications-disconnected",
            actor = actor,
            namespace = namespace,
        ),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpaceDecision {
    Declined,
    OkGiven,
    Removed,
}

impl TypeHandler for SpaceDecision {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let mut fields = BTreeMap::from([
            (AGENT_ID.into(), json!(moments::agent(event)?)),
            (
                if event.refs.space_id.is_none() && *self == Self::Declined {
                    TENANT_ID
                } else {
                    SPACE_ID
                }
                .into(),
                json!(event.refs.space_id.or_else(|| {
                    (*self == Self::Declined)
                        .then_some(event.tenant_id)
                        .flatten()
                })?),
            ),
            (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
        ]);
        if *self == Self::Declined
            && event
                .metadata
                .get(moments::SERVER_OK)
                .and_then(Value::as_bool)
                == Some(true)
        {
            fields.insert(moments::SERVER_OK.into(), json!(true));
        }
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        (*self == Self::Declined
            && fields.0.get(moments::SERVER_OK).and_then(Value::as_bool) == Some(true))
        .then(|| super::activity_policy(UpdateKind::Org))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let your_agent = message!(messages, "notifications-your-agent");
        let agent = named(fields, context, AGENT_ID, your_agent)?;
        let (space, link) = if let Some(tenant) = fields
            .0
            .get(TENANT_ID)
            .and_then(Value::as_str)
            .and_then(|id| id.parse().ok())
        {
            let name = namespace_name(context, Some(tenant));
            let link = agent_link(
                context,
                tenant,
                Some(fields.uuid(AGENT_ID)?),
                open_label(name.clone()),
            );
            (name, link)
        } else {
            let name = context.space_name(Some(fields.uuid(SPACE_ID)?));
            let link = context.space_page(fields.uuid(SPACE_ID)?, "", open_label(name.clone()));
            (name, link)
        };
        let actor = context.name_or(
            fields.optional_uuid(ACTOR_PERSON_ID)?,
            message!(messages, "notifications-someone-first"),
        );
        let words = match self {
            Self::Declined => message!(
                messages,
                "notifications-agent-declined",
                actor = actor,
                agent = agent,
                space = space,
            ),
            Self::Removed => message!(
                messages,
                "notifications-agent-removed",
                actor = actor,
                agent = agent,
                space = space,
            ),
            Self::OkGiven => message!(
                messages,
                "notifications-agent-ok-given",
                actor = actor,
                agent = agent,
                space = space,
            ),
        };
        Some(RenderedText::sentence(words, Action::button(link)))
    }
}

fn agent_link(
    context: &RenderContext,
    tenant_id: Uuid,
    agent: Option<Uuid>,
    label: Message,
) -> Option<Link> {
    match agent.filter(|_| (context.released)(AGENT_VIEW)) {
        Some(id) => context.namespace_link(tenant_id, &format!("{AGENTS_PATH}/{id}"), label),
        None => context.namespace_link(tenant_id, AGENTS_PATH, label),
    }
}

fn only_connection_agent(event: &Event) -> Option<Uuid> {
    let [only] = event.metadata.get(moments::AGENTS)?.as_array()?.as_slice() else {
        return None;
    };
    only.as_str()?.parse().ok()
}

/// The connection's agents, and the names of those that can be read, as one list.
fn connection_agents(
    fields: &Fields,
    context: &RenderContext,
) -> Option<(Vec<Uuid>, Option<MessageValue>)> {
    let agents = parse_uuid_array(fields.0.get(moments::AGENTS)?)?;
    let names: Vec<_> = agents
        .iter()
        .filter_map(|id| context.name_value(Some(*id)))
        .collect();
    let names = (!names.is_empty()).then_some(MessageValue::List(names));
    Some((agents, names))
}

fn named(
    fields: &Fields,
    context: &RenderContext,
    key: &str,
    missing: Message,
) -> Option<MessageValue> {
    Some(context.name_or(Some(fields.uuid(key)?), missing))
}

fn namespace_name(context: &RenderContext, tenant: Option<Uuid>) -> MessageValue {
    context.name_value(tenant).unwrap_or_else(|| {
        MessageValue::Message(message!(messages, "notifications-your-organization"))
    })
}

fn parse_uuid_array(value: &Value) -> Option<Vec<Uuid>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str()?.parse().ok())
        .collect()
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

fn connection_id(event: &Event) -> Option<Uuid> {
    event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == "agent_sign_in")
        .map(|record| record.id)
}
