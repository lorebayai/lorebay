use std::time::Duration;

use typed_builder::TypedBuilder;

/// A child table and the columns that join its rows to the parent table.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RetentionChild {
    pub table: &'static str,
    pub foreign_key: &'static str,
    pub parent_key: &'static str,
}

/// Names a table, its age column, its window, and child tables whose rows of expired parents go first.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RetentionRule {
    pub table: &'static str,
    pub age_column: &'static str,
    pub window: Duration,
    #[builder(default = &[])]
    pub children: &'static [RetentionChild],
}
