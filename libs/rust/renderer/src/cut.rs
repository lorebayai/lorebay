use serde::Serialize;
use typed_builder::TypedBuilder;

/// How much a rendition shows of the whole, where it shows less.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Cut {
    pub(crate) shown: u64,
    pub(crate) total: u64,
    pub(crate) unit: CutUnit,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CutUnit {
    Rows,
}
