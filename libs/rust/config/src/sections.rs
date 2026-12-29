use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fmt::{self, Debug, Display, Formatter, Write as _};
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

use crate::checks::{Problem, format_problems};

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

/// Deserialized settings beside every ignored key path.
#[must_use]
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Loaded<T> {
    pub settings: T,
    pub unknown: Vec<String>,
}

/// Names the file, key or problems that prevent configuration from loading.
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
    #[error("{}", format_problems(.0))]
    Problems(Vec<Problem>),
    #[error("could not read file {path}: {kind:?}")]
    Read { path: PathBuf, kind: ErrorKind },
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

/// Loads JSON, dotenv and supplied environment over serde defaults, returning every ignored key path.
///
/// `T` is built from plain structs, unit-variant enums, maps, lists and scalars; a choice with data is a struct with a unit-enum `kind` field beside its data fields.
pub fn load_sections<T: DeserializeOwned>(
    sources: &SectionSources,
) -> Result<Loaded<T>, SectionsError> {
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

    let mut unknown = Vec::new();
    let mut collect_ignored = |path: IgnoredPath<'_>| {
        let key = format_ignored_path(&path);
        if !key.is_empty() {
            unknown.push(key);
        }
    };
    let deserializer = IgnoredDeserializer::new(values, &mut collect_ignored);
    let settings = serde_path_to_error::deserialize(deserializer)
        .map_err(|error| invalid(error.path().to_string()))?;
    unknown.sort();
    unknown.dedup();
    Ok(Loaded { settings, unknown })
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
    Ok(quote_overflowing_json_integers(&text))
}

// `config` converts JSON integers past `u64::MAX` to floats; quoting them preserves their exact digits for range checks.
fn quote_overflowing_json_integers(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push_str(&text[start..i.min(bytes.len())]);
        } else if bytes[i] == b'-' || bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && is_number_char(bytes[i]) {
                i += 1;
            }
            let token = &text[start..i];
            if is_overflowing_integer(token) {
                out.push('"');
                out.push_str(token);
                out.push('"');
            } else {
                out.push_str(token);
            }
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_number_char(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E')
}

fn is_overflowing_integer(token: &str) -> bool {
    let digits = token.strip_prefix('-').unwrap_or(token);
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && token.parse::<i64>().is_err()
        && token.parse::<u64>().is_err()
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

fn format_ignored_path(path: &IgnoredPath<'_>) -> String {
    let mut out = String::new();
    push_segments(path, &mut out);
    out
}

fn push_segments(path: &IgnoredPath<'_>, out: &mut String) {
    match path {
        IgnoredPath::Root => (),
        IgnoredPath::Map { parent, key } => {
            push_segments(parent, out);
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(key);
        }
        IgnoredPath::Seq { parent, index } => {
            push_segments(parent, out);
            let _ = write!(out, "[{index}]");
        }
        IgnoredPath::Some { parent }
        | IgnoredPath::NewtypeStruct { parent }
        | IgnoredPath::NewtypeVariant { parent } => push_segments(parent, out),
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
