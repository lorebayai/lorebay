use lorebay_types::Parts;

/// What the MCP routes' handlers share.
#[derive(Clone, Debug, Default)]
pub struct McpState {}

pub fn state(_parts: &Parts) -> McpState {
    McpState::default()
}
