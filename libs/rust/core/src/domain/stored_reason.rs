use std::cmp::Ordering;

use lorebay_messages::{Catalogs, Message};
use serde_json::{Map, Value};

use crate::entity::{space_goal_pursuit, space_person_request, space_task};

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
