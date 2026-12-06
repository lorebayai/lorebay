use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID, TENANT_ID};
use super::{
    Action, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments,
};
use crate::email::action_url;
use crate::zone::zoned_time;

const AT: &str = "at";
const AGENTS_PATH: &str = "/agents";

pub(super) fn types() -> [NotificationType; 2] {
    [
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
        let tool = event
            .metadata
            .get(moments::TOOL)?
            .as_str()
            .filter(|tool| !tool.trim().is_empty())?;
        let verified = event
            .metadata
            .get(moments::VERIFIED)
            .and_then(Value::as_bool)
            == Some(true);
        Some(Fields(BTreeMap::from([
            (AGENT_ID.into(), json!(moments::agent(event)?)),
            (moments::TOOL.into(), json!(tool)),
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
        let tool = fields.text(moments::TOOL)?;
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
        let link = context
            .web_base
            .as_ref()
            .zip(
                context
                    .slugs
                    .get(&tenant_id)
                    .filter(|slug| !slug.trim().is_empty()),
            )
            .and_then(|(base, slug)| {
                let mut url = action_url(base, AGENTS_PATH)?;
                url.query_pairs_mut().append_pair("namespace", slug);
                Some(Link {
                    label: "Disconnect it".into(),
                    url,
                })
            });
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
