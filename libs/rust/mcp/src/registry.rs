use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Result, bail};
use rmcp::model::Tool;

use lorebay_types::{Released, Surface};

use crate::McpTool;
use crate::catalog::{ToolName, core_tools};

#[derive(Clone, Debug)]
pub(crate) enum ToolHandler {
    Core(ToolName),
    Host(McpTool),
}

#[derive(Clone, Debug)]
pub(crate) struct RegisteredTool {
    pub definition: Tool,
    pub handler: ToolHandler,
}

impl RegisteredTool {
    pub(crate) fn surface(&self) -> Option<Surface> {
        match &self.handler {
            ToolHandler::Core(_) => None,
            ToolHandler::Host(tool) => tool.surface,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ToolRegistry {
    tools: Vec<RegisteredTool>,
}

impl ToolRegistry {
    pub(crate) fn new(host_tools: Vec<McpTool>) -> Result<Self> {
        let mut names = HashSet::new();
        let mut tools = Vec::new();
        for (name, definition) in core_tools() {
            names.insert(definition.name.to_string());
            tools.push(RegisteredTool {
                definition,
                handler: ToolHandler::Core(name),
            });
        }
        for tool in host_tools {
            if !names.insert(tool.name.clone()) {
                bail!("MCP tool {} is registered more than once", tool.name);
            }
            if !has_prefix(&tool.name) {
                bail!(
                    "MCP tool {} needs its host's prefix, a lowercase word and an underscore, such as ref_list_reviews",
                    tool.name
                );
            }
            let definition = Tool::new(
                tool.name.clone(),
                tool.description.clone(),
                Arc::new(tool.input_schema.clone()),
            );
            tools.push(RegisteredTool {
                definition,
                handler: ToolHandler::Host(tool),
            });
        }
        Ok(Self { tools })
    }

    pub(crate) fn find(&self, name: &str) -> Option<&RegisteredTool> {
        self.tools.iter().find(|tool| tool.definition.name == name)
    }

    pub(crate) fn listed(&self, released: &Released) -> Vec<Tool> {
        self.tools
            .iter()
            .filter(|tool| {
                tool.surface()
                    .is_none_or(|surface| released.contains(surface))
            })
            .map(|tool| tool.definition.clone())
            .collect()
    }
}

fn has_prefix(name: &str) -> bool {
    name.split_once('_').is_some_and(|(prefix, rest)| {
        !prefix.is_empty()
            && prefix.bytes().all(|byte| byte.is_ascii_lowercase())
            && !rest.is_empty()
    })
}
