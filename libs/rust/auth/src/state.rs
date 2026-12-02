use lorebay_types::Parts;

/// What the auth routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct AuthState {}

pub fn state(_parts: &Parts) -> AuthState {
    AuthState::default()
}
