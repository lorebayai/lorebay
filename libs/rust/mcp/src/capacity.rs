use std::ops::RangeInclusive;

use lorebay_config::Group;
use typed_builder::TypedBuilder;

/// The `capacity` key MCP reads, as written; `check` builds the number.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// The unknown arguments a refusal names, 1 to 100; 16 by default.
    pub unknown_fields_named: Option<i64>,
}

/// The numbers MCP answers under.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct Settings {
    /// The unknown arguments one object's refusal names before it counts the rest.
    #[builder(default = DEFAULT_UNKNOWN_FIELDS_NAMED)]
    pub unknown_fields_named: usize,
}

impl CapacityConfig {
    /// Checks the key through the `capacity` group.
    pub fn check(&self, group: &mut Group<'_>) -> Settings {
        let named = group.group("advanced").count(
            "unknown_fields_named",
            self.unknown_fields_named,
            DEFAULT_UNKNOWN_FIELDS_NAMED,
            UNKNOWN_FIELDS_NAMED_RANGE,
        );
        Settings::builder()
            .unknown_fields_named(named.value)
            .build()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_UNKNOWN_FIELDS_NAMED: usize = 16;
const UNKNOWN_FIELDS_NAMED_RANGE: RangeInclusive<usize> = 1..=100;
