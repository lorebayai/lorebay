use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use serde_json::{Map, Value as JsonValue};

use crate::{Catalog, Locale, TimeStyle};

/// A sentence a person reads: a catalog message with its values, or words as they are.
///
/// Comparing it with a string compares its English words.
#[derive(Clone, Eq, PartialEq)]
pub struct Message(Box<Words>);

/// A value a message names.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// A number that picks a plural form, written ungrouped.
    Count(i64),
    /// A length of time, in the largest unit that keeps it whole; one day reads as 24 hours.
    Duration(Duration),
    /// Values joined as the language joins a list with "and".
    List(Vec<Value>),
    Message(Message),
    /// A number, grouped as the language groups it.
    Number(i64),
    /// A person's words, quoted: a notice keeps their lines.
    Quote(String),
    /// A size in bytes.
    Size(u64),
    Text(String),
    /// A moment in `zone`; without one, in UTC.
    Time {
        at: DateTime<Utc>,
        zone: Option<TimeZone>,
        style: TimeStyle,
    },
}

impl Message {
    /// Words that read the same in every language: a name, an address or text an agent reads.
    pub fn verbatim(text: impl Into<String>) -> Self {
        Self::words(Words::Verbatim(text.into()))
    }

    /// The catalog message's ID, or `None` for words as they are.
    pub fn id(&self) -> Option<&str> {
        match self.0.as_ref() {
            Words::Catalog { id, .. } => Some(id),
            Words::Verbatim(_) => None,
        }
    }

    pub(crate) fn defined_in(&self) -> Option<&'static Catalog> {
        match self.0.as_ref() {
            Words::Catalog { catalog, .. } => Some(catalog),
            Words::Verbatim(_) => None,
        }
    }

    /// The message's values as JSON strings and whole numbers, or `None` for verbatim words or
    /// any other kind of value.
    pub fn values(&self) -> Option<Map<String, JsonValue>> {
        let Words::Catalog { values, .. } = self.0.as_ref() else {
            return None;
        };
        let mut stored = Map::with_capacity(values.len());
        for (name, value) in values {
            let value = match value {
                Value::Text(text) => JsonValue::String(text.clone()),
                Value::Count(count) => JsonValue::from(*count),
                _ => return None,
            };
            stored.insert(name.as_ref().to_owned(), value);
        }
        Some(stored)
    }

    /// The words in `locale`, in English where that language can't give them; `None`, with an
    /// error logged, where English can't either.
    pub fn render(&self, locale: &Locale) -> Option<String> {
        self.worded(*locale, Marks::Plain)
    }

    /// `render` for a notice, in mail or an Inbox: at any depth, each value from outside the
    /// catalogs loses its bidirectional embeddings, overrides and isolates, and all but a
    /// [`Value::Quote`] stays on one line.
    pub fn render_notice(&self, locale: &Locale) -> Option<String> {
        self.worded(*locale, Marks::Notice)
    }

    /// `render_notice` as HTML for mail: the words escaped, and each value from outside the catalogs
    /// in `<bdi>`, except one its message also selects on.
    pub fn render_html(&self, locale: &Locale) -> Option<String> {
        let words = match self.0.as_ref() {
            Words::Verbatim(text) => unmarked(text),
            Words::Catalog { .. } => self.worded(*locale, Marks::Isolate)?,
        };
        Some(html(&words))
    }

    /// The English words, empty where the catalog can't give them.
    pub fn english(&self) -> String {
        self.render(&Locale::ENGLISH).unwrap_or_default()
    }

    #[doc(hidden)]
    pub fn __with(mut self, name: &'static str, value: Value) -> Self {
        if let Words::Catalog { values, .. } = self.0.as_mut() {
            values.push((Cow::Borrowed(name), value));
        }
        self
    }

    /// The words as another message's value, where words as they are are a name or an address.
    pub(crate) fn as_value(&self, locale: Locale, marks: Marks) -> Option<String> {
        match self.0.as_ref() {
            Words::Verbatim(text) => Some(marks.name(text)),
            Words::Catalog { .. } => self.worded(locale, marks),
        }
    }

    pub(crate) fn catalog(catalog: &'static Catalog, id: &'static str) -> Self {
        Self::words(Words::Catalog {
            catalog,
            id: Cow::Borrowed(id),
            values: Vec::new(),
        })
    }

    pub(crate) fn stored(
        catalog: &'static Catalog,
        id: String,
        values: Vec<(Cow<'static, str>, Value)>,
    ) -> Self {
        Self::words(Words::Catalog {
            catalog,
            id: Cow::Owned(id),
            values,
        })
    }

    fn words(words: Words) -> Self {
        Self(Box::new(words))
    }

    fn worded(&self, locale: Locale, marks: Marks) -> Option<String> {
        match self.0.as_ref() {
            Words::Verbatim(text) => Some(text.clone()),
            Words::Catalog {
                catalog,
                id,
                values,
            } => {
                let words = catalog.format(id, locale, values, marks);
                if words.is_none() {
                    tracing::error!(message_id = %id, "a message has no words, even in English");
                }
                words
            }
        }
    }
}

impl Default for Message {
    /// No words.
    fn default() -> Self {
        Self::words(Words::Verbatim(String::new()))
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.english(), formatter)
    }
}

impl PartialEq<str> for Message {
    fn eq(&self, other: &str) -> bool {
        self.english() == other
    }
}

impl PartialEq<&str> for Message {
    fn eq(&self, other: &&str) -> bool {
        self.english() == *other
    }
}

impl PartialEq<String> for Message {
    fn eq(&self, other: &String) -> bool {
        self.english() == *other
    }
}

// TODO(#1791): remove these conversions with the `untranslated` feature.
#[cfg(feature = "untranslated")]
impl From<String> for Message {
    fn from(text: String) -> Self {
        Self::words(Words::Verbatim(text))
    }
}

#[cfg(feature = "untranslated")]
impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::words(Words::Verbatim(text.to_owned()))
    }
}

#[cfg(feature = "untranslated")]
impl From<&String> for Message {
    fn from(text: &String) -> Self {
        Self::words(Words::Verbatim(text.clone()))
    }
}

/// Whether words mark each value from outside the catalogs, for markup to isolate.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Marks {
    /// For markup, with no mark added.
    Bare,
    Isolate,
    /// A notice's plain words.
    Notice,
    Plain,
}

impl Marks {
    /// A value from outside the catalogs.
    pub(crate) fn value(self, text: &str) -> String {
        match self {
            Self::Bare => unmarked(text),
            Self::Isolate => format!("{OPEN}{}{CLOSE}", unmarked(text)),
            Self::Notice | Self::Plain => text.to_owned(),
        }
    }

    /// Words a person typed. In a notice, no control of theirs reorders the words around them.
    pub(crate) fn quote(self, text: &str) -> String {
        match self {
            Self::Plain => self.value(text),
            _ => self.value(&text.replace(reorders, "")),
        }
    }

    /// A name, which a notice also keeps on one line, so it can't break a subject.
    pub(crate) fn name(self, text: &str) -> String {
        match self {
            Self::Plain => self.value(text),
            _ => {
                let words = text.replace(reorders, "");
                self.value(&words.split_whitespace().collect::<Vec<_>>().join(" "))
            }
        }
    }

    pub(crate) fn unisolated(self) -> Self {
        match self {
            Self::Bare | Self::Isolate => Self::Bare,
            Self::Notice => Self::Notice,
            Self::Plain => Self::Plain,
        }
    }
}

// Private-use characters, taken out of every value so that none can forge a mark.
const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';

#[derive(Clone, Eq, PartialEq)]
enum Words {
    Catalog {
        catalog: &'static Catalog,
        id: Cow<'static, str>,
        values: Vec<(Cow<'static, str>, Value)>,
    },
    Verbatim(String),
}

/// A bidirectional embedding, override or isolate. The marks U+200E, U+200F and U+061C are not:
/// ordinary right-to-left names use them, and they reorder no letters.
fn reorders(character: char) -> bool {
    matches!(character, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn unmarked(text: &str) -> String {
    text.replace([OPEN, CLOSE], "")
}

fn html(words: &str) -> String {
    let mut html = String::with_capacity(words.len());
    for character in words.chars() {
        match character {
            OPEN => html.push_str("<bdi>"),
            CLOSE => html.push_str("</bdi>"),
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\'' => html.push_str("&#39;"),
            other => html.push(other),
        }
    }
    html
}
