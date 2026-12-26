use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, LONGEST_KEPT};
use typed_builder::TypedBuilder;

use super::Settings;

/// The `history` keys auth reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct HistoryConfig {
    /// How long an ended agent sign-in is kept, `1s` to `3650d`; `30d` by default.
    pub ended_sign_ins: Option<DurationText>,
    /// How long an ended or idle session is kept, `1d` or more; `30d` by default.
    pub ended_sessions: Option<DurationText>,
    /// How long a device no one signs in from is kept, `400d` or more; `400d` by default.
    pub unused_devices: Option<DurationText>,
    /// How long an expired setup link is kept, `1d` or more; `30d` by default.
    pub old_setup_links: Option<DurationText>,
}

impl HistoryConfig {
    /// Checks them through the `history` group and sets them in `settings`, returning the checked
    /// `ended_sign_ins` and `ended_sessions`, which other keys follow.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) -> [Checked<Duration>; 2] {
        let mut advanced = group.group("advanced");
        let ended_sign_ins = advanced.duration(
            "ended_sign_ins",
            self.ended_sign_ins.as_ref(),
            settings.ended_sign_ins,
            DURATION_RANGE,
        );
        let sessions = advanced.duration(
            "ended_sessions",
            self.ended_sessions.as_ref(),
            settings.ended_sessions,
            DAY..,
        );
        let devices = advanced.duration(
            "unused_devices",
            self.unused_devices.as_ref(),
            settings.unused_devices,
            DEFAULT_UNUSED_DEVICES..,
        );
        let links = advanced.duration(
            "old_setup_links",
            self.old_setup_links.as_ref(),
            settings.old_setup_links,
            DAY..,
        );
        settings.ended_sign_ins = ended_sign_ins.value;
        settings.ended_sessions = sessions.value.min(LONGEST_KEPT);
        settings.unused_devices = devices.value.min(LONGEST_KEPT);
        settings.old_setup_links = links.value.min(LONGEST_KEPT);
        [ended_sign_ins, sessions]
    }
}

pub(crate) const DEFAULT_ENDED_SESSIONS: Duration = Duration::from_secs(30 * 86_400);
pub(crate) const DEFAULT_ENDED_SIGN_INS: Duration = Duration::from_secs(30 * 86_400);
pub(crate) const DEFAULT_OLD_SETUP_LINKS: Duration = Duration::from_secs(30 * 86_400);
pub(crate) const DEFAULT_UNUSED_DEVICES: Duration = Duration::from_secs(400 * 86_400);
const DAY: Duration = Duration::from_secs(86_400);
