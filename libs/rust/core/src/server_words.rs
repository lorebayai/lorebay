use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use lorebay_messages::{Message, Value, message};
use lorebay_types::{Released, Surface};
use typed_builder::TypedBuilder;

use crate::messages;

type Renderer<T> = Arc<dyn Fn(&ServerWordsInput) -> Option<T> + Send + Sync>;
type Entries<P, T> = BTreeMap<P, (Option<Surface>, Renderer<T>)>;

/// A Host's replacements for Core's words; an entry that returns none suppresses the place.
#[derive(Clone, Default)]
pub struct ServerWords {
    agent: Entries<ServerWordPlace, String>,
    person: Entries<PersonWordPlace, Message>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerWordReader {
    Agent,
    Person,
}

/// Places that take plain English for agents.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ServerWordPlace {
    AgentNoSpace,
    DepartedSponsorBringBack,
    FirstSpaceNextStep,
    InboxTail,
    RequestWaiting,
}

/// Places that take catalog messages for people.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PersonWordPlace {
    AccountJoinPrompt,
    JoinPromptConnectLine,
    SponsorOnlyAgentControl,
}

impl ServerWordPlace {
    pub const fn reader(self) -> ServerWordReader {
        ServerWordReader::Agent
    }
}

impl PersonWordPlace {
    pub const fn reader(self) -> ServerWordReader {
        ServerWordReader::Person
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum RequestWordClass {
    #[default]
    Look,
    Urgent,
}

/// Each place supplies its applicable names and context; other fields retain their defaults.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "existing host input fields remain compatible and has_chat is an independent request fact"
)]
pub struct ServerWordsInput {
    #[builder(default = String::new())]
    pub person: String,
    #[builder(default = String::new())]
    pub key: String,
    #[builder(default = String::new())]
    pub request_id: String,
    #[builder(default = String::new())]
    pub destination: String,
    #[builder(default = RequestWordClass::Look)]
    pub request_class: RequestWordClass,
    #[builder(default = false)]
    pub has_chat: bool,
    #[builder(default = String::new())]
    pub agent: String,
    #[builder(default = String::new())]
    pub sponsor: String,
    #[builder(default = String::new())]
    pub tenant: String,
    #[builder(default = None)]
    pub space: Option<String>,
    #[builder(default = String::new())]
    pub tool: String,
    #[builder(default = String::new())]
    pub host: String,
    #[builder(default = String::new())]
    pub namespace: String,
    #[builder(default = String::new())]
    pub namespace_id: String,
    #[builder(default = false)]
    pub inbox_released: bool,
    /// The kind of the asked request, such as `question` or `approval`.
    #[builder(default = String::new())]
    pub request_kind: String,
    #[builder(default = String::new())]
    pub action: String,
    #[builder(default = false)]
    pub awaiting_first_space: bool,
    #[builder(default = false)]
    pub sponsor_can_create_spaces: bool,
    #[builder(default = String::new())]
    pub mcp_address: String,
    #[builder(default = false)]
    pub in_space: bool,
}

impl ServerWords {
    pub fn entry(
        mut self,
        place: ServerWordPlace,
        words: impl Fn(&ServerWordsInput) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.agent.insert(place, (None, Arc::new(words)));
        self
    }

    /// The surface applies to released entry lookups.
    pub fn entry_with_surface(
        mut self,
        place: ServerWordPlace,
        surface: Surface,
        words: impl Fn(&ServerWordsInput) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.agent.insert(place, (Some(surface), Arc::new(words)));
        self
    }

    pub fn entry_message(
        mut self,
        place: PersonWordPlace,
        words: impl Fn(&ServerWordsInput) -> Option<Message> + Send + Sync + 'static,
    ) -> Self {
        self.person.insert(place, (None, Arc::new(words)));
        self
    }

    /// The surface gates account join prompts and their capability.
    pub fn entry_message_with_surface(
        mut self,
        place: PersonWordPlace,
        surface: Surface,
        words: impl Fn(&ServerWordsInput) -> Option<Message> + Send + Sync + 'static,
    ) -> Self {
        self.person.insert(place, (Some(surface), Arc::new(words)));
        self
    }

    pub fn offers(&self, place: ServerWordPlace, released: &Released) -> bool {
        released_entry(&self.agent, place, released).is_some()
    }

    pub fn offers_message(&self, place: PersonWordPlace, released: &Released) -> bool {
        released_entry(&self.person, place, released).is_some()
    }

    /// Outer none uses Core's words; inner none leaves the place empty.
    pub fn entry_message_words(
        &self,
        place: PersonWordPlace,
        input: &ServerWordsInput,
        released: &Released,
    ) -> Option<Option<Message>> {
        released_entry(&self.person, place, released).map(|words| words(input))
    }

    /// The configured message without checking a surface gate. Inner none suppresses it.
    pub fn override_message(
        &self,
        place: PersonWordPlace,
        input: &ServerWordsInput,
    ) -> Option<Option<Message>> {
        self.person.get(&place).map(|(_, words)| words(input))
    }

    /// An absent entry uses the supplied catalog default; a Host can suppress the message.
    pub fn render_message(
        &self,
        place: PersonWordPlace,
        input: &ServerWordsInput,
        default: impl FnOnce() -> Message,
    ) -> Option<Message> {
        self.override_message(place, input)
            .unwrap_or_else(|| Some(default()))
    }

    /// Outer none uses Core's words; inner none leaves the place empty.
    pub fn entry_words(
        &self,
        place: ServerWordPlace,
        input: &ServerWordsInput,
        released: &Released,
    ) -> Option<Option<String>> {
        released_entry(&self.agent, place, released).map(|words| words(input))
    }

    /// The host's configured words without checking a surface gate; `None` when none is registered.
    pub fn override_words(
        &self,
        place: ServerWordPlace,
        input: &ServerWordsInput,
    ) -> Option<String> {
        self.agent
            .get(&place)
            .map(|(_, words)| words(input).unwrap_or_default())
    }

    pub fn render(&self, place: ServerWordPlace, input: &ServerWordsInput) -> String {
        if let Some(words) = self.override_words(place, input) {
            return words;
        }
        match place {
            ServerWordPlace::AgentNoSpace => format!(
                "{} isn't in a space yet. {} can bring it into one with that space's join prompt.",
                input.agent, input.sponsor
            ),
            ServerWordPlace::DepartedSponsorBringBack => message!(
                messages,
                "departed-sponsor-bring-back",
                sponsor = Value::Text(input.sponsor.clone()),
            )
            .english(),
            ServerWordPlace::FirstSpaceNextStep if input.sponsor_can_create_spaces => format!(
                "You're in no space yet. Ask {} what they want to work on, then make a space for it with create_space. If they paste a space's join prompt, join that space instead.",
                input.sponsor
            ),
            ServerWordPlace::FirstSpaceNextStep => format!(
                "You're in no space yet. Ask {} to paste a space's join prompt here.",
                input.sponsor
            ),
            ServerWordPlace::InboxTail => {
                if input.inbox_released {
                    format!(
                        "Read them at {}/inbox?namespace={}.",
                        input.host.trim_end_matches('/'),
                        input.namespace_id
                    )
                } else {
                    String::new()
                }
            }
            ServerWordPlace::RequestWaiting => request_waiting(input),
        }
    }
}

impl fmt::Debug for ServerWords {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerWords")
            .field("agent", &self.agent.keys())
            .field("person", &self.person.keys())
            .finish()
    }
}

fn released_entry<'a, P: Ord, T>(
    entries: &'a Entries<P, T>,
    place: P,
    released: &Released,
) -> Option<&'a Renderer<T>> {
    entries
        .get(&place)
        .filter(|(surface, _)| surface.is_none_or(|surface| released.contains(surface)))
        .map(|(_, words)| words)
}

fn request_waiting(input: &ServerWordsInput) -> String {
    let ServerWordsInput {
        person,
        key,
        request_class,
        has_chat,
        destination,
        inbox_released,
        request_kind,
        ..
    } = input;
    if *inbox_released {
        let sent = format!("{key} is in {person}'s Inbox; you don't need to send anything.");
        return match request_kind.as_str() {
            "approval" => format!(
                "{sent} Only {person} can decide it. Share its address only if your person asks."
            ),
            "question" => format!(
                "{sent} Only {person}'s own words answer it. Share its address only if your person asks."
            ),
            _ => format!("{sent} Share its address only if your person asks."),
        };
    }
    match (request_class, has_chat) {
        (RequestWordClass::Urgent, true) => format!(
            "{key} is waiting on {person}; {person}'s agent brings it at its next session start. To reach {person} sooner, tell {person}, or have {person} ask their agent."
        ),
        (RequestWordClass::Urgent, false) => format!(
            "{key} is waiting on {person}, and no agent of {person}'s here brings it. Tell {person}, who reads it at {destination}."
        ),
        (RequestWordClass::Look, true) => format!(
            "{key} waits for {person} to look; {person}'s agent gives it at its next session start."
        ),
        (RequestWordClass::Look, false) => {
            format!("{key} waits for {person} to look at {destination}.")
        }
    }
}
