use typed_builder::TypedBuilder;

use crate::commands::{api_path, unsupported};
use crate::constants::{CLI_USAGE, WEB_API_SURFACE};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::output;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Space {
    pub store: Store,
    pub slug: String,
}

impl Space {
    pub fn resolve(store: &Store, input: &str, group: &str) -> Result<Self> {
        let mut store = store.clone();
        let slug = if let Some((namespace, slug)) = input.split_once('/') {
            if slug.contains('/') {
                return Err(invalid_space());
            }
            api_path(&[namespace, slug])?;
            store.namespace = Some(namespace.to_owned());
            slug
        } else {
            api_path(&[input])?;
            input
        };
        store.namespace = Some(namespace(&store, group)?);
        Ok(Self::builder().store(store).slug(slug).build())
    }

    pub fn task(store: &Store, supplied: Option<&str>, reference: &str) -> Result<(Self, String)> {
        let Some((prefix, key)) = reference.split_once('#') else {
            let space = Self::resolve(store, supplied.ok_or_else(missing_space)?, "task")?;
            api_path(&[reference])?;
            return Ok((space, reference.to_owned()));
        };
        if key.is_empty() || key.contains('#') {
            return Err(invalid_reference());
        }
        if prefix.is_empty() {
            return Self::task(store, supplied, key);
        }
        if !prefix.contains('/') {
            return Err(invalid_reference());
        }
        if let Some(supplied) = supplied {
            let same_space = if supplied.contains('/') {
                supplied == prefix
            } else {
                prefix
                    .split_once('/')
                    .is_some_and(|(_, slug)| slug == supplied)
            };
            if !same_space {
                return Err(Failure::local(
                    CLI_USAGE,
                    "The reference and --space name different spaces.",
                ));
            }
        }
        let space = Self::resolve(store, prefix, "task")?;
        api_path(&[key])?;
        Ok((space, key.to_owned()))
    }

    pub fn path(&self, tail: &[&str]) -> Result<String> {
        let namespace = self.store.namespace.as_deref().ok_or_else(missing_space)?;
        let mut segments = vec!["namespaces", namespace, "spaces", &self.slug];
        segments.extend_from_slice(tail);
        api_path(&segments)
    }

    pub fn argument(&self) -> String {
        output::shell_word(&format!(
            "{}/{}",
            self.store.namespace.as_deref().unwrap_or_default(),
            self.slug
        ))
    }
}

pub(crate) fn namespace(store: &Store, group: &str) -> Result<String> {
    let entry = store.load()?.ok_or_else(Failure::login_required)?;
    if !entry
        .surfaces
        .iter()
        .any(|surface| surface == WEB_API_SURFACE)
    {
        return Err(unsupported(&[group.to_owned()]));
    }
    Ok(entry.namespace)
}

fn invalid_reference() -> Failure {
    Failure::local(
        CLI_USAGE,
        "Use #key or namespace/space#key with exactly one '#'.",
    )
}

fn invalid_space() -> Failure {
    Failure::local(CLI_USAGE, "Use a space slug or namespace/space.")
}

fn missing_space() -> Failure {
    Failure::local(
        CLI_USAGE,
        "Supply --space namespace/space or a full text reference.",
    )
}
