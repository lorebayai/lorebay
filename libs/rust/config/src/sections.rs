use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fmt::{self, Debug, Display, Formatter};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use config::{Config, Environment, File, FileFormat};
use mise_dotenv::Error as DotenvError;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_ignored::{Deserializer as IgnoredDeserializer, Path as IgnoredPath};
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;

/// Input layers above the target type's serde defaults, in increasing precedence.
#[derive(Clone, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SectionSources {
    /// Variable names use `<PREFIX>__<SECTION>__<FIELD>` and match without regard to case.
    pub env_prefix: String,
    /// A supplied JSON file must contain an object.
    #[builder(default = None)]
    pub json_file: Option<PathBuf>,
    /// A supplied dotenv file can interpolate variables from the supplied environment.
    #[builder(default = None)]
    pub dotenv_file: Option<PathBuf>,
    /// Variables supplied by the caller, with only their names visible in `Debug`.
    #[builder(default = BTreeMap::new())]
    pub environment: BTreeMap<String, String>,
}

/// Severity level of a configuration fallback diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticLevel {
    Info,
    Warn,
}

/// Distinguishes an omitted key from an explicit value, including JSON `null`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum FieldPresence {
    #[default]
    Absent,
    Present(Value),
}

impl<'de> Deserialize<'de> for FieldPresence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<Value>::deserialize(deserializer)
            .map(|value| Self::Present(value.unwrap_or(Value::Null)))
    }
}

/// A structured startup diagnostic produced when a configuration key is defaulted.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConfigDiagnostic {
    pub level: DiagnosticLevel,
    pub key: &'static str,
    pub message: String,
}

/// Names the file or key that prevents configuration from loading.
#[derive(Clone, Debug, Error)]
pub enum SectionsError {
    #[error("could not parse env file {path} at line {line}")]
    DotenvSyntax { path: PathBuf, line: usize },
    #[error("invalid configuration key {key}: {reason}")]
    Invalid { key: String, reason: String },
    #[error("could not parse JSON file {path} at line {line}, column {column}")]
    JsonSyntax {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    #[error("could not read file {path}: {kind:?}")]
    Read { path: PathBuf, kind: ErrorKind },
    #[error("unknown configuration key {key}")]
    UnknownKey { key: String },
}

impl Debug for SectionSources {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SectionSources")
            .field("env_prefix", &self.env_prefix)
            .field("json_file", &self.json_file)
            .field("dotenv_file", &self.dotenv_file)
            .field("environment", &self.environment.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Loads JSON, dotenv and supplied environment over serde defaults, rejecting unknown nested keys.
///
/// `T` is built from plain structs, unit-variant enums, maps, lists and scalars; a choice with data is a struct with a unit-enum `kind` field beside its data fields.
pub fn load_sections<T: DeserializeOwned>(sources: &SectionSources) -> Result<T, SectionsError> {
    let mut builder = Config::builder();
    if let Some(path) = &sources.json_file {
        builder = builder.add_source(File::from_str(&read_json(path)?, FileFormat::Json));
    }
    if let Some(path) = &sources.dotenv_file {
        let dotenv = read_dotenv(path, &sources.environment)?;
        builder = builder.add_source(environment_layer(&sources.env_prefix, dotenv));
    }
    let values = builder
        .add_source(environment_layer(
            &sources.env_prefix,
            sources.environment.clone().into_iter().collect(),
        ))
        .build()
        .map_err(|_| invalid(".".into()))?;

    let mut ignored = Vec::new();
    let mut collect_ignored = |path: IgnoredPath<'_>| {
        let mut segments = Vec::new();
        push_segments(&path, &mut segments);
        if segments.len() >= 2 {
            ignored.push(segments.join("."));
        }
    };
    let deserializer = IgnoredDeserializer::new(values, &mut collect_ignored);
    let settings = serde_path_to_error::deserialize(deserializer)
        .map_err(|error| invalid(error.path().to_string()))?;
    if let Some(key) = ignored.into_iter().next() {
        return Err(SectionsError::UnknownKey { key });
    }
    Ok(settings)
}

/// Deserializes a list from a JSON array or from one comma-separated string, trimming each item; an empty or blank string is an empty list.
pub fn comma_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr,
    T::Err: Display,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum List {
        Array(Vec<String>),
        Text(String),
    }

    let list = List::deserialize(deserializer)?;
    match list {
        List::Array(items) => items.iter().map(|item| parse_item::<D, T>(item)).collect(),
        List::Text(text) if text.trim().is_empty() => Ok(Vec::new()),
        List::Text(text) => text.split(',').map(parse_item::<D, T>).collect(),
    }
}

/// Collects process variables whose names start with `<prefix>__` in any ASCII case, returning `SectionsError::Invalid` naming the key when a matching value isn't valid UTF-8.
pub fn process_environment(prefix: &str) -> Result<BTreeMap<String, String>, SectionsError> {
    let prefix = format!("{prefix}{ENV_SEPARATOR}").to_ascii_uppercase();
    env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.to_string_lossy().into_owned();
            if !key.to_ascii_uppercase().starts_with(&prefix) {
                return None;
            }
            Some(
                value
                    .into_string()
                    .map(|value| (key.clone(), value))
                    .map_err(|_| SectionsError::Invalid {
                        key,
                        reason: "value must be valid UTF-8".into(),
                    }),
            )
        })
        .collect()
}

const ENV_SEPARATOR: &str = "__";
const INVALID_VALUE: &str = "value has an invalid type or format";

fn environment_layer(prefix: &str, values: HashMap<String, String>) -> Environment {
    Environment::with_prefix(prefix)
        .prefix_separator(ENV_SEPARATOR)
        .separator(ENV_SEPARATOR)
        .try_parsing(false)
        .source(Some(values))
}

fn read_text(path: &Path) -> Result<String, SectionsError> {
    fs::read_to_string(path).map_err(|error| SectionsError::Read {
        path: path.to_owned(),
        kind: error.kind(),
    })
}

fn read_json(path: &Path) -> Result<String, SectionsError> {
    let text = read_text(path)?;
    serde_json::from_str::<Map<String, Value>>(&text).map_err(|error| {
        SectionsError::JsonSyntax {
            path: path.to_owned(),
            line: error.line(),
            column: error.column(),
        }
    })?;
    Ok(text)
}

fn read_dotenv(
    path: &Path,
    environment: &BTreeMap<String, String>,
) -> Result<HashMap<String, String>, SectionsError> {
    let text = read_text(path)?;
    mise_dotenv::parse(&text, true, environment.clone())
        .map(|assignments| assignments.into_iter().collect())
        .map_err(|error| SectionsError::DotenvSyntax {
            path: path.to_owned(),
            line: match error {
                DotenvError::Parse(error, _) => error.line(),
                _ => 1,
            },
        })
}

fn push_segments(path: &IgnoredPath<'_>, segments: &mut Vec<String>) {
    match path {
        IgnoredPath::Root => (),
        IgnoredPath::Map { parent, key } => {
            push_segments(parent, segments);
            segments.push(key.clone());
        }
        IgnoredPath::Seq { parent, index } => {
            push_segments(parent, segments);
            segments.push(index.to_string());
        }
        IgnoredPath::Some { parent }
        | IgnoredPath::NewtypeStruct { parent }
        | IgnoredPath::NewtypeVariant { parent } => push_segments(parent, segments),
    }
}

fn invalid(key: String) -> SectionsError {
    SectionsError::Invalid {
        key,
        reason: INVALID_VALUE.into(),
    }
}

fn parse_item<'de, D, T>(item: &str) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr,
{
    item.trim()
        .parse()
        .map_err(|_| D::Error::custom(INVALID_VALUE))
}
