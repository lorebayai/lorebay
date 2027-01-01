use lorebay_messages::{Locale, Message, Value, message};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::{InlineImage, messages};

/// An email built around one large line, with its button right below.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Card {
    /// The mailbox's subject where it differs from the Inbox line.
    #[builder(default = None)]
    pub(crate) subject: Option<Message>,
    pub(crate) who: Who,
    pub(crate) heading: Heading,
    #[builder(default = Vec::new())]
    pub(crate) lines: Vec<Message>,
    #[builder(default = None)]
    pub(crate) quote: Option<Quote>,
    #[builder(default = Vec::new())]
    pub(crate) answers: Vec<Answer>,
    #[builder(default = None)]
    pub(crate) goal: Option<Goal>,
    #[builder(default = None)]
    pub(crate) button: Option<Button>,
    #[builder(default = Vec::new())]
    pub(crate) under: Vec<Message>,
}

impl Card {
    /// The picture the email's square needs beside the logo.
    pub(crate) fn tool_mark(&self) -> Option<InlineImage> {
        self.who.square.as_ref()?.tool
    }

    /// Drops every link `keep` refuses, and the buttons that only open one.
    pub(crate) fn retain_links(&mut self, keep: impl Fn(&Url) -> bool) {
        self.button.take_if(|button| !keep(&button.url));
        for answer in &mut self.answers {
            answer.not_me.take_if(|button| !keep(&button.url));
        }
        if let Some(goal) = &mut self.goal {
            goal.url.take_if(|url| !keep(url));
        }
    }
}

/// Who the email is about, ahead of the large line.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Who {
    pub(crate) name: Message,
    #[builder(default = None)]
    pub(crate) line: Option<Message>,
    #[builder(default = None)]
    pub(crate) square: Option<Square>,
}

/// An agent or person as a colored square, which reads without pictures.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Square {
    pub(crate) initial: String,
    pub(crate) tint: &'static str,
    pub(crate) tool: Option<InlineImage>,
}

impl Square {
    pub(crate) fn of(name: &Value, id: Uuid, vendor_code: Option<&str>) -> Self {
        let first = name
            .render(&Locale::ENGLISH)
            .and_then(|name| name.chars().next());
        Self {
            initial: first
                .map(char::to_uppercase)
                .into_iter()
                .flatten()
                .collect(),
            tint: tint(id),
            tool: vendor_code.and_then(tool_mark),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Heading {
    /// A large number and the words it counts.
    Count {
        count: Value,
        words: Message,
    },
    Words(Message),
}

impl Heading {
    pub(crate) fn count(&self) -> Option<&Value> {
        match self {
            Self::Count { count, .. } => Some(count),
            Self::Words(_) => None,
        }
    }

    pub(crate) fn words(&self) -> &Message {
        match self {
            Self::Count { words, .. } | Self::Words(words) => words,
        }
    }
}

/// The reader's own words and where they were said.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Quote {
    pub(crate) words: Message,
    pub(crate) source: Message,
}

/// One of several recorded answers, each with its own way to take it back.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Answer {
    pub(crate) answer: Message,
    pub(crate) about: Message,
    pub(crate) not_me: Option<Button>,
}

/// A goal with the bar of its passed checks.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Goal {
    pub(crate) name: Message,
    pub(crate) url: Option<Url>,
    pub(crate) checks: Option<Checks>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Checks {
    pub(crate) passed: i64,
    pub(crate) total: i64,
}

impl Checks {
    pub(crate) fn figure(&self) -> Message {
        message!(
            messages,
            "notifications-card-checks-figure",
            passed = Value::Number(self.passed),
            total = Value::Number(self.total),
        )
    }

    pub(crate) fn noun(&self) -> Message {
        message!(
            messages,
            "notifications-card-checks",
            total = Value::Count(self.total),
        )
    }

    /// The filled part of the bar, in percent.
    pub(crate) fn percent(&self) -> i64 {
        if self.total <= 0 {
            return 0;
        }
        self.passed.clamp(0, self.total).saturating_mul(100) / self.total
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Button {
    pub(crate) label: Message,
    pub(crate) url: Url,
    /// A white button, for one that takes something back.
    #[builder(default = false)]
    pub(crate) quiet: bool,
}

// The web app's avatar tint for the same ID, so an agent keeps its color.
fn tint(id: Uuid) -> &'static str {
    const TINTS: [&str; 3] = ["#cfe6e8", "#ece0c8", "#f7d9cf"];
    let hash = id.to_string().bytes().fold(0_u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(byte.into())
    });
    TINTS[hash as usize % TINTS.len()]
}

macro_rules! mark {
    ($name:literal) => {
        InlineImage::builder()
            .name(concat!("tool-", $name, ".png"))
            .png(include_bytes!(concat!("../templates/email/tools/", $name, ".png")).as_slice())
            .build()
    };
}

/// The mark of an AI tool by its vendor code.
fn tool_mark(vendor_code: &str) -> Option<InlineImage> {
    Some(match vendor_code {
        "antigravity" => mark!("antigravity"),
        "chatgpt" | "codex" => mark!("openai"),
        "claude" => mark!("claude"),
        "copilot-cli" => mark!("copilot-cli"),
        "cursor" => mark!("cursor"),
        "devin" => mark!("devin"),
        "gemini-cli" => mark!("gemini-cli"),
        _ => return None,
    })
}
