use lorebay_types::Parts;

/// What the Inbox and notification routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct NotificationsState {}

pub fn state(_parts: &Parts) -> NotificationsState {
    NotificationsState::default()
}
