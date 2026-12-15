use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use typed_builder::TypedBuilder;

type Renderer = Arc<dyn Fn(&ServerWordsInput) -> Option<String> + Send + Sync>;

/// A host's replacements for Core's agent instructions; an empty entry suppresses the words.
#[derive(Clone, Default)]
pub struct ServerWords(BTreeMap<ServerWordPlace, Renderer>);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ServerWordPlace {
    AgentNoSpace,
    DepartedSponsorBringBack,
    FirstSpaceNextStep,
    InboxTail,
    JoinPromptConnectLine,
    SponsorOnlyAgentControl,
}

/// Each place supplies its applicable names and context; other fields retain their defaults.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ServerWordsInput {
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
    #[builder(default = false)]
    pub inbox_released: bool,
    #[builder(default = String::new())]
    pub action: String,
    #[builder(default = false)]
    pub awaiting_first_space: bool,
    #[builder(default = false)]
    pub sponsor_can_create_spaces: bool,
}

impl ServerWords {
    pub fn entry(
        mut self,
        place: ServerWordPlace,
        words: impl Fn(&ServerWordsInput) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.0.insert(place, Arc::new(words));
        self
    }

    pub fn render(&self, place: ServerWordPlace, input: &ServerWordsInput) -> String {
        if let Some(renderer) = self.0.get(&place) {
            return renderer(input).unwrap_or_default();
        }
        match place {
            ServerWordPlace::AgentNoSpace => format!(
                "{} isn't in a space yet. {} can bring it into one with that space's join prompt.",
                input.agent, input.sponsor
            ),
            ServerWordPlace::DepartedSponsorBringBack => {
                format!("a Server admin can add {} back.", input.sponsor)
            }
            ServerWordPlace::FirstSpaceNextStep => {
                let create = if input.sponsor_can_create_spaces && !input.agent.is_empty() {
                    format!(", or create a space for {}", input.sponsor)
                } else {
                    String::new()
                };
                format!("You're in no space yet. Ask {} to paste a space's join prompt here{create}; the Lorebay CLI prints a join prompt with lorebay space join-prompt and the space's slug.", input.sponsor)
            }
            ServerWordPlace::InboxTail => {
                if input.inbox_released {
                    format!(
                        "Read them at {}/inbox?namespace={} or from the Lorebay CLI: lorebay request list.",
                        input.host.trim_end_matches('/'), input.namespace
                    )
                } else {
                    "Read them from the Lorebay CLI: lorebay request list.".into()
                }
            }
            ServerWordPlace::JoinPromptConnectLine => "The chat app connects from its vendor's side, so this server must be reachable from the internet over HTTPS. Otherwise, connect a coding tool from your own network.".into(),
            ServerWordPlace::SponsorOnlyAgentControl => {
                let space = input.space.as_ref().map(|space| format!(" from {space}")).unwrap_or_default();
                format!("Only {} or a Server admin can {} {}{space}.", input.sponsor, input.action, input.agent)
            }
        }
    }
}

impl fmt::Debug for ServerWords {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ServerWords")
            .field(&self.0.keys())
            .finish()
    }
}
