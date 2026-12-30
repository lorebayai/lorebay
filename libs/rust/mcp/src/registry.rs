use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Result, bail};
use rmcp::model::{Tool, ToolAnnotations};

use lorebay_core::{LibrarySettings, TenantKind};
use lorebay_types::{Released, Surface};

use crate::catalog::{ToolName, core_tools};
use crate::{McpTool, Settings};

#[derive(Clone, Debug)]
pub(crate) enum ToolHandler {
    Core(ToolName),
    Host(McpTool),
}

#[derive(Clone, Debug)]
pub(crate) struct RegisteredTool {
    pub definition: Tool,
    pub personal_definition: Option<Tool>,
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
    unknown_fields_named: usize,
}

impl ToolRegistry {
    pub(crate) fn new(
        host_tools: Vec<McpTool>,
        settings: &LibrarySettings,
        numbers: Settings,
    ) -> Result<Self> {
        let mut names = HashSet::new();
        let mut tools = Vec::new();
        for (name, mut definition) in core_tools(settings) {
            selectors(&mut definition);
            names.insert(definition.name.to_string());
            tools.push(RegisteredTool {
                definition,
                personal_definition: None,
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
            let mut definition = Tool::new(
                tool.name.clone(),
                tool.description.clone(),
                Arc::new(tool.input_schema.clone()),
            );
            let mut personal_definition =
                tool.personal_listing
                    .clone()
                    .map(|(description, input_schema)| {
                        Tool::new(tool.name.clone(), description, Arc::new(input_schema))
                    });
            if tool.read_only {
                let annotations = ToolAnnotations::new().read_only(true);
                definition = definition.with_annotations(annotations.clone());
                if let Some(personal) = personal_definition.as_mut() {
                    *personal = personal.clone().with_annotations(annotations);
                }
            }
            tools.push(RegisteredTool {
                definition,
                personal_definition,
                handler: ToolHandler::Host(tool),
            });
        }
        for tool in &mut tools {
            selectors(&mut tool.definition);
            if let Some(definition) = &mut tool.personal_definition {
                selectors(definition);
            }
        }
        Ok(Self {
            tools,
            unknown_fields_named: numbers.unknown_fields_named,
        })
    }

    pub(crate) fn unknown_fields_named(&self) -> usize {
        self.unknown_fields_named
    }

    pub(crate) fn find(&self, name: &str) -> Option<&RegisteredTool> {
        self.tools.iter().find(|tool| tool.definition.name == name)
    }

    pub(crate) fn listed(&self, released: &Released, tenant_kind: Option<TenantKind>) -> Vec<Tool> {
        self.tools
            .iter()
            .filter(|tool| {
                tool.surface()
                    .is_none_or(|surface| released.contains(surface))
            })
            .map(|tool| match tenant_kind {
                Some(TenantKind::Personal) => tool
                    .personal_definition
                    .as_ref()
                    .unwrap_or(&tool.definition)
                    .clone(),
                _ => tool.definition.clone(),
            })
            .collect()
    }

    pub(crate) fn described(&self, released: &Released) -> Vec<serde_json::Value> {
        self.tools
            .iter()
            .map(|tool| {
                let surface = tool.surface().map(|surface| surface.0);
                let enabled = tool
                    .surface()
                    .is_none_or(|surface| released.contains(surface));
                serde_json::json!({
                    "tool": tool.definition,
                    "surface": surface,
                    "enabled": enabled,
                })
            })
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

fn selectors(tool: &mut Tool) {
    let schema = Arc::make_mut(&mut tool.input_schema);
    if let Some(properties) = schema
        .get_mut("properties")
        .and_then(serde_json::Value::as_object_mut)
    {
        properties.insert("agent_id".into(),serde_json::json!({"type":"string","format":"uuid","description":"The carried agent acting for this call."}));
        properties.insert("session_id".into(),serde_json::json!({"type":"string","description":"The caller's session binding key; omitted for the connection's session."}));
    }
}
