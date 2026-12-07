use serde::Serialize;
use typed_builder::TypedBuilder;

/// How much a rendition shows of the whole, where it shows less.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Cut {
    pub(crate) shown: u64,
    pub(crate) total: u64,
    pub(crate) unit: CutUnit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CutUnit {
    Bytes,
    Lines,
    Rows,
}

/// A count of bytes, or an offset in them, as a `u64`.
pub(crate) fn count(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}
