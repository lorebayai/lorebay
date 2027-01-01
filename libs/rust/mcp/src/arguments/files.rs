use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;

use lorebay_core::{
    AgentFileName, AgentFileRole, AgentFileSummary, AgentFileText, LinkAddress, LinkAudience,
    LinkRole, LinkText, NewAgentFile, NewAgentFileLink, NewAgentFileStore, NewLinkCapture,
    decode_task_id, parse_link_status_at,
};

use super::Arguments;
use crate::catalog::size_words;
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
    /// The store to report; `None` when the call starts a store.
    pub fn store_report(&self) -> Result<Option<String>, ToolError> {
        if !self.contains("store_id") {
            return Ok(None);
        }
        self.refuse_fields(START_FIELDS)?;
        self.string("store_id").map(Some)
    }

    /// The file a start declares; `counted` is the size of the content it came with.
    pub fn new_file(&self, counted: Option<u64>) -> Result<NewAgentFileStore, ToolError> {
        let mut required = vec!["task_id", "name"];
        if counted.is_none() {
            required.push("size");
        }
        self.require_fields(&required)?;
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
        let description = self
            .optional_string("description")
            .map(AgentFileSummary::try_from)
            .transpose()
            .map_err(|error| ToolError::agent_file_text("description", error))?;
        let capture = self.optional_bool("capture")?.unwrap_or(false);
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
            .capture(capture)
            .build();
        let size = match counted {
            Some(size) => size,
            None => self.unsigned("size")?,
        };
        Ok(NewAgentFileStore { file, size })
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
        let capture = self.link_capture()?;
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
            .capture(capture)
            .build())
    }

    fn link_capture(&self) -> Result<Option<NewLinkCapture>, ToolError> {
        let Some(value) = self.values.get("capture") else {
            return Ok(None);
        };
        let Some(object) = value.as_object() else {
            return Err(ToolError::validation_field(
                "capture",
                "invalid",
                "`capture` must be an object.",
            ));
        };
        let file_id = object
            .get("file_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::validation_field(
                    "capture.file_id",
                    "required",
                    "`capture.file_id` is required.",
                )
            })?
            .to_owned();
        let taken_at_raw = object
            .get("taken_at")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                ToolError::validation_field(
                    "capture.taken_at",
                    "required",
                    "`capture.taken_at` is required.",
                )
            })?;
        let taken_at = parse_link_status_at(taken_at_raw)
            .map_err(|error| ToolError::agent_file_text("capture.taken_at", error))?;
        Ok(Some(
            NewLinkCapture::builder()
                .file_id(file_id)
                .taken_at(taken_at)
                .build(),
        ))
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

    /// The decoded `content`, refused past `largest` bytes.
    pub fn inline_content(&self, largest: u64) -> Result<Option<Vec<u8>>, ToolError> {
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
        if bytes.len() as u64 > largest {
            return Err(ToolError::validation_field(
                "content",
                "too_large",
                &format!(
                    "Content is at most {}. Leave it out, pass size, and send the bytes to the upload address.",
                    size_words(largest)
                ),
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
    "capture",
    "content",
    "encoding",
];
