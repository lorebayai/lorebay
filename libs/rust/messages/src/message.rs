use std::borrow::Cow;
use std::fmt;

use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;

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
    /// Values joined as the language joins a list with "and".
    List(Vec<Value>),
    Message(Message),
    /// A number, grouped as the language groups it.
    Number(i64),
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

    /// The words in `locale`, in English where that language can't give them; `None`, with an
    /// error logged, where English can't either.
    pub fn render(&self, locale: &Locale) -> Option<String> {
        match self.0.as_ref() {
            Words::Verbatim(text) => Some(text.clone()),
            Words::Catalog {
                catalog,
                id,
                values,
            } => {
                let words = catalog.format(id, *locale, values);
                if words.is_none() {
                    tracing::error!(message_id = %id, "a message has no words, even in English");
                }
                words
            }
        }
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

    pub(crate) fn catalog(catalog: &'static Catalog, id: &'static str) -> Self {
        Self::words(Words::Catalog {
            catalog,
            id: Cow::Borrowed(id),
            values: Vec::new(),
        })
    }

    fn words(words: Words) -> Self {
        Self(Box::new(words))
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

// TODO(#1413): remove these conversions with the `untranslated` feature.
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

#[derive(Clone, Eq, PartialEq)]
enum Words {
    Catalog {
        catalog: &'static Catalog,
        id: Cow<'static, str>,
        values: Vec<(Cow<'static, str>, Value)>,
    },
    Verbatim(String),
}
