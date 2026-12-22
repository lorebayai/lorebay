use sea_orm::Set;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::request_ask::{clean_text, invalid, space_request_destination};
use super::{CHECKPOINT_MAX_CHARACTERS, PersonRequestError};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_knowledge, space_person_request, space_request_relay};
use crate::repository::{PersonRepository, RequestRelayRepository};
use crate::{ActorChannel, Caller, CallerError, RelaySignIn, TextSanitizer, Write};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RelayAct {
    Approve,
    Decline,
    TakeBack,
}

impl RelayAct {
    fn verb(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Decline => "declined",
            Self::TakeBack => "taken back",
        }
    }
    fn does(self) -> &'static str {
        match self {
            Self::Approve => "approves it",
            Self::Decline => "declines it",
            Self::TakeBack => "takes it back",
        }
    }
    fn operation(self) -> Option<&'static str> {
        match self {
            Self::Approve => Some("approve_knowledge"),
            Self::Decline => Some("decline_knowledge"),
            Self::TakeBack => None,
        }
    }
}

pub(super) struct RelayContext {
    pub sign_in: RelaySignIn,
    pub quote: String,
    pub removed: Vec<String>,
}

struct RelayWords {
    prefix: String,
    person: String,
    link: String,
    agent: String,
}

pub(super) async fn relay_context(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
    (quote, act): (Option<String>, RelayAct),
) -> Result<Option<RelayContext>, PersonRequestError> {
    let sign_in = relay_gate(write, caller, parent, entry, (quote.is_some(), act)).await?;
    relay_words(write, caller, parent, entry, (sign_in, quote, act)).await
}

pub(super) async fn relay_gate(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
    (has_quote, act): (bool, RelayAct),
) -> Result<Option<RelaySignIn>, PersonRequestError> {
    if !caller.is_agent() {
        if has_quote {
            return Err(invalid(
                "quote",
                "quote is only for an agent relaying its person's words.",
            ));
        }
        return Ok(None);
    }
    let sign_in = write
        .state()
        .relay_sign_in(write.transaction(), caller)
        .await?
        .ok_or(CallerError::AgentNotFound)?;
    if sign_in.posts {
        let words = refusal_words(write, caller, parent, entry, act).await?;
        let action = act.does();
        return Err(PersonRequestError::RelayNotAllowed(format!(
            "{} {} posts in a shared channel, so {} {action} at {}.",
            words.prefix, words.agent, words.person, words.link
        )));
    }
    Ok(Some(sign_in))
}

pub(super) async fn relay_words(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
    (sign_in, quote, act): (Option<RelaySignIn>, Option<String>, RelayAct),
) -> Result<Option<RelayContext>, PersonRequestError> {
    let Some(sign_in) = sign_in else {
        return Ok(None);
    };
    let key = format_key(
        KeyKind::Request,
        parent
            .number
            .ok_or_else(|| anyhow::anyhow!("Missing request number"))?,
    );
    let location = format!("{key}'s relay quote");
    let mut cleaner = TextSanitizer::new();
    let mut quote = quote;
    cleaner.clean_optional(&mut quote, &location);
    let Some(mut quote) = quote.filter(|quote| !quote.trim().is_empty()) else {
        let words = refusal_words(write, caller, parent, entry, act).await?;
        return Err(invalid(
            "quote",
            &format!(
                "{} A relay needs {}'s own words, quoted, so {} answers in their own words or at {}.",
                words.prefix, words.person, words.person, words.link
            ),
        ));
    };
    clean_text(
        &mut cleaner,
        &mut quote,
        &location,
        "quote",
        CHECKPOINT_MAX_CHARACTERS,
    )?;
    Ok(Some(RelayContext {
        sign_in,
        quote,
        removed: cleaner.into_removals(),
    }))
}

async fn refusal_words(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
    act: RelayAct,
) -> Result<RelayWords, PersonRequestError> {
    let people = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(
            &caller.tenant_id,
            &[
                parent.requested_by.to_string(),
                caller.person_id().to_owned(),
            ],
        )
        .await?;
    let name = |id| {
        people
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.name.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing relay person name"))
    };
    let agents = super::agent_names::agent_names(write.transaction(), &[entry.space_id]).await?;
    let asker = if parent.reverses_decision.is_some() {
        "Lorebay".to_owned()
    } else {
        match parent.requester_agent_id {
            Some(id) => super::agent_names::agent_name(&agents, id)?,
            None => name(parent.requested_by)?.to_owned(),
        }
    };
    let person = name(require_stored_id(caller.person_id())?)?.to_owned();
    let number = parent
        .number
        .ok_or_else(|| anyhow::anyhow!("Missing request number"))?;
    let key = format_key(KeyKind::Request, number);
    let verb = act.verb();
    let prefix = format!(
        "{asker}'s change to {} isn't {verb} yet ({key}).",
        entry.path
    );
    let link = space_request_destination(
        write.transaction(),
        &write.state().settings().web_base,
        &caller.tenant_id,
        entry.space_id,
        number,
    )
    .await?;
    let agent = super::agent_names::agent_name(
        &agents,
        caller.agent_id().ok_or(CallerError::AgentNotFound)?,
    )?;
    Ok(RelayWords {
        prefix,
        person,
        link,
        agent,
    })
}

impl RelayContext {
    pub async fn record(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        parent: &space_person_request::Model,
        (proposal, decision, act, approved): (Uuid, Uuid, RelayAct, Option<(Uuid, i64)>),
    ) -> Result<(), PersonRequestError> {
        let at = stored_time(write.now_millis()?)?;
        RequestRelayRepository::builder()
            .connection(write.transaction())
            .build()
            .insert(space_request_relay::ActiveModel {
                id: Set(decision),
                tenant_id: Set(parent.tenant_id),
                space_id: Set(parent.space_id.ok_or(PersonRequestError::NotFound)?),
                request_id: Set(parent.id),
                proposal_id: Set(Some(proposal)),
                operation: Set(act
                    .operation()
                    .ok_or_else(|| anyhow::anyhow!("Take back records no relay"))?
                    .into()),
                knowledge_id: Set(approved.map(|(entry, _)| entry)),
                version: Set(approved.map(|(_, version)| version)),
                mapped_option_id: Set(None),
                person_id: Set(require_stored_id(caller.person_id())?),
                agent_id: Set(caller.agent_id().ok_or(CallerError::AgentNotFound)?),
                sign_in_id: Set(require_stored_id(
                    caller
                        .agent_sign_in_id
                        .as_deref()
                        .ok_or(CallerError::AgentNotFound)?,
                )?),
                tool_name: Set(self.sign_in.tool_name.clone()),
                tool_version: Set(self.sign_in.tool_version.clone()),
                vendor_code: Set(self.sign_in.vendor.code.clone()),
                vendor_name: Set(self.sign_in.vendor.name.clone()),
                vendor_strength: Set(self.sign_in.vendor.strength.clone()),
                via_chat: Set(caller.channel == Some(ActorChannel::Mcp)),
                quote: Set(self.quote.clone()),
                voided_by: Set(None),
                voided_at: Set(None),
                created_at: Set(at),
                updated_at: Set(at),
            })
            .await?;
        Ok(())
    }
}

pub(super) async fn kept_from_relay(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
    rule: bool,
) -> Result<PersonRequestError, PersonRequestError> {
    let words = refusal_words(write, caller, parent, entry, RelayAct::Approve).await?;
    let detail = if rule {
        format!(
            "The change to {} isn't approved yet. It changes a Rule, so {} approves it at {}.",
            entry.path, words.person, words.link
        )
    } else {
        format!(
            "{} {} raised it, so {} approves it at {} or through another of their agents.",
            words.prefix, words.agent, words.person, words.link
        )
    };
    Ok(PersonRequestError::RelayNotAllowed(detail))
}
