use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use lorebay_messages::{Catalogs, Locale, Message};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

/// Media type for problem documents.
pub const PROBLEM_JSON: &str = "application/problem+json";
/// Type URI used for all problem documents.
pub const ABOUT_BLANK: &str = "about:blank";

/// Controls whether a problem document carries a CLI exit code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitCodes {
    Include,
    Omit,
}

/// A wire value whose contents are omitted from debug output.
#[derive(Clone, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Redacted(Box<str>);

impl From<String> for Redacted {
    fn from(value: String) -> Self {
        Self(value.into_boxed_str())
    }
}

impl fmt::Debug for Redacted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[redacted]")
    }
}

/// One or more preview sentences in a record, worded per language.
#[derive(Clone, Debug)]
pub enum PreviewWords {
    Line(Message),
    Lines(Vec<Message>),
}

/// One confirmation preview item before a language words it.
#[derive(Clone, Debug)]
pub enum PreviewItem {
    Line(Message),
    Record(BTreeMap<String, Value>),
    /// A record whose `words` join it as members of their names.
    Worded {
        record: BTreeMap<String, Value>,
        words: BTreeMap<&'static str, PreviewWords>,
    },
}

/// One confirmation preview item, with record fields defined by the operation.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
#[schema(as = PreviewItem)]
pub enum PreviewDocumentItem {
    Line(String),
    Record(BTreeMap<String, Value>),
}

/// A problem code with its HTTP status, title and CLI exit code.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ErrorCode {
    /// Stable `<category>.<reason>` identifier for clients.
    pub code: &'static str,
    pub status: u16,
    pub title: &'static str,
    pub exit_code: u8,
}

/// A second export of the same scope was refused.
pub const EXPORT_RUNNING: ErrorCode = ErrorCode {
    code: "export.running",
    status: 409,
    title: "Export running",
    exit_code: 1,
};

/// Only the starter can save this export.
pub const EXPORT_NOT_STARTER: ErrorCode = ErrorCode {
    code: "export.not_starter",
    status: 403,
    title: "Only the starter can save this export",
    exit_code: 1,
};

/// The export is past the time it was kept.
pub const EXPORT_EXPIRED: ErrorCode = ErrorCode {
    code: "export.expired",
    status: 410,
    title: "Export expired",
    exit_code: 1,
};

/// The export included removed content.
pub const EXPORT_VOIDED: ErrorCode = ErrorCode {
    code: "export.voided",
    status: 409,
    title: "Export voided",
    exit_code: 1,
};

/// A client-facing reason why an input field is invalid.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InvalidField {
    pub field: String,
    pub code: String,
    pub detail: Message,
}

/// An Owner removed the text of the comment.
pub const COMMENT_TEXT_REMOVED: ErrorCode = ErrorCode {
    code: "comment.text_removed",
    status: 409,
    title: "Comment text removed",
    exit_code: 1,
};

/// Host-defined JSON members checked against the reserved problem fields.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProblemMembers(Map<String, Value>);

impl ProblemMembers {
    pub fn as_map(&self) -> &Map<String, Value> {
        &self.0
    }
}

/// A host member uses a name reserved by the problem protocol.
#[derive(Debug, Error)]
#[error("Reserved problem member '{0}'")]
pub struct ReservedProblemMember(pub String);

impl TryFrom<Map<String, Value>> for ProblemMembers {
    type Error = ReservedProblemMember;

    fn try_from(members: Map<String, Value>) -> Result<Self, Self::Error> {
        const RESERVED: [&str; 16] = [
            "type",
            "title",
            "code",
            "status",
            "detail",
            "exit_code",
            "errors",
            "suggestion",
            "challenge",
            "reason",
            "retry_at",
            "proposal",
            "removed",
            "preview",
            "retiring",
            "message_code",
        ];
        for name in RESERVED {
            if members.contains_key(name) {
                return Err(ReservedProblemMember(name.to_owned()));
            }
        }
        Ok(Self(members))
    }
}

/// The details of one failed request, including any retry delay for the response header.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Problem {
    pub code: ErrorCode,
    pub detail: Message,
    #[builder(default = ProblemMembers::default())]
    pub members: ProblemMembers,
    #[builder(default = Vec::new())]
    pub errors: Vec<InvalidField>,
    #[builder(default = None)]
    pub retry_after: Option<Duration>,
    #[builder(default = None)]
    pub suggestion: Option<Message>,
    /// When the caller may retry, as an RFC 3339 UTC time with milliseconds.
    #[builder(default = None)]
    pub retry_at: Option<Box<str>>,
    #[builder(default = None)]
    pub preview: Option<Vec<PreviewItem>>,
    #[builder(default = None)]
    pub proposal: Option<Value>,
    #[builder(default = None)]
    pub removed: Option<Vec<Value>>,
    #[builder(default = None)]
    pub challenge: Option<Redacted>,
    #[builder(default = None)]
    pub reason: Option<Box<str>>,
    /// Marks a specific refusal variant when one `code` serves several sentences.
    #[builder(default = None)]
    pub message_code: Option<Box<str>>,
}

/// The JSON body of a problem response.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProblemDocument {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub status: u16,
    pub code: String,
    pub detail: String,
    #[serde(flatten)]
    #[builder(default = Map::new(), setter(skip))]
    members: Map<String, Value>,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<InvalidFieldDocument>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<u8>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub suggestion: Option<Box<str>>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = DateTime, nullable = false)]
    pub retry_at: Option<Box<str>>,
    /// An explicitly empty confirmation preview is represented by `[]`.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub preview: Option<Vec<PreviewDocumentItem>>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub proposal: Option<Value>,
    /// Removed text items `{field, kind, count, line}`, sent only with `validation.failed`.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub removed: Option<Vec<Value>>,
    /// A signed fresh sign-in challenge, when the action needs one.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    pub challenge: Option<Redacted>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub reason: Option<Box<str>>,
    /// Marks a specific refusal variant when one `code` serves several sentences.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub message_code: Option<Box<str>>,
}

/// The JSON members for one invalid input field.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InvalidFieldDocument {
    pub field: String,
    pub code: String,
    pub detail: String,
}

impl PreviewItem {
    pub fn english(&self) -> PreviewDocumentItem {
        self.document(&Locale::ENGLISH)
    }

    fn document(&self, locale: &Locale) -> PreviewDocumentItem {
        let render = |message: &Message| message.render(locale).unwrap_or_default();
        match self {
            Self::Line(line) => PreviewDocumentItem::Line(render(line)),
            Self::Record(record) => PreviewDocumentItem::Record(record.clone()),
            Self::Worded { record, words } => {
                let mut record = record.clone();
                for (name, value) in words {
                    let rendered = match value {
                        PreviewWords::Line(message) => Value::String(render(message)),
                        PreviewWords::Lines(lines) => Value::Array(
                            lines
                                .iter()
                                .map(|line| Value::String(render(line)))
                                .collect(),
                        ),
                    };
                    record.insert((*name).to_owned(), rendered);
                }
                PreviewDocumentItem::Record(record)
            }
        }
    }
}

impl InvalidField {
    pub fn english(&self) -> InvalidFieldDocument {
        InvalidFieldDocument {
            field: self.field.clone(),
            code: self.code.clone(),
            detail: self.detail.english(),
        }
    }
}

impl Problem {
    /// Builds the RFC 9457 response body in English with the router's exit-code policy.
    pub fn document(&self, exit_codes: ExitCodes) -> ProblemDocument {
        self.worded(exit_codes, &Locale::ENGLISH, self.code.title.into())
    }

    /// `document` in `locale`, in English where that language lacks the words.
    pub fn document_in(
        &self,
        exit_codes: ExitCodes,
        catalogs: &Catalogs,
        locale: &Locale,
    ) -> ProblemDocument {
        self.worded(exit_codes, locale, self.title(catalogs, locale))
    }

    fn title(&self, catalogs: &Catalogs, locale: &Locale) -> String {
        if *locale == Locale::ENGLISH {
            return self.code.title.into();
        }
        let id = lorebay_messages::message_id(self.code.code);
        catalogs.title(&id, locale).unwrap_or_else(|| {
            tracing::warn!(
                code = self.code.code,
                "a problem code has no title in a locale"
            );
            self.code.title.into()
        })
    }

    fn worded(&self, exit_codes: ExitCodes, locale: &Locale, title: String) -> ProblemDocument {
        let render = |detail: &Message| detail.render(locale).unwrap_or_else(|| title.clone());
        ProblemDocument {
            kind: ABOUT_BLANK.into(),
            status: self.code.status,
            code: self.code.code.into(),
            detail: render(&self.detail),
            members: self.members.as_map().clone(),
            suggestion: self
                .suggestion
                .as_ref()
                .and_then(|suggestion| suggestion.render(locale))
                .map(String::into_boxed_str),
            retry_at: self.retry_at.clone(),
            preview: self
                .preview
                .as_ref()
                .map(|items| items.iter().map(|item| item.document(locale)).collect()),
            proposal: self.proposal.clone(),
            removed: self.removed.clone(),
            challenge: self.challenge.clone(),
            reason: self.reason.clone(),
            message_code: self.message_code.clone(),
            errors: self
                .errors
                .iter()
                .map(|error| InvalidFieldDocument {
                    field: error.field.clone(),
                    code: error.code.clone(),
                    detail: render(&error.detail),
                })
                .collect(),
            exit_code: match exit_codes {
                ExitCodes::Include => Some(self.code.exit_code),
                ExitCodes::Omit => None,
            },
            title,
        }
    }
}
