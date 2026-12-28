use lorebay_messages::{Message, Value, message};
use lorebay_types::{is_visible, shown_characters};
use sea_orm::DbErr;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::key::{KeyKind, is_key_shaped};
use crate::messages;

pub const AGENT_FILE_NAME_MAX_BYTES: usize = 255;
pub const AGENT_FILE_SUMMARY_MAX_CHARACTERS: usize = 500;
pub const LINK_ADDRESS_MAX_BYTES: usize = 2048;

#[derive(Debug, Error)]
#[non_exhaustive]
#[error("{}", self.message().english())]
pub enum AgentFileTextError {
    AddressContainsSecret,
    DotName,
    Empty,
    HiddenCharacters,
    InvalidTimestamp,
    KeyShapedName,
    NotHttpAddress,
    NulByte,
    TooManyBytes(usize),
    TooManyCharacters(crate::OverLimit),
    TooManyPeople(usize),
}

impl AgentFileTextError {
    /// The field refusal's words.
    pub fn message(&self) -> Message {
        let count = |value: usize| Value::Count(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::AddressContainsSecret => {
                message!(messages, "core-validation-failed-file-text-address-secret")
            }
            Self::DotName => message!(messages, "core-validation-failed-file-text-dot-name"),
            Self::Empty => message!(messages, "core-validation-failed-empty"),
            Self::HiddenCharacters => {
                message!(
                    messages,
                    "core-validation-failed-file-text-hidden-characters"
                )
            }
            Self::InvalidTimestamp => {
                message!(
                    messages,
                    "core-validation-failed-file-text-invalid-timestamp"
                )
            }
            Self::KeyShapedName => {
                message!(messages, "core-validation-failed-file-text-key-shaped-name")
            }
            Self::NotHttpAddress => {
                message!(messages, "core-validation-failed-file-text-not-http")
            }
            Self::NulByte => message!(messages, "core-validation-failed-nul-byte"),
            Self::TooManyBytes(max) => message!(
                messages,
                "core-validation-failed-file-text-too-many-bytes",
                max = count(*max),
            ),
            Self::TooManyCharacters(length) => message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = count(length.limit),
                actual = count(length.actual),
            ),
            Self::TooManyPeople(max) => message!(
                messages,
                "core-validation-failed-file-text-too-many-people",
                max = count(*max),
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AgentFileName {
    value: String,
}

#[derive(Clone, Debug)]
pub struct AgentFileSummary {
    value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFileText(String);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewAgentFile {
    #[builder(default = AgentFileRole::Requested)]
    pub role: AgentFileRole,
    #[builder(default = None)]
    pub text: Option<AgentFileText>,
    pub file_name: AgentFileName,
    #[builder(default = None)]
    pub summary: Option<AgentFileSummary>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentFileRole {
    #[default]
    Requested,
    Supporting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRole {
    Evidence,
    Produced,
    Used,
}

impl TryFrom<String> for AgentFileName {
    type Error = AgentFileTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || AgentFileTextError::NulByte)?;
        if value.trim().is_empty() {
            return Err(AgentFileTextError::Empty);
        }
        if value.len() > AGENT_FILE_NAME_MAX_BYTES {
            return Err(AgentFileTextError::TooManyBytes(AGENT_FILE_NAME_MAX_BYTES));
        }
        let bare = value.trim().replace(['\u{FE0E}', '\u{FE0F}'], "");
        if matches!(bare.as_str(), "." | "..") {
            return Err(AgentFileTextError::DotName);
        }
        let shown = shown_characters(value.chars());
        if shown != value || !shown.chars().any(is_visible) {
            return Err(AgentFileTextError::HiddenCharacters);
        }
        if value
            .split('/')
            .next()
            .is_some_and(|level| is_key_shaped(KeyKind::File, level))
        {
            return Err(AgentFileTextError::KeyShapedName);
        }
        Ok(Self { value })
    }
}

impl From<AgentFileName> for String {
    fn from(value: AgentFileName) -> Self {
        value.value
    }
}

impl TryFrom<String> for AgentFileSummary {
    type Error = AgentFileTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || AgentFileTextError::NulByte)?;
        if value.trim().is_empty() {
            return Err(AgentFileTextError::Empty);
        }
        if value.chars().count() > AGENT_FILE_SUMMARY_MAX_CHARACTERS {
            return Err(AgentFileTextError::TooManyCharacters(crate::OverLimit {
                actual: value.chars().count(),
                limit: AGENT_FILE_SUMMARY_MAX_CHARACTERS,
            }));
        }
        Ok(Self { value })
    }
}

impl From<AgentFileSummary> for String {
    fn from(value: AgentFileSummary) -> Self {
        value.value
    }
}

impl TryFrom<String> for AgentFileText {
    type Error = AgentFileTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || AgentFileTextError::NulByte)?;
        Ok(Self(value))
    }
}

impl From<AgentFileText> for String {
    fn from(value: AgentFileText) -> Self {
        value.0
    }
}

impl AgentFileRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Supporting => "supporting",
        }
    }
}

impl TryFrom<&str> for AgentFileRole {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, DbErr> {
        match value {
            "requested" => Ok(Self::Requested),
            "supporting" => Ok(Self::Supporting),
            _ => Err(DbErr::Type("Invalid file role".into())),
        }
    }
}

impl LinkRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Evidence => "evidence",
            Self::Produced => "produced",
            Self::Used => "used",
        }
    }
}

impl TryFrom<&str> for LinkRole {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, DbErr> {
        match value {
            "evidence" => Ok(Self::Evidence),
            "produced" => Ok(Self::Produced),
            "used" => Ok(Self::Used),
            _ => Err(DbErr::Type("Invalid link role".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_refuses_dots_and_hidden_characters() {
        for bad in [".", "..", " . ", " .. ", ".\u{fe0f}", ".\u{fe0f}."] {
            let err = AgentFileName::try_from(bad.to_owned()).unwrap_err();
            assert!(matches!(err, AgentFileTextError::DotName), "{bad:?}");
        }
        let hidden = [
            "a\u{202e}fdp.txt",
            "a\u{200b}b.txt",
            "a\u{200e}b.txt",
            "\u{feff}a.txt",
            "a\nb.txt",
            "a\u{200d}.txt",
            "\u{2800}.txt",
        ];
        for bad in hidden {
            let err = AgentFileName::try_from(bad.to_owned()).unwrap_err();
            assert!(
                matches!(err, AgentFileTextError::HiddenCharacters),
                "{bad:?}"
            );
        }
        for ok in ["report-1.txt", "تقرير.pdf", "👩\u{200d}💻.png"] {
            assert!(AgentFileName::try_from(ok.to_owned()).is_ok(), "{ok:?}");
        }
    }
}
