use lorebay_core::{
    KnowledgeChanges, KnowledgeFilters, KnowledgeTarget, NewKnowledgeEntry, PersonRequestContent,
    PersonRequestFilters, PersonRequestStatus,
};

use super::Arguments;
use crate::error::{ToolError, invalid_query};

impl Arguments {
    pub fn knowledge_filters(&self) -> Result<KnowledgeFilters, ToolError> {
        KnowledgeFilters::new(
            self.optional_string("prefix"),
            self.optional_string("keyword"),
        )
        .map_err(Into::into)
    }

    /// `None` when the call names the entry by its space and name.
    pub fn entry_id(&self) -> Result<Option<String>, ToolError> {
        if let Some(entry_id) = self.optional_string("entry_id") {
            self.refuse_fields(&["space_id", "name"])?;
            return Ok(Some(entry_id));
        }
        if !self.contains("space_id") && !self.contains("name") {
            return Err(ToolError::body_field(
                "entry_id",
                "required",
                "Provide `entry_id`, or `space_id` with `name`.",
            ));
        }
        self.require_fields(&["space_id", "name"])?;
        Ok(None)
    }

    pub fn knowledge_target(&self) -> Result<KnowledgeTarget, ToolError> {
        KnowledgeTarget::new(self.optional_string("name"), None).map_err(Into::into)
    }

    pub fn person_request_filters(&self) -> Result<PersonRequestFilters, ToolError> {
        let status = self
            .optional_string("status")
            .as_deref()
            .map(PersonRequestStatus::try_from)
            .transpose()
            .map_err(|_| invalid_query("status"))?;
        PersonRequestFilters::new(status, self.optional_string("keyword")).map_err(Into::into)
    }

    pub fn person_request(&self) -> Result<PersonRequestContent, ToolError> {
        match self.string("action")?.as_str() {
            "create" => {
                self.refuse_fields(&["target_name", "target_entry_id"])?;
                Ok(PersonRequestContent::Create(NewKnowledgeEntry::new(
                    self.string("name")?,
                    self.string("summary")?,
                    self.string("content")?,
                )?))
            }
            "change" => Ok(PersonRequestContent::Change(
                self.person_request_target()?,
                KnowledgeChanges::new(
                    self.optional_string("name"),
                    self.optional_string("summary"),
                    self.optional_string("content"),
                )?,
            )),
            "delete" => {
                self.refuse_fields(&["name", "summary", "content"])?;
                Ok(PersonRequestContent::Delete(self.person_request_target()?))
            }
            _ => Err(ToolError::body_field(
                "action",
                "invalid",
                "`action` must be one of `change`, `create`, `delete`.",
            )),
        }
    }

    fn person_request_target(&self) -> Result<KnowledgeTarget, ToolError> {
        if self.contains("target_name") == self.contains("target_entry_id") {
            return Err(ToolError::body_field(
                "target_entry_id",
                "invalid",
                "Provide exactly one of `target_name` and `target_entry_id`.",
            ));
        }
        KnowledgeTarget::new(
            self.optional_string("target_name"),
            self.optional_id("target_entry_id"),
        )
        .map_err(Into::into)
    }
}
