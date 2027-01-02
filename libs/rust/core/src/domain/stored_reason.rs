use std::cmp::Ordering;
use std::collections::BTreeMap;

use lorebay_messages::{Catalogs, Message, message};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;

use super::PersonRequestError;
use super::person_request_withdraw::valid_host_reason_code;
use crate::entitlements::host_reason_values;
use crate::entity::{space_goal_pursuit, space_person_request, space_task};
use crate::{HostTarget, messages};

/// A catalog message code and its storable values, saved without any rendered sentence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StoredText {
    pub(crate) code: String,
    pub(crate) values: Map<String, Value>,
}

impl StoredText {
    pub(crate) fn validate(
        catalogs: &Catalogs,
        code: &str,
        words: &Message,
        field: &'static str,
    ) -> Result<Self, PersonRequestError> {
        if !valid_host_reason_code(code) {
            return Err(PersonRequestError::Validation {
                field,
                detail: message!(messages, "core-validation-failed-host-reason-code"),
            });
        }
        let values = host_reason_values(catalogs, code, words).ok_or_else(|| {
            PersonRequestError::Validation {
                field,
                detail: message!(messages, "core-validation-failed-host-message-unregistered"),
            }
        })?;
        Ok(Self {
            code: code.to_owned(),
            values,
        })
    }

    pub(crate) fn message(&self, catalogs: &Catalogs) -> Message {
        catalogs.stored(&self.code, &self.values)
    }

    pub(crate) fn from_object(
        object: &Map<String, Value>,
        code_key: &str,
        values_key: &str,
    ) -> Option<Self> {
        let code = object.get(code_key)?.as_str()?.to_owned();
        let values = object.get(values_key)?.as_object()?.clone();
        Some(Self { code, values })
    }

    pub(crate) fn canonical_key(&self) -> (String, String) {
        let sorted = canonical_json(&Value::Object(self.values.clone()));
        (self.code.clone(), sorted.to_string())
    }

    pub(crate) fn canonical_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("code".into(), Value::String(self.code.clone()));
        map.insert(
            "values".into(),
            canonical_json(&Value::Object(self.values.clone())),
        );
        Value::Object(map)
    }
}

/// Optional coded Host request fields stored in `space_person_request.host_words`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HostWordsColumn {
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) if_no_answer_text: Option<StoredText>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) meanwhile: Option<StoredText>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prompt: Option<StoredText>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<StoredText>,
}

impl HostWordsColumn {
    pub(crate) fn from_row(row: &space_person_request::Model) -> Self {
        row.host_words
            .as_ref()
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.prompt.is_none()
            && self.why.is_none()
            && self.meanwhile.is_none()
            && self.if_no_answer_text.is_none()
    }

    /// Returns `None` when every field is unset so the column stays SQL `NULL`.
    pub(crate) fn to_json(&self) -> Option<Value> {
        (!self.is_empty())
            .then(|| serde_json::to_value(self).ok())
            .flatten()
    }
}

/// A decoded request text holding the English rendering and, when coded, its code and values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DecodedText {
    pub(crate) code: Option<String>,
    pub(crate) text: String,
    pub(crate) values: Option<Map<String, Value>>,
}

impl DecodedText {
    pub(crate) fn plain(text: String) -> Self {
        Self {
            code: None,
            text,
            values: None,
        }
    }

    pub(crate) fn coded(stored: &StoredText, catalogs: &Catalogs) -> Self {
        Self {
            code: Some(stored.code.clone()),
            text: stored.message(catalogs).english(),
            values: Some(stored.values.clone()),
        }
    }

    pub(crate) fn from_pair(
        plain: Option<&str>,
        coded: Option<&StoredText>,
        catalogs: &Catalogs,
    ) -> Option<Self> {
        if let Some(coded) = coded {
            return Some(Self::coded(coded, catalogs));
        }
        plain.map(|text| Self::plain(text.to_owned()))
    }

    pub(crate) fn from_object(
        object: &Map<String, Value>,
        text_key: &str,
        (code_key, values_key): (&str, &str),
        catalogs: &Catalogs,
    ) -> Option<Self> {
        if let Some(stored) = StoredText::from_object(object, code_key, values_key) {
            return Some(Self::coded(&stored, catalogs));
        }
        object
            .get(text_key)
            .and_then(Value::as_str)
            .map(|text| Self::plain(text.to_owned()))
    }
}

/// A canonical key for comparing stored request prompts or options without English text.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum TextKey {
    Coded { code: String, values: String },
    Plain(String),
}

impl TextKey {
    pub(crate) fn from_pair(plain: Option<&str>, coded: Option<&StoredText>) -> Self {
        if let Some(coded) = coded {
            let (code, values) = coded.canonical_key();
            return Self::Coded { code, values };
        }
        Self::Plain(plain.unwrap_or_default().to_owned())
    }

    pub(crate) fn from_object(
        object: &Map<String, Value>,
        text_key: &str,
        (code_key, values_key): (&str, &str),
    ) -> Option<Self> {
        if let Some(stored) = StoredText::from_object(object, code_key, values_key) {
            let (code, values) = stored.canonical_key();
            return Some(Self::Coded { code, values });
        }
        object
            .get(text_key)
            .and_then(Value::as_str)
            .map(|text| Self::Plain(text.to_owned()))
    }
}

/// Recursively sorts JSON object keys for deterministic digests and comparisons across databases.
pub(crate) fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map
                .iter()
                .map(|(key, val)| (key.clone(), canonical_json(val)))
                .collect();
            let mut out = Map::with_capacity(sorted.len());
            for (key, val) in sorted {
                out.insert(key, val);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

pub(crate) fn decode_host_target_parts(
    value: &Value,
    catalogs: &Catalogs,
) -> Option<(String, String, DecodedText)> {
    let object = value.as_object()?;
    let kind = object.get("kind")?.as_str()?.to_owned();
    let id = object.get("id")?.as_str()?.to_owned();
    let title =
        DecodedText::from_object(object, "title", ("title_code", "title_values"), catalogs)?;
    Some((kind, id, title))
}

pub(crate) fn decode_host_target(value: &Value, catalogs: &Catalogs) -> Option<HostTarget> {
    let (kind, id, title) = decode_host_target_parts(value, catalogs)?;
    Some(HostTarget {
        kind,
        id,
        title: title.text,
    })
}

pub(crate) fn decode_option_item(
    value: &Value,
    catalogs: &Catalogs,
) -> Option<(String, DecodedText, bool)> {
    let object = value.as_object()?;
    let id = object.get("id")?.as_str()?.to_owned();
    let label =
        DecodedText::from_object(object, "label", ("label_code", "label_values"), catalogs)?;
    let recommended = object
        .get("recommended")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some((id, label, recommended))
}

pub(crate) fn decode_request_prompt(
    row: &space_person_request::Model,
    catalogs: &Catalogs,
) -> Option<DecodedText> {
    let host_words = HostWordsColumn::from_row(row);
    DecodedText::from_pair(row.prompt.as_deref(), host_words.prompt.as_ref(), catalogs)
}

pub(crate) fn decode_request_option(
    row: &space_person_request::Model,
    option_id: &str,
    catalogs: &Catalogs,
) -> Option<DecodedText> {
    row.options
        .as_ref()?
        .as_array()?
        .iter()
        .find(|value| value["id"].as_str() == Some(option_id))
        .and_then(|value| value.as_object())
        .and_then(|object| {
            DecodedText::from_object(object, "label", ("label_code", "label_values"), catalogs)
        })
}

pub(crate) fn decode_approval_value_item(
    value: &Value,
    catalogs: &Catalogs,
) -> Option<(DecodedText, DecodedText)> {
    let object = value.as_object()?;
    let name = DecodedText::from_object(object, "name", ("name_code", "name_values"), catalogs)?;
    let val = DecodedText::from_object(object, "value", ("value_code", "value_values"), catalogs)?;
    Some((name, val))
}

/// A person's or agent's words, or a catalog reason with its stored values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoredReason {
    Coded {
        code: String,
        values: Map<String, Value>,
    },
    Words(String),
}

impl StoredReason {
    pub(crate) fn coded(code: &str, message: Message) -> Self {
        Self::Coded {
            code: code.into(),
            values: message.values().unwrap_or_default(),
        }
    }

    pub fn message(&self, catalogs: &Catalogs) -> Message {
        match self {
            Self::Coded { code, values } => catalogs.stored(code, values),
            #[expect(
                clippy::disallowed_methods,
                reason = "Authored reasons retain the person's or agent's words"
            )]
            Self::Words(words) => Message::verbatim(words),
        }
    }

    pub(crate) fn columns(&self) -> (Option<String>, Option<String>, Option<Value>) {
        match self {
            Self::Coded { code, values } => (
                None,
                Some(code.clone()),
                Some(Value::Object(values.clone())),
            ),
            Self::Words(words) => (Some(words.clone()), None, None),
        }
    }

    pub(crate) fn from_columns(
        words: &Option<String>,
        code: &Option<String>,
        values: &Option<Value>,
    ) -> Option<Self> {
        if let Some(code) = code {
            return Some(Self::Coded {
                code: code.clone(),
                values: values.as_ref()?.as_object()?.clone(),
            });
        }
        words.clone().map(Self::Words)
    }

    pub(crate) fn task(row: &space_task::Model) -> Option<Self> {
        Self::from_columns(
            &row.state_reason,
            &row.state_reason_code,
            &row.state_reason_values,
        )
    }

    pub(crate) fn request(row: &space_person_request::Model) -> Option<Self> {
        Self::from_columns(&row.reason, &row.reason_code, &row.reason_values)
    }

    pub(crate) fn pursuit(row: &space_goal_pursuit::Model) -> Option<Self> {
        Self::from_columns(
            &row.end_reason,
            &row.end_reason_code,
            &row.end_reason_values,
        )
    }

    pub(crate) fn set_request(reason: &Self, row: &mut space_person_request::Model) {
        (row.reason, row.reason_code, row.reason_values) = reason.columns();
    }

    pub(crate) fn set_task(reason: Option<&Self>, row: &mut space_task::Model) {
        (
            row.state_reason,
            row.state_reason_code,
            row.state_reason_values,
        ) = reason.map(Self::columns).unwrap_or_default();
    }
}

impl Ord for StoredReason {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (
                Self::Coded { code, values },
                Self::Coded {
                    code: other_code,
                    values: other_values,
                },
            ) => code.cmp(other_code).then_with(|| {
                Value::Object(values.clone())
                    .to_string()
                    .cmp(&Value::Object(other_values.clone()).to_string())
            }),
            (Self::Coded { .. }, Self::Words(_)) => Ordering::Less,
            (Self::Words(_), Self::Coded { .. }) => Ordering::Greater,
            (Self::Words(words), Self::Words(other)) => words.cmp(other),
        }
    }
}

impl PartialOrd for StoredReason {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
