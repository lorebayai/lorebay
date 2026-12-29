use std::time::Duration;

use lorebay_audit::AuditRetention;
use lorebay_config::{Checked, DurationText, Group};
use lorebay_http::check_write_replay;
use lorebay_notifications::NotificationHistory;
use lorebay_storage::{DeletionLate, DeletionLateConfig, check_restore_mark_every};
use lorebay_types::Parts;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `history` section, as written: how long each record is kept. The crate
/// that deletes a record checks its key.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct History {
    /// Events and Inbox updates, `1d` or more; `90d` by default.
    pub changes: Option<DurationText>,
    /// The audit log, `1d` or more; `400d` by default.
    pub audit_log: Option<DurationText>,
    /// What catch-up shows as new, at most `changes`; the smaller of `14d` and that by default.
    pub catch_up: Option<DurationText>,
    pub advanced: HistoryAdvanced,
}

/// The `history.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct HistoryAdvanced {
    /// An `Idempotency-Key`'s outcome, `1d` to `365d`; `30d` by default.
    pub write_replay: Option<DurationText>,
    /// An email's record, `30d` or more; `90d` by default.
    pub email_records: Option<DurationText>,
    /// An ended agent sign-in, `1s` to `3650d`; `30d` by default.
    pub ended_sign_ins: Option<DurationText>,
    /// An ended or idle session, `1d` or more; `30d` by default.
    pub ended_sessions: Option<DurationText>,
    /// A device no one signs in from, `400d` or more; `400d` by default.
    pub unused_devices: Option<DurationText>,
    /// An expired setup link, `1d` or more; `30d` by default.
    pub old_setup_links: Option<DurationText>,
    /// A new update's short code, `changes` or more; the larger of `180d` and that by default.
    pub short_code_rest: Option<DurationText>,
    pub deletion_late: DeletionLateConfig,
    /// Time between restore marks, `1s` to `60s`. Defaults to `10s`.
    pub restore_mark_every: Option<DurationText>,
}

/// What the crates built from `history`, past what sits in Core's and auth's settings.
#[derive(Debug)]
pub(crate) struct BuiltHistory {
    audit: AuditRetention,
    deletion_late: DeletionLate,
    notifications: NotificationHistory,
    /// Checked, for the `agents` keys that follow it.
    pub(crate) ended_sign_ins: Checked<Duration>,
    /// Checked, for the `sign_in` keys that follow it.
    pub(crate) ended_sessions: Checked<Duration>,
    pub(crate) write_replay: Duration,
    restore_mark_every: RestoreMarkEvery,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RestoreMarkEvery(pub Duration);

impl History {
    /// Checks every key through the `history` group, setting Core's and auth's in their settings.
    pub(crate) fn check(
        &self,
        group: &mut Group<'_>,
        core: &mut lorebay_core::Settings,
        identity: &mut lorebay_auth::Settings,
    ) -> BuiltHistory {
        let changes = self.core().check(group, core);
        let audit = AuditRetention::check(self.audit_log.as_ref(), group);
        core.audit_kept = audit.0;
        let notifications = self.notifications().check(group, &changes);
        let [ended_sign_ins, ended_sessions] = self.auth().check(group, identity);
        let mut advanced = group.group("advanced");
        let write_replay = check_write_replay(self.advanced.write_replay.as_ref(), &mut advanced);
        core.write_replay = write_replay;
        let deletion_late = self.advanced.deletion_late.check(&mut advanced);
        BuiltHistory {
            audit,
            deletion_late,
            notifications,
            ended_sign_ins,
            ended_sessions,
            write_replay,
            restore_mark_every: RestoreMarkEvery(check_restore_mark_every(
                self.advanced.restore_mark_every.as_ref(),
                &mut advanced,
            )),
        }
    }

    fn auth(&self) -> lorebay_auth::HistoryConfig {
        lorebay_auth::HistoryConfig::builder()
            .ended_sign_ins(self.advanced.ended_sign_ins.clone())
            .ended_sessions(self.advanced.ended_sessions.clone())
            .unused_devices(self.advanced.unused_devices.clone())
            .old_setup_links(self.advanced.old_setup_links.clone())
            .build()
    }

    fn core(&self) -> lorebay_core::HistoryConfig {
        lorebay_core::HistoryConfig::builder()
            .changes(self.changes.clone())
            .catch_up(self.catch_up.clone())
            .build()
    }

    fn notifications(&self) -> lorebay_notifications::NotificationHistoryConfig {
        lorebay_notifications::NotificationHistoryConfig::builder()
            .email_records(self.advanced.email_records.clone())
            .short_code_rest(self.advanced.short_code_rest.clone())
            .build()
    }
}

impl BuiltHistory {
    pub(crate) fn insert_into(self, parts: &mut Parts) {
        parts.insert(self.audit);
        parts.insert(self.deletion_late);
        parts.insert(self.notifications);
        parts.insert(self.restore_mark_every);
    }
}
