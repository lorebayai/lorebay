use serde::Deserialize;
use typed_builder::TypedBuilder;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ListQuery {
    pub page_size: Option<String>,
    pub cursor: Option<String>,
}
