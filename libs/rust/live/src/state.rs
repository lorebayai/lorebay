use lorebay_types::Parts;

/// What the live stream routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct LiveState {}

pub fn state(_parts: &Parts) -> LiveState {
    LiveState::default()
}
