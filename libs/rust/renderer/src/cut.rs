use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// How much a rendition shows of the whole, where it shows less.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Cut {
    pub shown: u64,
    pub total: u64,
    pub unit: CutUnit,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CutUnit {
    Bytes,
    Lines,
    Rows,
}

/// A count of bytes, or an offset in them, as a `u64`.
pub(crate) fn count(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}
