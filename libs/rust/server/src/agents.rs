use lorebay_config::DurationText;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `agents` section, as written; the crate that reads a key checks it.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Agents {
    /// The writes one agent makes in a minute before it must wait, 1 to 10,000; 60 by default.
    pub writes_per_minute: Option<i64>,
    /// Live agent sign-ins per account per tenant, 1 to 1,000; 25 by default.
    pub sign_ins_per_person: Option<i64>,
    /// How long an unused agent sign-in lasts, `2s` to `3650d`; `90d` by default.
    pub disconnect_unused_after: Option<DurationText>,
    pub advanced: AgentsAdvanced,
}

/// The `agents.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AgentsAdvanced {
    /// When an unused sign-in is flagged, below `disconnect_unused_after`; half of it by default.
    pub flag_unused_after: Option<DurationText>,
    /// New agent sign-in starts per account per fixed hour, 1 to 1,000; 20 by default.
    pub sign_in_starts_per_hour: Option<i64>,
    /// Chats one sign-in keeps an agent for, 8 to 10,000; 128 by default.
    pub chats_per_sign_in: Option<i64>,
    /// How long an ended sign-in is listed, at most `history.advanced.ended_sign_ins`; the same by default.
    pub ended_shown_for: Option<DurationText>,
    /// How long an app that never had a sign-in stays registered, `1s` to `3650d`; `7d` by default.
    pub unused_app_after: Option<DurationText>,
    /// Least time between saves of a sign-in's last use, `1s` to `3650d`; `1m` by default.
    pub use_saved_every: Option<DurationText>,
    /// The tasks a session start picks its list from, 10 to 1,000; 200 by default.
    pub start_tasks_considered: Option<i64>,
    /// The waiting requests an agent's list picks from, 10 to 1,000; 100 by default.
    pub waiting_considered: Option<i64>,
    /// The characters of checkpoints a task read with its outline gives an agent, 2,000 to 100,000; 20,000 by default.
    pub checkpoint_preview: Option<i64>,
}

impl Agents {
    /// The keys auth reads.
    pub(crate) fn auth(&self) -> lorebay_auth::AgentsConfig {
        let advanced = &self.advanced;
        lorebay_auth::AgentsConfig::builder()
            .sign_ins_per_person(self.sign_ins_per_person)
            .disconnect_unused_after(self.disconnect_unused_after.clone())
            .flag_unused_after(advanced.flag_unused_after.clone())
            .sign_in_starts_per_hour(advanced.sign_in_starts_per_hour)
            .chats_per_sign_in(advanced.chats_per_sign_in)
            .ended_shown_for(advanced.ended_shown_for.clone())
            .unused_app_after(advanced.unused_app_after.clone())
            .use_saved_every(advanced.use_saved_every.clone())
            .build()
    }

    /// The keys Core reads.
    pub(crate) fn core(&self) -> lorebay_core::AgentsConfig {
        let advanced = &self.advanced;
        lorebay_core::AgentsConfig::builder()
            .writes_per_minute(self.writes_per_minute)
            .start_tasks_considered(advanced.start_tasks_considered)
            .waiting_considered(advanced.waiting_considered)
            .checkpoint_preview(advanced.checkpoint_preview)
            .build()
    }
}
