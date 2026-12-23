use sea_orm::Set;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::request_ask::{clean_text, invalid, space_request_destination};
use super::{CHECKPOINT_MAX_CHARACTERS, PersonRequestError, agent_join_destination};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space_knowledge, space_person_request, space_request_relay};
use crate::repository::{
    PersonRepository, RequestRelayRepository, SpaceRepository, TaskRepository,
};
use crate::{ActorChannel, Caller, CallerError, RelaySignIn, TextSanitizer, Write};

/// Proposal, decision, act, the approved entry version and the mapped option.
pub(super) type RelayedDecision = (
    Option<Uuid>,
    Uuid,
    RelayAct,
    Option<(Uuid, i64)>,
    Option<Uuid>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RelayAct {
    Answer,
    Approve,
    ApproveRequest,
    Decide,
    Decline,
    DeclineRequest,
    TakeBack,
}

impl RelayAct {
    pub(super) fn does(self) -> &'static str {
        match self {
            Self::Answer => "answers it",
            Self::Approve | Self::ApproveRequest => "approves it",
            Self::Decide => "decides it",
            Self::Decline | Self::DeclineRequest => "declines it",
            Self::TakeBack => "takes it back",
        }
    }
    fn verb(self) -> &'static str {
        match self {
            Self::Answer => "answered",
            Self::Approve | Self::ApproveRequest => "approved",
            Self::Decide => "decided",
            Self::Decline | Self::DeclineRequest => "declined",
            Self::TakeBack => "taken back",
        }
    }
    fn operation(self) -> Option<&'static str> {
        match self {
            Self::Answer => Some("answer_request"),
            Self::Approve => Some("approve_knowledge"),
            Self::ApproveRequest => Some("approve_request"),
            Self::Decline => Some("decline_knowledge"),
            Self::DeclineRequest => Some("decline_request"),
            Self::Decide | Self::TakeBack => None,
        }
    }
}

/// What a relay decides, which words its refusals.
#[derive(Clone, Copy, Debug)]
pub(super) enum RelayTarget<'a> {
    Entry(&'a space_knowledge::Model),
    Request(&'a space_person_request::Model),
}

impl RelayTarget<'_> {
    fn space(self) -> Result<Uuid, PersonRequestError> {
        match self {
            Self::Entry(entry) => Ok(entry.space_id),
            Self::Request(row) => row.space_id.ok_or(PersonRequestError::NotFound),
        }
    }
}

pub(super) struct RelayContext {
    pub sign_in: RelaySignIn,
    pub quote: String,
    pub removed: Vec<String>,
}

pub(super) struct RelayWords {
    pub prefix: String,
    person: String,
    pub link: String,
    agent: String,
}

pub(super) async fn relay_context(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    target: RelayTarget<'_>,
    (quote, act): (Option<String>, RelayAct),
) -> Result<Option<RelayContext>, PersonRequestError> {
    let sign_in = relay_gate(write, caller, parent, target, (quote.is_some(), act)).await?;
    relay_words(write, caller, parent, target, (sign_in, quote, act)).await
}

pub(super) async fn relay_gate(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    target: RelayTarget<'_>,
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
        let words = refusal_words(write, caller, parent, target, act).await?;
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
    target: RelayTarget<'_>,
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
        let words = refusal_words(write, caller, parent, target, act).await?;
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

pub(super) async fn refusal_words(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    target: RelayTarget<'_>,
    act: RelayAct,
) -> Result<RelayWords, PersonRequestError> {
    let space = target.space().ok();
    let names = relay_names(write, caller, parent, space).await?;
    // A Host request in no space has no number, so its words name no key.
    let key = parent.number.map_or_else(String::new, |number| {
        format!(" ({})", format_key(KeyKind::Request, number))
    });
    let (asker, verb) = (names.asker, act.verb());
    let prefix = match target {
        RelayTarget::Entry(entry) => {
            format!("{asker}'s change to {} isn't {verb} yet{key}.", entry.path)
        }
        RelayTarget::Request(row) => {
            let subject = request_subject(write, caller, row).await?;
            format!("{asker}'s {subject} isn't {verb} yet{key}.")
        }
    };
    let link = match space {
        Some(space) => {
            space_request_destination(
                write.transaction(),
                &write.state().settings().web_base,
                &caller.tenant_id,
                space,
                parent
                    .number
                    .ok_or_else(|| anyhow::anyhow!("Missing request number"))?,
            )
            .await?
        }
        None => agent_join_destination(
            write.transaction(),
            &write.state().settings().web_base,
            &caller.tenant_id,
            &parent.id.to_string(),
        )
        .await
        .map_err(anyhow::Error::from)?,
    };
    Ok(RelayWords {
        prefix,
        person: names.person,
        link,
        agent: names.agent,
    })
}

struct RelayNames {
    agent: String,
    asker: String,
    person: String,
}

async fn relay_names(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    space: Option<Uuid>,
) -> Result<RelayNames, PersonRequestError> {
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
    let mut agents = super::agent_names::agent_names(
        write.transaction(),
        &space.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    // A request with no space has no member rows to name its asker, the only agent that reaches it.
    if let Some((id, agent)) = caller.agent_id().zip(caller.agent.as_ref()) {
        agents.entry(id).or_insert_with(|| agent.name.clone());
    }
    let asker = if parent.reverses_decision.is_some() {
        "Lorebay".to_owned()
    } else {
        match parent.requester_agent_id {
            Some(id) => super::agent_names::agent_name(&agents, id)?,
            None => name(parent.requested_by)?.to_owned(),
        }
    };
    Ok(RelayNames {
        agent: super::agent_names::agent_name(
            &agents,
            caller.agent_id().ok_or(CallerError::AgentNotFound)?,
        )?,
        asker,
        person: name(require_stored_id(caller.person_id())?)?.to_owned(),
    })
}

/// Names a request by its space and, where it has one, the task it was asked from.
async fn request_subject(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<String, PersonRequestError> {
    let space = match row.space_id {
        Some(id) => SpaceRepository::builder()
            .connection(write.transaction())
            .build()
            .identities(&caller.tenant_id, &[id])
            .await?
            .remove(&id)
            .map(|space| space.name),
        None => None,
    };
    let noun = match row.kind.as_str() {
        "question" => "question",
        "approval" => "approval",
        "agent_join" => "request to work",
        _ => "request",
    };
    let Some(space) = space else {
        return Ok(noun.to_owned());
    };
    let joint = if row.kind == "agent_join" { "in" } else { "on" };
    let task = match row.from_task_id {
        Some(id) => TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(&id.to_string())
            .await?
            .map(|task| {
                format!(
                    " · {} {}",
                    format_key(KeyKind::Task, task.number),
                    task.title
                )
            }),
        None => None,
    };
    Ok(format!(
        "{noun} {joint} {space}{}",
        task.unwrap_or_default()
    ))
}

impl RelayContext {
    pub async fn record(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        parent: &space_person_request::Model,
        (proposal, decision, act, approved, mapped): RelayedDecision,
    ) -> Result<(), PersonRequestError> {
        let at = stored_time(write.now_millis()?)?;
        RequestRelayRepository::builder()
            .connection(write.transaction())
            .build()
            .insert(space_request_relay::ActiveModel {
                id: Set(decision),
                tenant_id: Set(parent.tenant_id),
                space_id: Set(parent.space_id.ok_or(PersonRequestError::NotFound)?),
                request_id: Set(Some(parent.id)),
                proposal_id: Set(proposal),
                operation: Set(act
                    .operation()
                    .ok_or_else(|| anyhow::anyhow!("Take back records no relay"))?
                    .into()),
                knowledge_id: Set(approved.map(|(entry, _)| entry)),
                version: Set(approved.map(|(_, version)| version)),
                mapped_option_id: Set(mapped),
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
    let target = RelayTarget::Entry(entry);
    let words = refusal_words(write, caller, parent, target, RelayAct::Approve).await?;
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

/// Refuses a relay on a request only the web decides.
pub(super) async fn kept_for_web(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    let target = RelayTarget::Request(row);
    let words = refusal_words(write, caller, row, target, RelayAct::Decide).await?;
    Ok(PersonRequestError::RelayNotAllowed(format!(
        "{} Only the step-up page takes this decision, so {} decides it at {}.",
        words.prefix, words.person, words.link
    )))
}

/// The channel words of a relayed decision, such as "in chat, relayed by Juno (Claude)".
pub(super) fn relay_channel(relay: &space_request_relay::Model, agent: &str) -> String {
    format!(
        "{}relayed by {agent} ({})",
        if relay.via_chat { "in chat, " } else { "" },
        relay.vendor_name
    )
}
