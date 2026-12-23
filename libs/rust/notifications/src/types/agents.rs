use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use lorebay_types::Surface;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID, TENANT_ID};
use super::spaces::{join_keys, key_list, value_keys};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler, UpdateKind, moments,
};
use crate::zone::{short_date, zoned_time};

const ACCESS_EMAIL_PHRASE: &str = "emails about changes to your access";
const AGENT_VIEW: Surface = Surface("agent_view");
const AGENTS_PATH: &str = "/agents";
const AT: &str = "at";
const RECEIPT: &str = "receipt";
const SIGN_IN_ID: &str = "sign_in_id";

pub(super) fn types() -> [NotificationType; 7] {
    [
        security_type("agents.new_sign_in", "agent_sign_in.created", NewSignIn),
        NotificationType::builder()
            .key("agents.sign_in_unused")
            .class(NotificationClass::Transactional)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Always {
                phrase: ACCESS_EMAIL_PHRASE.into(),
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
            .extra_policies(vec![receipt_policy()])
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

fn security_type(key: &str, moment: &str, handler: impl TypeHandler + 'static) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Security)
        .update_kind(Some(UpdateKind::Security))
        .email(EmailRule::Always {
            phrase: "security emails".into(),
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

fn receipt_policy() -> EventPolicy {
    EventPolicy::builder()
        .class(NotificationClass::Transactional)
        .update_kind(Some(UpdateKind::Org))
        .email(EmailRule::Always {
            phrase: ACCESS_EMAIL_PHRASE.into(),
            pace: EmailPace::AtOnce,
        })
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
        new_sign_in(fields, context, false)
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        new_sign_in(fields, context, true)
    }
}

fn new_sign_in(
    fields: &Fields,
    context: &RenderContext,
    under_subject: bool,
) -> Option<RenderedText> {
    let tool = named(fields, context, SIGN_IN_ID, "your tool")?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let agent = named(fields, context, AGENT_ID, "your agent")?;
    let namespace = context.name(Some(tenant_id)).unwrap_or("your namespace");
    let unverified = if fields.0.get(moments::VERIFIED).and_then(Value::as_bool) == Some(true) {
        ""
    } else {
        " unverified"
    };
    let time = zoned_time(at, &context.zone);
    let line = if under_subject {
        format!("{tool}{unverified} in {namespace} at {time}.")
    } else {
        format!("New sign-in for {agent}: {tool}{unverified} in {namespace} at {time}.")
    };
    let link = agent_link(context, tenant_id, fields.uuid(AGENT_ID), "Disconnect it");
    Some(RenderedText {
        subject: format!("New sign-in for {agent}"),
        preheader: None,
        lines: vec![line],
        action: Some(Action {
            sentence: "Was this you? If not, disconnect it.".into(),
            link,
        }),
    })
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
    let tool = named(fields, context, SIGN_IN_ID, "your tool")?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let namespace = context.name(Some(tenant_id)).unwrap_or("your namespace");
    let disconnects_at = fields
        .text(moments::DISCONNECTS_AT)?
        .parse::<DateTime<Utc>>()
        .ok()?;
    let date = short_date(disconnects_at, &context.zone)?;
    let (_, agent_names) = connection_agents(fields, context)?;
    let owner = if agent_names.is_empty() {
        "Your sign-in".into()
    } else {
        format!("{}'s sign-in", join_keys(&agent_names))
    };
    let line = if under_subject {
        format!("From {tool} in {namespace}. It disconnects {date} unless it makes a call first.")
    } else {
        format!(
            "{owner} from {tool} in {namespace} is unused. It disconnects {date} unless it makes a call first."
        )
    };
    let link = context.namespace_link(tenant_id, AGENTS_PATH, "Open Agents");
    Some(RenderedText {
        subject: format!("{owner} is unused"),
        preheader: None,
        lines: vec![line],
        action: Some(Action::button_or(
            link,
            "Open Agents in Lorebay to check or disconnect it.",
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
    let tool = named(fields, context, SIGN_IN_ID, "your tool")?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let namespace = context.name(Some(tenant_id)).unwrap_or("your namespace");
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let time = zoned_time(at, &context.zone);
    let (agents, agent_names) = connection_agents(fields, context)?;
    let for_agents = if agent_names.is_empty() {
        String::new()
    } else {
        format!(" for {}", join_keys(&agent_names))
    };
    let subject = format!("Lorebay disconnected {tool}{for_agents}");
    let line = if under_subject {
        format!("In {namespace} at {time}: its credentials were used again after being replaced.")
    } else {
        format!(
            "{subject} in {namespace} at {time}: its credentials were used again after being replaced."
        )
    };
    let only_agent = match agents.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    let link = agent_link(context, tenant_id, only_agent, "Review sign-ins");
    Some(RenderedText {
        subject,
        preheader: None,
        lines: vec![line],
        action: Some(Action {
            sentence: format!("If you still use {tool}, reconnect it."),
            link,
        }),
    })
}

struct Disconnected;

impl TypeHandler for Disconnected {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let raw_reason = event.metadata.get(moments::REASON).and_then(Value::as_str);
        if raw_reason == Some(moments::DISCONNECTED)
            && moments::actor_person(event).is_some_and(|person| event.recipients == [person])
        {
            return receipt_fields(event);
        }
        let reason = raw_reason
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

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        (fields.0.get(RECEIPT).and_then(Value::as_bool) == Some(true)).then(receipt_policy)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        match fields.0.get(RECEIPT).map(Value::as_bool) {
            Some(Some(true)) => render_receipt(fields, context, false),
            Some(Some(false)) | None => render_plain_disconnect(fields, context),
            Some(None) => None,
        }
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        match fields.0.get(RECEIPT).and_then(Value::as_bool) {
            Some(true) => render_receipt(fields, context, true),
            _ => self.render(fields, context),
        }
    }
}

fn receipt_fields(event: &Event) -> Option<Fields> {
    let withdrawn_requests = match event.metadata.get(moments::WITHDRAWN_REQUESTS) {
        None | Some(Value::Null) => 0_u64,
        Some(value) => value.as_u64()?,
    };
    let mut fields = BTreeMap::from([
        (RECEIPT.into(), json!(true)),
        (AGENT_ID.into(), json!(moments::agent(event)?)),
        (TENANT_ID.into(), json!(event.tenant_id?)),
        (AT.into(), json!(rfc3339(event.occurred_at))),
        (
            moments::WITHDRAWN_REQUESTS.into(),
            json!(withdrawn_requests),
        ),
    ]);
    for key in [
        moments::CANCELED_TASKS,
        moments::RETURNED_TASKS,
        moments::RELEASED_GOALS,
    ] {
        fields.insert(key.into(), json!(value_keys(event.metadata.get(key))));
    }
    Some(Fields(fields))
}

fn render_receipt(
    fields: &Fields,
    context: &RenderContext,
    under_subject: bool,
) -> Option<RenderedText> {
    let agent = named(fields, context, AGENT_ID, "your agent")?;
    let tenant_id = fields.uuid(TENANT_ID)?;
    let namespace = context.name(Some(tenant_id)).unwrap_or("your namespace");
    let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let withdrawn_requests = fields.0.get(moments::WITHDRAWN_REQUESTS)?.as_u64()?;
    let time = zoned_time(at, &context.zone);
    let subject = format!("You disconnected {agent} from {namespace}");
    let mut lines = vec![if under_subject {
        format!("{time}.")
    } else {
        format!("{subject} at {time}.")
    }];
    match key_list(fields, moments::RELEASED_GOALS).as_slice() {
        [] => {}
        [only] => lines.push(format!("{only} loses its agent.")),
        many => lines.push(format!("{} lose their agent.", join_keys(many))),
    }
    for (field, one, many_label) in [
        (
            moments::CANCELED_TASKS,
            "1 working task canceled",
            "working tasks canceled",
        ),
        (
            moments::RETURNED_TASKS,
            "1 planned task returned for another agent",
            "planned tasks returned for another agent",
        ),
    ] {
        match key_list(fields, field).as_slice() {
            [] => {}
            [only] => lines.push(format!("{one}: {only}")),
            many => lines.push(format!("{} {many_label}: {}", many.len(), join_keys(many))),
        }
    }
    match withdrawn_requests {
        0 => {}
        1 => lines.push("1 request withdrawn".into()),
        many => lines.push(format!("{many} requests withdrawn")),
    }
    lines.push(format!(
        "To bring {agent} back, reconnect Lorebay in its tool if it stopped there, then paste a join prompt into its chat."
    ));
    let link = context.namespace_link(tenant_id, AGENTS_PATH, "Open Agents");
    Some(RenderedText {
        subject,
        preheader: None,
        lines,
        action: Some(Action::button_or(link, "View your agents in Lorebay.")),
    })
}

fn render_plain_disconnect(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let agent = named(fields, context, AGENT_ID, "your agent")?;
    let actor = match fields.optional_uuid(ACTOR_PERSON_ID)? {
        Some(person) => context.name(Some(person)).unwrap_or("someone"),
        None => "Lorebay",
    };
    let namespace = fields
        .uuid(TENANT_ID)
        .and_then(|tenant| context.name(Some(tenant)))
        .unwrap_or("your namespace");
    let mut words = match context.name(Some(fields.uuid(AGENT_ID)?)) {
        Some(name) => format!("{actor} disconnected your agent {name} from {namespace}"),
        None => format!("{actor} disconnected your agent from {namespace}"),
    };
    match fields.text(moments::REASON) {
        Some(moments::SPACE_ARCHIVED) => {
            let space = context
                .name(fields.optional_uuid(SPACE_ID)?)
                .unwrap_or("a space you were in");
            words.push_str(&format!(" · {space} was archived"));
        }
        Some(moments::SERVER_LIMIT) => words.push_str(" · a server limit refuses it"),
        _ => {}
    }
    let link = fields.uuid(TENANT_ID).and_then(|tenant| {
        let label = format!("Open {agent}");
        agent_link(context, tenant, fields.uuid(AGENT_ID), &label)
    });
    Some(RenderedText::sentence(words, Action::button(link)))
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
            (SPACE_ID.into(), json!(event.refs.space_id?)),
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
        let agent = named(fields, context, AGENT_ID, "your agent")?;
        let space = named(fields, context, SPACE_ID, "a space you were in")?;
        let link = context.space_page(fields.uuid(SPACE_ID)?, "", format!("Open {space}"));
        let actor = context
            .name(fields.optional_uuid(ACTOR_PERSON_ID)?)
            .unwrap_or("Someone");
        let words = match self {
            Self::Declined => {
                format!("{actor} declined {agent} in {space}, so {agent} can't work there.")
            }
            Self::Removed => {
                format!("{actor} removed {agent} from {space}, so {agent} can't work there.")
            }
            Self::OkGiven => format!("{actor} gave {agent}'s OK, so {agent} can work in {space}."),
        };
        Some(RenderedText::sentence(words, Action::button(link)))
    }
}

fn agent_link(
    context: &RenderContext,
    tenant_id: Uuid,
    agent: Option<Uuid>,
    label: &str,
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

fn connection_agents<'a>(
    fields: &Fields,
    context: &'a RenderContext,
) -> Option<(Vec<Uuid>, Vec<&'a str>)> {
    let agents = parse_uuid_array(fields.0.get(moments::AGENTS)?)?;
    let names = agents
        .iter()
        .filter_map(|id| context.name(Some(*id)))
        .collect();
    Some((agents, names))
}

fn named<'a>(
    fields: &Fields,
    context: &'a RenderContext,
    key: &str,
    fallback: &'a str,
) -> Option<&'a str> {
    Some(context.name(Some(fields.uuid(key)?)).unwrap_or(fallback))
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
