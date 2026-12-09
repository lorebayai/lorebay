use std::collections::BTreeMap;
use std::fmt::{Formatter, Result as FmtResult};
use std::path::Path;
use std::result::Result as StdResult;

use anyhow::{Context, Result, anyhow};
use lorebay_config::SectionsError;
use lorebay_core::{TenantDetails, TenantSlug};
use lorebay_types::Secret;
use serde::Deserialize;
use serde::de::{
    DeserializeSeed, Deserializer as SerdeDeserializer, Error, IgnoredAny, MapAccess, SeqAccess,
    Visitor,
};
use serde_path_to_error::{Error as PathError, Segment};
use serde_yaml_ng::{Deserializer, Value};
use tokio::fs;
use typed_builder::TypedBuilder;

use super::password::{validate_hash, verify_password};
use super::user_store::UserStore;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileUserStore {
    hashes: BTreeMap<String, Secret<String>>,
    dummy_hash: Secret<String>,
}

impl UserStore for FileUserStore {
    fn usernames(&self) -> Result<Vec<String>> {
        Ok(self.hashes.keys().cloned().collect())
    }

    fn verify(&self, username: &str, password: &str) -> Result<bool> {
        let hash = self.hashes.get(username).unwrap_or(&self.dummy_hash);
        let matches = verify_password(password, hash.expose())?;
        Ok(matches && self.hashes.contains_key(username))
    }
}

impl FileUserStore {
    pub async fn load(path: &Path, org_slug: &str) -> Result<Self> {
        let content = fs::read_to_string(path).await.with_context(|| {
            format!(
                "could not read users_file {} (entry and username unavailable)",
                path.display()
            )
        })?;
        Self::parse(&content, org_slug)
            .with_context(|| format!("invalid users_file {}", path.display()))
    }

    fn parse(content: &str, org_slug: &str) -> Result<Self> {
        let users: Vec<User> = serde_path_to_error::deserialize(Deserializer::from_str(content))
            .map_err(|error| parse_error(content, error))?;
        let mut hashes = BTreeMap::new();
        let mut parameters = None;
        for (index, user) in users.into_iter().enumerate() {
            if let Err(reason) = validate_entry_username(&user.username, org_slug, &hashes) {
                return Err(validation_error(content, index, &user.username, &reason));
            }
            let current = validate_hash(user.password_hash.expose()).map_err(|error| {
                validation_error(content, index, &user.username, &error.to_string())
            })?;
            if parameters
                .as_ref()
                .is_some_and(|expected| expected != &current)
            {
                return Err(validation_error(
                    content,
                    index,
                    &user.username,
                    "Argon2 parameters must match every other entry",
                ));
            }
            parameters = Some(current);
            hashes.insert(user.username, user.password_hash);
        }
        // A stored hash keeps unknown-user work identical when library defaults change.
        let Some(dummy_hash) = hashes.values().next().cloned() else {
            return Err(SectionsError::Invalid {
                key: "users_file".into(),
                reason: "must contain at least one user".into(),
            }
            .into());
        };
        Ok(Self { hashes, dummy_hash })
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct User {
    username: String,
    password_hash: Secret<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct EntryLineSeed {
    target: usize,
}

impl<'de> DeserializeSeed<'de> for EntryLineSeed {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> StdResult<Self::Value, D::Error>
    where
        D: SerdeDeserializer<'de>,
    {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for EntryLineSeed {
    type Value = ();

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("a sequence of user entries")
    }

    fn visit_seq<A>(self, mut seq: A) -> StdResult<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        for _ in 0..self.target {
            if seq.next_element::<IgnoredAny>()?.is_none() {
                return Ok(());
            }
        }
        let _ = seq.next_element_seed(FailMapSeed)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct FailMapSeed;

impl<'de> DeserializeSeed<'de> for FailMapSeed {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> StdResult<Self::Value, D::Error>
    where
        D: SerdeDeserializer<'de>,
    {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for FailMapSeed {
    type Value = ();

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("a user object")
    }

    fn visit_map<A>(self, _map: A) -> StdResult<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        Err(A::Error::custom("invalid entry"))
    }
}

fn validate_entry_username(
    username: &str,
    org_slug: &str,
    seen: &BTreeMap<String, Secret<String>>,
) -> StdResult<(), String> {
    let slug = TenantSlug::try_from(username.to_owned()).map_err(|error| error.to_string())?;
    TenantDetails::new(username.to_owned(), slug).map_err(|error| error.to_string())?;
    if username == org_slug {
        return Err("This name is the org's slug.".to_owned());
    }
    if seen.contains_key(username) {
        return Err("This name repeats an earlier entry.".to_owned());
    }
    Ok(())
}

fn entry_line(content: &str, index: usize) -> Option<usize> {
    let error = EntryLineSeed::builder()
        .target(index)
        .build()
        .deserialize(Deserializer::from_str(content))
        .err()?;
    error.location().map(|value| value.line())
}

fn validation_error(content: &str, index: usize, username: &str, reason: &str) -> anyhow::Error {
    let location = entry_line(content, index).map_or_else(
        || "line unavailable".to_owned(),
        |value| format!("line {value}"),
    );
    anyhow!("{location} (username {username:?}): {reason}")
}

fn parse_error(content: &str, error: PathError<serde_yaml_ng::Error>) -> anyhow::Error {
    let location = error.inner().location();
    let index = error.path().iter().find_map(|segment| match segment {
        Segment::Seq { index } => Some(*index),
        _ => None,
    });
    let entry_label = if index.is_some() {
        "entry"
    } else {
        "nearest readable entry"
    };
    let document = diagnostic_document(content, location.as_ref().map(|value| value.line()));
    let entries = document.as_ref().and_then(Value::as_sequence);
    let index = index.or_else(|| entries.and_then(|entries| entries.len().checked_sub(1)));
    let username = index.and_then(|index| entries?.get(index)?.get("username")?.as_str());
    let entry = index.map_or_else(|| "unavailable".to_owned(), |index| (index + 1).to_string());
    let username = username.map_or_else(|| "unavailable".to_owned(), |name| format!("{name:?}"));
    let position = location.map_or_else(
        || "line and column unavailable".to_owned(),
        |value| format!("line {}, column {}", value.line(), value.column()),
    );
    anyhow!(
        "{entry_label} {entry} (username {username}) at {position}: expected a YAML or JSON list of username and password_hash string fields"
    )
}

fn diagnostic_document(content: &str, line: Option<usize>) -> Option<Value> {
    if let Ok(document) = serde_yaml_ng::from_str(content) {
        return Some(document);
    }
    let lines: Vec<_> = content.lines().take(line?).collect();
    (1..lines.len())
        .rev()
        .find_map(|length| serde_yaml_ng::from_str(&lines[..length].join("\n")).ok())
}
