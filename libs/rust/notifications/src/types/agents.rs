use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID, TENANT_ID};
use super::{
    Action, EmailPace, EmailRule, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments,
};
use crate::zone::zoned_time;

const AT: &str = "at";
const SIGN_IN_ID: &str = "sign_in_id";
const AGENTS_PATH: &str = "/agents";

pub(super) fn types() -> [NotificationType; 5] {
    [
        NotificationType::builder()
            .key("agents.connection_disconnected")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Org))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([(
                "agent_sign_in.disconnected".into(),
                vec![1],
            )]))
            .handler(Arc::new(ConnectionNotice {
                moment: ConnectionMoment::Disconnected,
            }))
            .build(),
        NotificationType::builder()
            .key("agents.unused")
            .class(NotificationClass::Transactional)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("agent_sign_in.unused".into(), vec![1])]))
            .handler(Arc::new(ConnectionNotice {
                moment: ConnectionMoment::Unused,
            }))
            .build(),
        NotificationType::builder()
            .key("agents.credential_reused")
            .class(NotificationClass::Security)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Always {
                phrase: "security emails".into(),
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([(
                "agent_sign_in.credential_reused".into(),
                vec![1],
            )]))
            .handler(Arc::new(ConnectionNotice {
                moment: ConnectionMoment::Reused,
            }))
            .build(),
        NotificationType::builder()
            .key("agents.new_sign_in")
            .class(NotificationClass::Security)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Always {
                phrase: "security emails".into(),
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([("agent_sign_in.created".into(), vec![1])]))
            .handler(Arc::new(NewSignIn))
            .build(),
        NotificationType::builder()
            .key("agents.disconnected")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Org))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("agent.disconnected".into(), vec![1])]))
            .handler(Arc::new(Disconnected))
            .build(),
    ]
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
            (
                AT.into(),
                json!(
                    event
                        .occurred_at
                        .to_rfc3339_opts(SecondsFormat::AutoSi, true)
                ),
            ),
        ])))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let tool = context
            .name(Some(fields.uuid(SIGN_IN_ID)?))
            .unwrap_or("your tool");
        let tenant_id = fields.uuid(TENANT_ID)?;
        let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
        let agent = context
            .name(Some(fields.uuid(AGENT_ID)?))
            .unwrap_or("your agent");
        let namespace = context.name(Some(tenant_id)).unwrap_or("your namespace");
        let unverified = if fields.0.get(moments::VERIFIED).and_then(Value::as_bool) == Some(true) {
            ""
        } else {
            " unverified"
        };
        let time = zoned_time(at, &context.zone);
        let line = format!("New sign-in for {agent}: {tool}{unverified} in {namespace} at {time}.");
        // TODO(#448): link the agent's own page once a read gives its address.
        let link = context.namespace_link(tenant_id, AGENTS_PATH, "Disconnect it");
        Some(RenderedText {
            subject: format!("New sign-in for {agent}"),
            lines: vec![line],
            action: Some(Action {
                sentence: "Was this you? If not, disconnect it.".into(),
                link,
            }),
        })
    }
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
        let agent = context
            .name(Some(fields.uuid(AGENT_ID)?))
            .unwrap_or("your agent");
        let actor = match fields.optional_uuid(ACTOR_PERSON_ID)? {
            Some(person) => context.name(Some(person)).unwrap_or("someone"),
            None => "Lorebay",
        };
        let mut words = format!("{actor} disconnected {agent}");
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
        Some(RenderedText::sentence(words, None))
    }
}

#[derive(Clone, Copy, Debug)]
enum ConnectionMoment {
    Disconnected,
    Reused,
    Unused,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ConnectionNotice {
    moment: ConnectionMoment,
}

impl TypeHandler for ConnectionNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let connection = connection_id(event)?;
        let agents = event.metadata.get("agents")?.as_array()?;
        if agents
            .iter()
            .any(|id| id.as_str().and_then(|id| id.parse::<Uuid>().ok()).is_none())
        {
            return None;
        }
        Some(Fields(BTreeMap::from([
            (SIGN_IN_ID.into(), json!(connection)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
            ("agents".into(), json!(agents)),
            (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
        ])))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let connection = fields.uuid(SIGN_IN_ID)?;
        let tool = context.name(Some(connection)).unwrap_or("your tool");
        let names = fields
            .0
            .get("agents")?
            .as_array()?
            .iter()
            .filter_map(|id| id.as_str()?.parse::<Uuid>().ok())
            .map(|id| context.name(Some(id)).unwrap_or("your agent"))
            .collect::<Vec<_>>();
        let carried = if names.is_empty() {
            String::new()
        } else {
            format!(" It carried {}.", names.join(", "))
        };
        let words = match self.moment {
            ConnectionMoment::Unused => format!("Your tool connection is unused: {tool}.{carried}"),
            ConnectionMoment::Reused => format!(
                "A credential for {tool} was reused. The connection was disconnected.{carried}"
            ),
            ConnectionMoment::Disconnected => {
                format!("The tool connection was disconnected: {tool}.{carried}")
            }
        };
        Some(RenderedText::sentence(words, None))
    }
}

fn connection_id(event: &Event) -> Option<Uuid> {
    event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == "agent_sign_in")
        .map(|record| record.id)
}
