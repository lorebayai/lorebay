use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;

use lorebay_core::{
    AgentFileName, AgentFileRole, AgentFileSummary, AgentFileText, INLINE_STORE_LIMIT, LinkAddress,
    LinkAudience, LinkRole, LinkText, NewAgentFile, NewAgentFileLink, NewAgentFileStore,
    decode_task_id, parse_link_status_at,
};

use super::Arguments;
use crate::error::ToolError;

impl Arguments {
    pub fn list_files_task_id(&self) -> Option<String> {
        self.optional_string("task_id").map(|id| {
            if decode_task_id(&id).is_some() {
                id
            } else {
                String::new()
            }
        })
    }

    pub fn file_version(&self) -> Option<i64> {
        self.optional_i64("v")
    }
    /// The store to report and its sent size; `None` when the call starts a store.
    pub fn store_report(&self) -> Result<Option<(String, u64)>, ToolError> {
        if !self.contains("store_id") {
            if START_FIELDS.iter().any(|name| self.contains(name)) {
                self.refuse_fields(&["sent"])?;
            } else if self.contains("sent") {
                self.require_fields(&["store_id"])?;
            }
            return Ok(None);
        }
        self.refuse_fields(START_FIELDS)?;
        self.require_fields(&["sent"])?;
        Ok(Some((self.string("store_id")?, self.unsigned("sent")?)))
    }

    pub fn new_file(&self) -> Result<NewAgentFileStore, ToolError> {
        self.require_fields(&["task_id", "name", "description", "size"])?;
        let role = match self.optional_string("role").as_deref() {
            None => AgentFileRole::default(),
            Some(role) => AgentFileRole::try_from(role).map_err(|_| {
                ToolError::validation_field(
                    "role",
                    "invalid",
                    "`role` must be one of `requested`, `supporting`.",
                )
            })?,
        };
        let name = AgentFileName::try_from(self.string("name")?)
            .map_err(|error| ToolError::agent_file_text("name", error))?;
        let description = AgentFileSummary::try_from(self.string("description")?)
            .map_err(|error| ToolError::agent_file_text("description", error))?;
        let file = NewAgentFile::builder()
            .role(role)
            .text(
                self.optional_string("text")
                    .map(AgentFileText::try_from)
                    .transpose()
                    .map_err(|error| ToolError::agent_file_text("text", error))?,
            )
            .file_name(name)
            .summary(description)
            .build();
        Ok(NewAgentFileStore {
            file,
            size: self.unsigned("size")?,
        })
    }

    pub fn new_link(&self) -> Result<NewAgentFileLink, ToolError> {
        self.require_fields(&["task_id", "address"])?;
        let address = LinkAddress::try_from(self.string("address")?)
            .map_err(|error| ToolError::agent_file_text("address", error))?;
        let source = self.optional_link_text("source")?;
        let source_kind = self.optional_link_text("source_kind")?;
        let title = self.optional_link_text("title")?;
        let summary = self
            .optional_string("summary")
            .map(AgentFileSummary::try_from)
            .transpose()
            .map_err(|error| ToolError::agent_file_text("summary", error))?;
        let role = match self.optional_string("role").as_deref() {
            None => None,
            Some(role) => Some(LinkRole::try_from(role).map_err(|_| {
                ToolError::validation_field(
                    "role",
                    "invalid",
                    "`role` must be one of `produced`, `used`, `evidence`.",
                )
            })?),
        };
        let version = self.optional_link_text("version")?;
        let status = self.optional_link_text("status")?;
        let status_at = self
            .optional_string("status_at")
            .as_deref()
            .map(parse_link_status_at)
            .transpose()
            .map_err(|error| ToolError::agent_file_text("status_at", error))?;
        let audience = self.link_audience()?;
        Ok(NewAgentFileLink::builder()
            .address(address)
            .source(source)
            .source_kind(source_kind)
            .title(title)
            .summary(summary)
            .role(role)
            .version(version)
            .status(status)
            .status_at(status_at)
            .audience(audience)
            .build())
    }

    fn optional_link_text(&self, field: &'static str) -> Result<Option<LinkText>, ToolError> {
        self.optional_string(field)
            .map(LinkText::try_from)
            .transpose()
            .map_err(|error| ToolError::agent_file_text(field, error))
    }

    fn link_audience(&self) -> Result<Option<LinkAudience>, ToolError> {
        let Some(value) = self.values.get("audience") else {
            return Ok(None);
        };
        let Some(object) = value.as_object() else {
            return Err(ToolError::validation_field(
                "audience",
                "invalid",
                "`audience` must be an object.",
            ));
        };
        let kind = object.get("kind").and_then(Value::as_str).ok_or_else(|| {
            ToolError::validation_field("audience", "invalid", "`audience.kind` is required.")
        })?;
        if kind == "people" {
            let Some(people) = object.get("people").and_then(Value::as_array) else {
                return Err(ToolError::validation_field(
                    "audience",
                    "required",
                    "`people` is required when `kind` is `people`.",
                ));
            };
            let names = people
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_owned).ok_or_else(|| {
                        ToolError::validation_field(
                            "audience",
                            "invalid",
                            "`audience.people` entries must be strings.",
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            return LinkAudience::people(names)
                .map(Some)
                .map_err(|error| ToolError::agent_file_text("audience", error));
        }
        if object.contains_key("people") {
            return Err(ToolError::validation_field(
                "audience",
                "invalid",
                "`people` is only allowed when `kind` is `people`.",
            ));
        }
        match kind {
            "space" => Ok(Some(LinkAudience::Space)),
            "org" => Ok(Some(LinkAudience::Org)),
            "restricted" => Ok(Some(LinkAudience::Restricted)),
            "unknown" => Ok(Some(LinkAudience::Unknown)),
            _ => Err(ToolError::validation_field(
                "audience",
                "invalid",
                "`audience.kind` must be one of `space`, `org`, `people`, `restricted`, `unknown`.",
            )),
        }
    }

    pub fn inline_content(&self, size: u64) -> Result<Option<Vec<u8>>, ToolError> {
        let content = self.optional_string("content");
        let bytes = match (content, self.optional_string("encoding").as_deref()) {
            (None, None) => return Ok(None),
            (Some(content), Some("utf-8")) => content.into_bytes(),
            (Some(content), Some("base64")) => BASE64_STANDARD.decode(content).map_err(|_| {
                ToolError::validation_field("content", "invalid", "Expected base64 bytes.")
            })?,
            (None, Some(_)) => {
                return Err(ToolError::validation_field(
                    "content",
                    "required",
                    "Content is required with encoding.",
                ));
            }
            (Some(_), None) => {
                return Err(ToolError::validation_field(
                    "encoding",
                    "required",
                    "Encoding is required with content.",
                ));
            }
            (Some(_), Some(_)) => {
                return Err(ToolError::validation_field(
                    "encoding",
                    "invalid",
                    "Expected utf-8 or base64.",
                ));
            }
        };
        if bytes.len() as u64 > INLINE_STORE_LIMIT {
            return Err(ToolError::validation_field(
                "content",
                "too_large",
                "Content is at most 1 MiB. Leave it out and send the bytes to the upload address.",
            ));
        }
        if bytes.len() as u64 != size {
            return Err(ToolError::validation_field(
                "content",
                "invalid",
                "Decoded content must match size.",
            ));
        }
        Ok(Some(bytes))
    }
}

const START_FIELDS: &[&str] = &[
    "task_id",
    "name",
    "description",
    "size",
    "role",
    "text",
    "content",
    "encoding",
];
