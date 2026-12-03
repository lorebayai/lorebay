use std::time::Duration;

use typed_builder::TypedBuilder;

/// Deletes a table's rows once their age column is older than the window.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RetentionRule {
    pub table: &'static str,
    pub age_column: &'static str,
    pub window: Duration,
}
