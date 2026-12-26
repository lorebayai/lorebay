use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group};
use typed_builder::TypedBuilder;

use super::{Settings, half_in_seconds};
use crate::AgentSignInTimers;

/// The `agents` keys auth reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AgentsConfig {
    /// Live agent sign-ins per account per tenant, 1 to 1,000; 25 by default.
    pub sign_ins_per_person: Option<i64>,
    /// How long an unused agent sign-in lasts, `2s` to `3650d`; `90d` by default.
    pub disconnect_unused_after: Option<DurationText>,
    /// When an unused agent sign-in is flagged, `1s` to `3650d` and below `disconnect_unused_after`; half of it by default.
    pub flag_unused_after: Option<DurationText>,
    /// New agent sign-in starts per account per fixed hour, 1 to 1,000; 20 by default.
    pub sign_in_starts_per_hour: Option<i64>,
    /// Chats one sign-in keeps an agent for, 8 to 10,000; 128 by default.
    pub chats_per_sign_in: Option<i64>,
    /// How long an ended sign-in is listed and gives its reason, `1s` to `history.advanced.ended_sign_ins`, which is the default.
    pub ended_shown_for: Option<DurationText>,
    /// How long an app that never had a sign-in stays registered, `1s` to `3650d`; `7d` by default.
    pub unused_app_after: Option<DurationText>,
    /// Least time between saves of a sign-in's last use, `1s` to `3650d`; `1m` by default.
    pub use_saved_every: Option<DurationText>,
}

impl AgentsConfig {
    /// Checks them through the `agents` group and sets them in `settings`, returning the sign-in
    /// timers and the checked `disconnect_unused_after`, which other keys follow.
    pub fn check(
        &self,
        group: &mut Group<'_>,
        ended_sign_ins: &Checked<Duration>,
        settings: &mut Settings,
    ) -> (AgentSignInTimers, Checked<Duration>) {
        let sign_ins = group.count(
            "sign_ins_per_person",
            self.sign_ins_per_person,
            DEFAULT_SIGN_INS_PER_PERSON.get(),
            PER_PERSON_RANGE,
        );
        let disconnect = group.duration(
            "disconnect_unused_after",
            self.disconnect_unused_after.as_ref(),
            DEFAULT_DISCONNECT_UNUSED_AFTER,
            DISCONNECT_RANGE,
        );
        let mut advanced = group.group("advanced");
        let flag = advanced.duration(
            "flag_unused_after",
            self.flag_unused_after.as_ref(),
            half_in_seconds(disconnect.value),
            DURATION_RANGE,
        );
        advanced.less_than(&flag, &disconnect);
        let starts = advanced.count(
            "sign_in_starts_per_hour",
            self.sign_in_starts_per_hour,
            DEFAULT_SIGN_IN_STARTS_PER_HOUR.get(),
            PER_PERSON_RANGE,
        );
        let chats = advanced.count(
            "chats_per_sign_in",
            self.chats_per_sign_in,
            DEFAULT_CHATS_PER_SIGN_IN,
            CHATS_RANGE,
        );
        let shown = advanced.duration(
            "ended_shown_for",
            self.ended_shown_for.as_ref(),
            ended_sign_ins.value,
            DURATION_RANGE,
        );
        advanced.at_most(&shown, ended_sign_ins);
        settings.agent_sign_in_limit = sign_ins.value;
        settings.agent_sign_in_rate_limit =
            NonZeroU32::new(starts.value).unwrap_or(DEFAULT_SIGN_IN_STARTS_PER_HOUR);
        settings.chats_per_sign_in = chats.value;
        self.check_upkeep(&mut advanced, settings);
        let timers = AgentSignInTimers::builder()
            .unused(flag.value)
            .disconnect(disconnect.value)
            .ended_shown_for(shown.value)
            .build();
        (timers, disconnect)
    }

    /// The keys on forgetting unused apps and saving a last use.
    fn check_upkeep(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        settings.oauth_client_unused = advanced
            .duration(
                "unused_app_after",
                self.unused_app_after.as_ref(),
                settings.oauth_client_unused,
                DURATION_RANGE,
            )
            .value;
        settings.agent_use_saved_every = advanced
            .duration(
                "use_saved_every",
                self.use_saved_every.as_ref(),
                settings.agent_use_saved_every,
                DURATION_RANGE,
            )
            .value;
    }
}

pub(crate) const DEFAULT_AGENT_USE_SAVED_EVERY: Duration = Duration::from_secs(60);
pub(crate) const DEFAULT_CHATS_PER_SIGN_IN: u64 = 128;
pub(crate) const DEFAULT_OAUTH_CLIENT_UNUSED: Duration = Duration::from_secs(7 * 86_400);
pub(crate) const DEFAULT_SIGN_INS_PER_PERSON: NonZeroU32 = NonZeroU32::MIN.saturating_add(24);
pub(crate) const DEFAULT_SIGN_IN_STARTS_PER_HOUR: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
const DEFAULT_DISCONNECT_UNUSED_AFTER: Duration = Duration::from_secs(90 * 86_400);
const DISCONNECT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(2)..=Duration::from_secs(3650 * 86_400);
const PER_PERSON_RANGE: RangeInclusive<u32> = 1..=1_000;
const CHATS_RANGE: RangeInclusive<u64> = 8..=10_000;
