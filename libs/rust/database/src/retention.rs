use std::time::Duration;

use typed_builder::TypedBuilder;

/// Names a table, its age column, and the retention window for the retention job.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RetentionRule {
    pub table: &'static str,
    pub age_column: &'static str,
    pub window: Duration,
}
