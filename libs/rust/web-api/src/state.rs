use lorebay_types::Parts;

/// What the core Web API routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct ApiState {}

pub fn state(_parts: &Parts) -> ApiState {
    ApiState::default()
}
