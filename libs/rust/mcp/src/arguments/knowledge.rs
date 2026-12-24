use lorebay_core::{
    FORBIDDEN_PERSONAL_CONTEXT_SELECTORS, KnowledgeChanges, KnowledgeError, KnowledgeFilters,
    KnowledgeTarget, NewKnowledgeEntry, PersonRequestContent, PersonRequestFilters,
    PersonRequestStatus, ProposePersonalContextInput, SetPersonalContextInput,
    VersionedKnowledgeTarget,
};

use super::Arguments;
use crate::error::ToolError;

impl Arguments {
    pub fn knowledge_filters(&self) -> Result<KnowledgeFilters, ToolError> {
        let prefix = self.optional_string("prefix");
        let keyword = self.optional_string("keyword");
        let field = if prefix.is_some() && keyword.is_none() {
            "prefix"
        } else {
            "keyword"
        };
        KnowledgeFilters::new(prefix, keyword).map_err(|error| match error {
            KnowledgeError::InvalidFilter => {
                ToolError::validation_field(field, "invalid", &error.to_string())
            }
            error => error.into(),
        })
    }

    /// `None` when the call names the entry by its space and name.
    pub fn entry_id(&self) -> Result<Option<String>, ToolError> {
        if let Some(entry_id) = self.optional_string("entry_id") {
            self.refuse_fields(&["space_id", "path"])?;
            return Ok(Some(entry_id));
        }
        if !self.contains("path") {
            if self.contains("space_id") {
                return Err(ToolError::validation_field(
                    "path",
                    "required",
                    "`path` is required.",
                ));
            }
            return Err(ToolError::validation_field(
                "entry_id",
                "required",
                "Provide `entry_id`, or `path` (with `space_id` if you have more than one space).",
            ));
        }
        Ok(None)
    }

    pub fn knowledge_target(&self) -> Result<KnowledgeTarget, ToolError> {
        KnowledgeTarget::new(self.optional_string("path"), None).map_err(Into::into)
    }

    pub fn person_request_filters(&self) -> Result<PersonRequestFilters, ToolError> {
        let status = self
            .optional_string("status")
            .as_deref()
            .map(PersonRequestStatus::try_from)
            .transpose()
            .map_err(|_| {
                ToolError::validation_field(
                    "status",
                    "invalid",
                    "`status` must be one of `pending`, `resolved`.",
                )
            })?;
        PersonRequestFilters::new(status, self.optional_string("keyword")).map_err(Into::into)
    }

    pub fn person_request(&self) -> Result<PersonRequestContent, ToolError> {
        let rationale = Some(self.string("rationale")?);
        match self.string("action")?.as_str() {
            "create" => {
                self.refuse_fields(&["target_path", "target_entry_id", "version", "rule"])?;
                Ok(PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        self.string("path")?,
                        self.optional_string("name"),
                        self.string("summary")?,
                        self.string("content")?,
                    )?,
                    rationale,
                })
            }
            "change" => Ok(PersonRequestContent::Change {
                target: self.person_request_target()?,
                changes: KnowledgeChanges::new(
                    self.optional_string("path"),
                    self.display_name_change(),
                    self.optional_string("summary"),
                    self.optional_string("content"),
                    self.optional_bool("rule")?,
                )?,
                rationale,
            }),
            "delete" => {
                self.refuse_fields(&["path", "name", "summary", "content", "rule"])?;
                Ok(PersonRequestContent::Delete {
                    target: self.person_request_target()?,
                    rationale,
                })
            }
            _ => Err(ToolError::validation_field(
                "action",
                "invalid",
                "`action` must be one of `change`, `create`, `delete`.",
            )),
        }
    }

    pub fn display_name_change(&self) -> lorebay_core::DisplayNameChange {
        match self.values.get("name") {
            None => lorebay_core::DisplayNameChange::Keep,
            Some(serde_json::Value::Null) => lorebay_core::DisplayNameChange::Clear,
            Some(value) => value
                .as_str()
                .map_or(lorebay_core::DisplayNameChange::Keep, |name| {
                    lorebay_core::DisplayNameChange::Set(name.to_owned())
                }),
        }
    }

    fn person_request_target(&self) -> Result<VersionedKnowledgeTarget, ToolError> {
        if self.contains("target_path") == self.contains("target_entry_id") {
            return Err(ToolError::validation_field(
                "target_entry_id",
                "invalid",
                "Provide exactly one of `target_path` and `target_entry_id`.",
            ));
        }
        let version = self.optional_i64("version").ok_or_else(|| {
            ToolError::validation_field("version", "required", "`version` is required.")
        })?;
        VersionedKnowledgeTarget::new(
            KnowledgeTarget::new(
                self.optional_string("target_path"),
                self.optional_id("target_entry_id"),
            )?,
            version,
        )
        .map_err(Into::into)
    }

    pub fn personal_context_selectors(&self) -> Vec<String> {
        FORBIDDEN_PERSONAL_CONTEXT_SELECTORS
            .iter()
            .filter(|key| self.values.contains_key(**key))
            .map(|key| (*key).to_owned())
            .collect()
    }

    pub fn set_personal_context_input(&self) -> Result<SetPersonalContextInput, ToolError> {
        Ok(SetPersonalContextInput::builder()
            .proposal_id(self.optional_id("proposal_id"))
            .revision(self.optional_string("revision"))
            .selectors(self.personal_context_selectors())
            .text(self.string("text")?)
            .build())
    }

    pub fn propose_personal_context_input(&self) -> Result<ProposePersonalContextInput, ToolError> {
        Ok(ProposePersonalContextInput::builder()
            .revision(self.optional_string("revision"))
            .selectors(self.personal_context_selectors())
            .text(self.string("text")?)
            .build())
    }
}
