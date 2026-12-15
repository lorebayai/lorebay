use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

/// The result class of a Web API write.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WriteOutcome {
    Done,
    PartlyDone,
    Waiting,
}

/// A write answer carrying only its outcome.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OutcomeResponse {
    pub outcome: WriteOutcome,
}

/// A write's outcome beside the returned record's fields.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteResult<T> {
    pub outcome: WriteOutcome,
    #[serde(flatten)]
    pub result: T,
}

impl OutcomeResponse {
    pub const fn done() -> Self {
        Self {
            outcome: WriteOutcome::Done,
        }
    }
}

impl<T> WriteResult<T> {
    pub const fn done(result: T) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            result,
        }
    }
}
