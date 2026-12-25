use lorebay_core::McpTarget;
use lorebay_types::Bases;

use super::mcp_resource;

/// The namespace slug and canonical ID an MCP address names, whether or not one holds it.
pub(crate) fn resource_target(bases: &Bases, resource: &str) -> Option<McpTarget> {
    let rest = resource
        .strip_prefix(&mcp_resource(bases))?
        .strip_prefix('/')?;
    let (slug, id) = rest.split_once('/')?;
    McpTarget::parse(slug, id)
}
