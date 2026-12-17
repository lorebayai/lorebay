use std::borrow::Cow;
use std::collections::BTreeSet;

use rmcp::model::{JsonObject, Tool};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use lorebay_core::{
    CallTarget, Caller, CheckpointBody, CheckpointHeadline, CheckpointSteps, MAX_PEOPLE_FILTER_IDS,
    NewCheckpoint, OrgRole, PageOptions, PeopleListOptions, PeopleSort, SpaceMemberFilters,
    SpaceMemberKind, SpaceRole, TaskChanges, TaskFilters, TaskGroup, TaskGroupError,
    TaskGroupQuery, TaskInclude, TaskKeyword, TaskResult, TaskState, TaskStateError, TaskTitle,
    WriteOperation,
};
use lorebay_http::{DEFAULT_PAGE_LIMIT, IdempotencyKey, KeyedWrite};
use lorebay_problem::InvalidField;

use crate::error::ToolError;
use crate::idempotency::{WriteCall, keyed_write, take_key};

mod files;
mod knowledge;

const MAX_UNKNOWN_FIELDS: usize = 16;
const MAX_UNKNOWN_FIELD_NAME_BYTES: usize = 64;
const UNKNOWN_FIELD_ELLIPSIS: &str = "...";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Arguments {
    values: JsonObject,
    keyed: Option<KeyedWrite>,
}

impl Arguments {
    pub fn ask_input<T: DeserializeOwned>(&self) -> Result<T, ToolError> {
        let mut values = self.values.clone();
        values.remove("space_id");
        values.remove("idempotency_key");
        values.remove("agent_id");
        values.remove("session_id");
        if values.contains_key("task_id") {
            values.insert(
                "task_id".into(),
                json!(self.string("task_id").map(|id| {
                    if lorebay_core::decode_task_id(&id).is_some() {
                        id
                    } else {
                        String::new()
                    }
                })?),
            );
        }
        serde_json::from_value(Value::Object(values)).map_err(|error| {
            ToolError::validation_field("arguments", "invalid", &error.to_string())
        })
    }

    pub fn parse(
        caller: &Caller,
        tool: &Tool,
        values: Option<JsonObject>,
    ) -> Result<Self, ToolError> {
        let mut values = values.unwrap_or_default();
        let key = take_key(tool, &mut values)?;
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
                ToolError::validation_field(name, "required", &format!("`{name}` is required."))
            })
    }

    pub fn unsigned(&self, name: &str) -> Result<u64, ToolError> {
        self.values
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                ToolError::validation_field(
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
        self.page_with_default(u64::from(DEFAULT_PAGE_LIMIT))
    }

    pub fn page_with_default(&self, default_limit: u64) -> Result<PageOptions, ToolError> {
        let limit = self
            .values
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(default_limit);
        PageOptions::new(Some(limit), self.cursor()).map_err(|_| ToolError::invalid_limit())
    }

    pub fn include(&self) -> Result<Option<TaskInclude>, ToolError> {
        if self.enabled("include_results") {
            if self.enabled("include_outline") {
                return Err(ToolError::validation_field(
                    "include_outline",
                    "invalid",
                    "Choose only one of `include_outline` and `include_results`.",
                ));
            }
            return self.page().map(TaskInclude::Results).map(Some);
        }
        if self.enabled("include_outline") {
            return self.page().map(TaskInclude::Outline).map(Some);
        }
        if self.values.contains_key("limit") {
            return Err(ToolError::validation_field(
                "limit",
                "invalid",
                "`limit` requires `include_outline` or `include_results`.",
            ));
        }
        if self.values.contains_key("cursor") {
            return Err(ToolError::validation_field(
                "cursor",
                "invalid",
                "`cursor` requires `include_outline` or `include_results`.",
            ));
        }
        Ok(None)
    }

    pub fn checkpoint(&self) -> Result<NewCheckpoint, ToolError> {
        let headline = CheckpointHeadline::try_from(self.string("headline")?)
            .map_err(|error| ToolError::task_text("headline", error))?;
        let body = self
            .optional_string("body")
            .map(CheckpointBody::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("body", error))?;
        let steps = self
            .values
            .get("steps")
            .filter(|steps| !steps.is_null())
            .map(|steps| {
                let done = steps["done"].as_i64().ok_or_else(ToolError::internal)?;
                let of = steps["of"].as_i64().ok_or_else(ToolError::internal)?;
                CheckpointSteps::try_new(done, of).map_err(ToolError::from)
            })
            .transpose()?;
        Ok(NewCheckpoint {
            headline,
            body,
            steps,
        })
    }

    pub fn changes(&self) -> Result<TaskChanges, ToolError> {
        let title = self
            .optional_string("title")
            .map(TaskTitle::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("title", error))?;
        let state = self.state().map_err(|error| {
            ToolError::validation_field(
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

    pub fn people(&self) -> Result<PeopleListOptions, ToolError> {
        let person_ids = self
            .values
            .get("person_id")
            .map(|value| {
                let invalid = || {
                    ToolError::validation_field(
                        "person_id",
                        "invalid",
                        "Send 1 to 100 canonical lowercase hyphenated person UUIDs.",
                    )
                };
                let values = value.as_array().ok_or_else(invalid)?;
                if values.is_empty() || values.len() > MAX_PEOPLE_FILTER_IDS {
                    return Err(invalid());
                }
                values
                    .iter()
                    .map(|value| value.as_str().and_then(canonical_uuid).ok_or_else(invalid))
                    .collect::<Result<BTreeSet<_>, _>>()
            })
            .transpose()?;
        let role =
            self.optional_parsed("role", "`role` must be admin or member.", OrgRole::parse)?;
        let sort = self
            .optional_parsed("sort", "`sort` must be name or role.", |sort| match sort {
                "name" => Some(PeopleSort::Name),
                "role" => Some(PeopleSort::Role),
                _ => None,
            })?
            .unwrap_or(PeopleSort::Name);
        Ok(PeopleListOptions::builder()
            .former(self.enabled("former"))
            .find(self.optional_string("find"))
            .role(role)
            .person_ids(person_ids)
            .sort(sort)
            .page(self.page()?)
            .build())
    }

    pub fn spaces_q(&self) -> Result<Option<TaskKeyword>, ToolError> {
        self.optional_string("q")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("q", error))
    }

    pub fn member_filters(&self) -> Result<SpaceMemberFilters, ToolError> {
        let role = self.optional_parsed("role", "Invalid space role", |role| {
            SpaceRole::try_from(role).ok()
        })?;
        let kind =
            self.optional_parsed("kind", "Send `person` or `agent`.", |kind| match kind {
                "person" => Some(SpaceMemberKind::Person),
                "agent" => Some(SpaceMemberKind::Agent),
                _ => None,
            })?;
        Ok(SpaceMemberFilters {
            role,
            kind,
            q: self.spaces_q()?,
            former: self.enabled("former"),
        })
    }

    pub fn tasks(&self) -> Result<TaskGroupQuery, ToolError> {
        let state = self.state().map_err(|error| {
            ToolError::validation_field(
                TaskStateError::FIELD,
                TaskStateError::FIELD_CODE,
                &error.to_string(),
            )
        })?;
        let keyword = self
            .optional_string("keyword")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("keyword", error))?;
        let filters = TaskFilters {
            person: self.optional_string("person"),
            agent: self.optional_string("agent"),
            state,
            own: self.enabled("own"),
            claimable: self.enabled("claimable"),
            keyword,
        };
        filters.validate().map_err(|error| {
            ToolError::validation_field(error.field(), "invalid", &error.to_string())
        })?;
        let group = self
            .values
            .get(TaskGroupError::FIELD)
            .and_then(Value::as_str)
            .map(TaskGroup::try_from)
            .transpose()
            .map_err(|error| {
                ToolError::validation_field(
                    TaskGroupError::FIELD,
                    TaskGroupError::FIELD_CODE,
                    &error.to_string(),
                )
            })?;
        Ok(TaskGroupQuery { filters, group })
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

    pub(crate) fn optional_i64(&self, name: &str) -> Option<i64> {
        self.values.get(name).and_then(Value::as_i64)
    }

    pub(crate) fn optional_bool(&self, name: &str) -> Result<Option<bool>, ToolError> {
        self.values
            .get(name)
            .map(|value| {
                value.as_bool().ok_or_else(|| {
                    ToolError::validation_field(
                        name,
                        "invalid",
                        &format!("`{name}` must be a boolean."),
                    )
                })
            })
            .transpose()
    }

    pub(crate) fn optional_string(&self, name: &str) -> Option<String> {
        self.values
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    pub(crate) fn optional_id(&self, name: &str) -> Option<String> {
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
            return Err(ToolError::validation_fields(errors));
        }
        Ok(())
    }

    fn refuse_fields(&self, names: &[&str]) -> Result<(), ToolError> {
        let errors: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| self.values.contains_key(*name))
            .map(|name| {
                InvalidField::builder()
                    .field(name)
                    .code("invalid")
                    .detail(format!("`{name}` is not accepted."))
                    .build()
            })
            .collect();
        if !errors.is_empty() {
            return Err(ToolError::validation_fields(errors));
        }
        Ok(())
    }

    fn optional_parsed<T>(
        &self,
        name: &str,
        detail: &str,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, ToolError> {
        self.optional_string(name)
            .map(|value| {
                parse(&value).ok_or_else(|| ToolError::validation_field(name, "invalid", detail))
            })
            .transpose()
    }

    fn cursor(&self) -> Option<String> {
        self.values
            .get("cursor")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }
}

pub(crate) fn validate_schema(tool: &Tool, values: Option<&JsonObject>) -> Result<(), ToolError> {
    let empty = JsonObject::new();
    let values = values.unwrap_or(&empty);
    let properties = tool.input_schema["properties"]
        .as_object()
        .ok_or_else(ToolError::internal)?;
    let mut errors = unknown_fields(values, properties);
    for (name, value) in values {
        if let Some(schema) = properties.get(name)
            && let Some(detail) = argument_error(name, value, schema)
        {
            errors.push(
                InvalidField::builder()
                    .field(name)
                    .code("invalid")
                    .detail(detail)
                    .build(),
            );
        }
    }
    if let Some(required) = tool.input_schema.get("required").and_then(Value::as_array) {
        errors.extend(
            required
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| !values.contains_key(*name))
                .map(required_field),
        );
    }
    if !errors.is_empty() {
        return Err(ToolError::validation_fields(errors));
    }
    Ok(())
}

fn unknown_fields(values: &JsonObject, properties: &JsonObject) -> Vec<InvalidField> {
    let mut errors = Vec::new();
    let mut omitted = 0usize;
    for key in values.keys().filter(|key| !properties.contains_key(*key)) {
        if errors.len() < MAX_UNKNOWN_FIELDS {
            let truncated = truncate_field_name(key);
            let detail = format!("Unknown argument `{truncated}`.");
            errors.push(
                InvalidField::builder()
                    .field(truncated)
                    .code("invalid")
                    .detail(detail)
                    .build(),
            );
        } else {
            omitted += 1;
        }
    }
    if omitted > 0 {
        let suffix = if omitted == 1 { "" } else { "s" };
        errors.push(
            InvalidField::builder()
                .field("arguments")
                .code("invalid")
                .detail(format!("{omitted} more unknown argument{suffix} omitted."))
                .build(),
        );
    }
    errors
}

fn truncate_field_name(name: &str) -> Cow<'_, str> {
    if name.len() <= MAX_UNKNOWN_FIELD_NAME_BYTES {
        return Cow::Borrowed(name);
    }
    let limit = MAX_UNKNOWN_FIELD_NAME_BYTES.saturating_sub(UNKNOWN_FIELD_ELLIPSIS.len());
    let end = name.floor_char_boundary(limit);
    Cow::Owned(format!("{}{UNKNOWN_FIELD_ELLIPSIS}", &name[..end]))
}

fn argument_error(name: &str, value: &Value, schema: &Value) -> Option<String> {
    let nullable = schema["type"]
        .as_array()
        .is_some_and(|types| types.contains(&json!("null")));
    if nullable && value.is_null() {
        return None;
    }
    let kind = schema["type"]
        .as_str()
        .or_else(|| schema["type"][0].as_str());
    let (valid, expected) = match kind {
        Some("string") => (value.is_string(), "a string"),
        Some("boolean") => (value.is_boolean(), "a boolean"),
        Some("integer") => (value.is_i64() || value.is_u64(), "an integer"),
        Some("array") => (array_matches(value, schema), "an array of valid items"),
        Some("object") => (
            object_matches(value, schema),
            "an object with the required fields",
        ),
        _ => (false, "a valid value"),
    };
    let range_error = integer_error(name, value, schema, nullable);
    if !valid {
        let suffix = if nullable { " or null" } else { "" };
        return Some(
            range_error.unwrap_or_else(|| format!("`{name}` must be {expected}{suffix}.")),
        );
    }
    if let Some(options) = schema["enum"].as_array()
        && !options.contains(value)
    {
        let list = options
            .iter()
            .map(|option| format!("`{}`", option.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", ");
        return Some(format!("`{name}` must be one of {list}."));
    }
    if range_error.is_some() {
        return range_error;
    }
    if name == "idempotency_key"
        && !value
            .as_str()
            .is_some_and(|key| IdempotencyKey::parse_any(key).is_some())
    {
        return Some(format!("`{name}` must be a UUID."));
    }
    None
}

fn array_matches(value: &Value, schema: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items
            .iter()
            .all(|item| argument_error("item", item, &schema["items"]).is_none())
    })
}

fn object_matches(value: &Value, schema: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(properties) = schema["properties"].as_object() else {
        return false;
    };
    let required = schema["required"].as_array().is_none_or(|required| {
        required
            .iter()
            .filter_map(Value::as_str)
            .all(|name| object.contains_key(name))
    });
    required
        && object.iter().all(|(name, value)| {
            properties.get(name).map_or_else(
                || schema["additionalProperties"] != false,
                |schema| argument_error(name, value, schema).is_none(),
            )
        })
}

fn integer_error(name: &str, value: &Value, schema: &Value, nullable: bool) -> Option<String> {
    let minimum = schema["minimum"].as_i64();
    let maximum = schema["maximum"].as_i64();
    if minimum.is_none() && maximum.is_none() {
        return None;
    }
    let integer = value
        .as_i64()
        .map(i128::from)
        .or_else(|| value.as_u64().map(i128::from));
    let valid = integer.is_some_and(|integer| {
        minimum.is_none_or(|min| integer >= i128::from(min))
            && maximum.is_none_or(|max| integer <= i128::from(max))
    });
    if valid {
        return None;
    }
    let expected = match (minimum, maximum) {
        (Some(1), Some(i64::MAX)) if nullable => "a positive integer or null".to_owned(),
        (Some(min), Some(max)) => format!("an integer from {min} to {max}"),
        _ => "an integer".to_owned(),
    };
    Some(format!("`{name}` must be {expected}."))
}

fn required_field(name: &str) -> InvalidField {
    InvalidField::builder()
        .field(name)
        .code("required")
        .detail(format!("`{name}` is required."))
        .build()
}

// Tools take the ID alone, so an ordinary slug or a key is emptied and finds nothing.
// A slug shaped like a UUID still passes: Core tries an ID that names no space as a slug.
fn id_only(value: String) -> String {
    if canonical_uuid(&value).is_some() {
        value
    } else {
        String::new()
    }
}

fn canonical_uuid(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.hyphenated().to_string() == value)
}
