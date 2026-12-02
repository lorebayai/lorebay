use lorebay_types::Parts;

/// What the preview routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct RendererState {}

pub fn state(_parts: &Parts) -> RendererState {
    RendererState::default()
}
