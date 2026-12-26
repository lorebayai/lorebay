use std::num::NonZeroUsize;

use lorebay_config::Group;
use typed_builder::TypedBuilder;

use crate::Settings;

/// The `capacity` keys Core reads, as written; `check` sets them over the defaults.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// Previews one process renders side by side, 1 to 64; 4 by default.
    pub previews_at_once: Option<i64>,
    /// Exports one process builds side by side, each of another namespace, 1 to 16; 2 by default.
    pub exports_at_once: Option<i64>,
    /// IDs in a people filter, Feed read or preview batch, 100 to 500; 100 by default.
    pub filter_ids: Option<i64>,
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group and sets them on `settings`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let previews = group.count(
            "previews_at_once",
            self.previews_at_once,
            settings.previews_at_once.get(),
            1..=PREVIEWS_AT_ONCE_MAX,
        );
        let mut advanced = group.group("advanced");
        let exports = advanced.count(
            "exports_at_once",
            self.exports_at_once,
            settings.exports_at_once.get(),
            1..=EXPORTS_AT_ONCE_MAX,
        );
        settings.filter_ids = advanced
            .count(
                "filter_ids",
                self.filter_ids,
                settings.filter_ids,
                100..=500,
            )
            .value;
        settings.previews_at_once =
            NonZeroUsize::new(previews.value).unwrap_or(settings.previews_at_once);
        settings.exports_at_once =
            NonZeroUsize::new(exports.value).unwrap_or(settings.exports_at_once);
    }
}

pub(crate) const DEFAULT_FILTER_IDS: usize = 100;

pub(crate) const DEFAULT_PREVIEWS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(3);
// Each may use 512 MB.
const PREVIEWS_AT_ONCE_MAX: usize = 64;
pub(crate) const DEFAULT_EXPORTS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
// A build holds about 25 MiB, so more would crowd out the rest of the server.
const EXPORTS_AT_ONCE_MAX: usize = 16;
