use rmcp::model::{JsonObject, Tool};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use lorebay_core::{
    CallTarget, Caller, PageOptions, PageSizeError, TaskChanges, TaskFilters, TaskInclude,
    TaskKeyword, TaskResult, TaskState, TaskStateError, TaskTitle, WriteOperation,
};
use lorebay_http::KeyedWrite;

use crate::catalog::ToolName;
use crate::error::{ToolError, invalid_query};
use crate::idempotency::{WriteCall, keyed_write, take_key};

mod files;
mod knowledge;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Arguments {
    values: JsonObject,
    keyed: Option<KeyedWrite>,
}

impl Arguments {
    pub fn parse(
        caller: &Caller,
        tool_name: ToolName,
        tool: &Tool,
        values: Option<JsonObject>,
    ) -> Result<Self, ToolError> {
        let mut values = values.unwrap_or_default();
        let key = take_key(tool, &mut values)?;
        let properties = tool.input_schema["properties"]
            .as_object()
            .ok_or_else(ToolError::internal)?;
        let mut errors = Vec::new();
        for (name, value) in &values {
            if let Some(message) = argument_error(name, value, properties.get(name)) {
                match name.as_str() {
                    "page_size" | "cursor" if properties.contains_key(name) => {
                        return Err(invalid_query(name));
                    }
                    "include_outline" | "include_results" if properties.contains_key(name) => {
                        return Err(invalid_query("query"));
                    }
                    "q" if tool_name == ToolName::ListSpaces => {
                        return Err(ToolError::query_field("q", "invalid", &message));
                    }
                    _ if tool_name == ToolName::ListTasks => {
                        return Err(invalid_query("query"));
                    }
                    _ => errors.push(json!({"field":name, "code":"invalid", "message":message})),
                }
            }
        }
        if let Some(required) = tool.input_schema["required"].as_array() {
            for name in required.iter().filter_map(Value::as_str) {
                if !values.contains_key(name) {
                    errors.push(required_field(name));
                }
            }
        }
        if !errors.is_empty() {
            return Err(ToolError::body_fields(errors));
        }
        let keyed = key
            .map(|key| keyed_write(caller, tool, key, &values))
            .transpose()?;
        Ok(Self { values, keyed })
    }

    pub fn write_call<'a>(
        &'a self,
        caller: &'a Caller,
        operation: WriteOperation,
        target: impl Into<CallTarget<'a>>,
    ) -> WriteCall<'a> {
        WriteCall::builder()
            .caller(caller)
            .keyed(self.keyed.as_ref())
            .operation(operation)
            .target(target)
            .build()
    }

    pub fn string(&self, name: &str) -> Result<String, ToolError> {
        self.values
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ToolError::body_field(name, "required", &format!("`{name}` is required."))
            })
    }

    pub fn unsigned(&self, name: &str) -> Result<u64, ToolError> {
        self.values
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                ToolError::body_field(
                    name,
                    "invalid",
                    &format!("`{name}` must be an unsigned integer."),
                )
            })
    }

    pub fn id(&self, name: &str) -> Result<String, ToolError> {
        self.string(name).map(id_only)
    }

    pub fn page(&self) -> Result<PageOptions, ToolError> {
        PageOptions::new(
            self.values
                .get(PageSizeError::FIELD)
                .and_then(Value::as_u64),
            self.cursor(),
        )
        .map_err(|_| invalid_query(PageSizeError::FIELD))
    }

    pub fn include(&self) -> Result<Option<TaskInclude>, ToolError> {
        if self.enabled("include_results") {
            if self.enabled("include_outline") {
                return Err(invalid_query("query"));
            }
            return self.page().map(TaskInclude::Results).map(Some);
        }
        if self.enabled("include_outline") {
            return self.page().map(TaskInclude::Outline).map(Some);
        }
        if self.values.contains_key("page_size") {
            return Err(invalid_query("page_size"));
        }
        if self.values.contains_key("cursor") {
            return Err(invalid_query("cursor"));
        }
        Ok(None)
    }

    pub fn changes(&self) -> Result<TaskChanges, ToolError> {
        let title = self
            .optional_string("title")
            .map(TaskTitle::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("title", error))?;
        let state = self.state().map_err(|error| {
            ToolError::body_field(
                TaskStateError::FIELD,
                TaskStateError::FIELD_CODE,
                &error.to_string(),
            )
        })?;
        let result = self
            .optional_string("result")
            .map(TaskResult::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("result", error))?;
        let changes = TaskChanges {
            title,
            state,
            state_reason: self.optional_string("state_reason"),
            result,
            result_version: self.values.get("result_version").and_then(Value::as_i64),
        };
        changes.validate()?;
        Ok(changes)
    }

    pub fn spaces_q(&self) -> Result<Option<TaskKeyword>, ToolError> {
        self.optional_string("q")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::keyword("q", error))
    }

    pub fn tasks(&self) -> Result<(PageOptions, TaskFilters), ToolError> {
        let state = self.state().map_err(|error| {
            ToolError::query_field(
                TaskStateError::FIELD,
                TaskStateError::FIELD_CODE,
                &error.to_string(),
            )
        })?;
        let keyword = self
            .optional_string("keyword")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::keyword("keyword", error))?;
        let filters = TaskFilters {
            person: self.optional_string("person"),
            agent: self.optional_string("agent"),
            state,
            own_open: self.enabled("own_open"),
            claimable: self.enabled("claimable"),
            keyword,
        };
        filters.validate().map_err(|error| {
            ToolError::query_field(error.field(), "invalid", &error.to_string())
        })?;
        Ok((self.page()?, filters))
    }

    pub(super) fn enabled(&self, name: &str) -> bool {
        self.values
            .get(name)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn state(&self) -> Result<Option<TaskState>, TaskStateError> {
        self.values
            .get(TaskStateError::FIELD)
            .and_then(Value::as_str)
            .map(TaskState::try_from)
            .transpose()
    }

    pub(crate) fn optional_string(&self, name: &str) -> Option<String> {
        self.values
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    fn optional_id(&self, name: &str) -> Option<String> {
        self.optional_string(name).map(id_only)
    }

    fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn require_fields(&self, names: &[&str]) -> Result<(), ToolError> {
        let errors: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| !self.contains(name))
            .map(required_field)
            .collect();
        if !errors.is_empty() {
            return Err(ToolError::body_fields(errors));
        }
        Ok(())
    }

    fn refuse_fields(&self, names: &[&str]) -> Result<(), ToolError> {
        let errors: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| self.values.contains_key(*name))
            .map(|name| {
                json!({
                    "field":name, "code":"invalid", "message":format!("`{name}` is not accepted.")
                })
            })
            .collect();
        if !errors.is_empty() {
            return Err(ToolError::body_fields(errors));
        }
        Ok(())
    }

    fn cursor(&self) -> Option<String> {
        self.values
            .get("cursor")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }
}

fn argument_error(name: &str, value: &Value, schema: Option<&Value>) -> Option<String> {
    let Some(schema) = schema else {
        return Some(format!("`{name}` is not accepted."));
    };
    let (valid, expected) = match schema["type"].as_str() {
        Some("string") => (value.is_string(), "a string"),
        Some("boolean") => (value.is_boolean(), "a boolean"),
        Some("integer") => (value.as_u64().is_some(), "an integer"),
        _ if schema["type"]
            .as_array()
            .is_some_and(|types| types == &[json!("string"), json!("null")]) =>
        {
            (value.is_string() || value.is_null(), "a string or null")
        }
        _ if name == "result_version" => (
            value.is_null() || value.as_i64().is_some_and(|version| version > 0),
            "a positive integer or null",
        ),
        _ => (false, "a valid value"),
    };
    (!valid).then(|| format!("`{name}` must be {expected}."))
}

fn required_field(name: &str) -> Value {
    json!({"field":name, "code":"required", "message":format!("`{name}` is required.")})
}

// Tools take the ID alone, so an ordinary slug or a key is emptied and finds nothing.
// A slug shaped like a UUID still passes: Core tries an ID that names no space as a slug.
fn id_only(value: String) -> String {
    let is_id = Uuid::parse_str(&value).is_ok_and(|id| id.hyphenated().to_string() == value);
    if is_id { value } else { String::new() }
}
