use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::commands::{api_path, unsupported};
use crate::constants::{
    CLI_USAGE, KNOWLEDGE_GROUP, NAMESPACES, SPACES, TASK_GROUP, WEB_API_SURFACE,
};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::output;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Space {
    pub session: Session,
    pub slug: String,
}

impl Space {
    pub fn resolve(store: &Store, input: &str, group: &str) -> Result<Self> {
        if input.contains('/') {
            let (namespace, slug) = qualified_space(input)?;
            return Self::named(store, namespace, slug, group);
        }
        api_path(&[input])?;
        let session = resolve_sign_in(store, group)?;
        Ok(Self::builder().session(session).slug(input).build())
    }

    pub fn named(store: &Store, namespace: &str, slug: &str, group: &str) -> Result<Self> {
        api_path(&[namespace, slug])?;
        let session = resolve_namespace_sign_in(store, namespace, group)?;
        Ok(Self::builder().session(session).slug(slug).build())
    }

    pub fn knowledge(
        store: &Store,
        supplied: Option<&str>,
        reference: &str,
        group: &str,
    ) -> Result<(Self, String)> {
        let text_reference = reference.split_once('#').is_some_and(|(prefix, key)| {
            is_knowledge_key(key) && (prefix.is_empty() || qualified_space(prefix).is_ok())
        });
        if let Some(supplied) = supplied
            && !text_reference
        {
            let levels: Vec<_> = reference.split('/').collect();
            api_path(&levels)?;
            return Ok((Self::resolve(store, supplied, group)?, reference.to_owned()));
        }
        Self::item(store, supplied, reference, group)
    }

    pub fn task(store: &Store, supplied: Option<&str>, reference: &str) -> Result<(Self, String)> {
        Self::item(store, supplied, reference, TASK_GROUP)
    }

    pub fn item(
        store: &Store,
        supplied: Option<&str>,
        reference: &str,
        group: &str,
    ) -> Result<(Self, String)> {
        let Some((prefix, key)) = reference.split_once('#') else {
            let supplied = supplied
                .or_else(|| store.agent_space())
                .ok_or_else(|| missing_space(store, reference))?;
            api_path(&[reference])?;
            let space = Self::resolve(store, supplied, group)?;
            return Ok((space, reference.to_owned()));
        };
        if key.is_empty() || key.contains('#') {
            return Err(invalid_reference());
        }
        api_path(&[key])?;
        if prefix.is_empty() {
            return Self::item(store, supplied, key, group);
        }
        let target = qualified_space(prefix).map_err(|_| invalid_reference())?;
        let input = match supplied {
            Some(supplied) if supplied.contains('/') => {
                if qualified_space(supplied)? != target {
                    return Err(reference_conflict());
                }
                prefix
            }
            Some(supplied) => {
                api_path(&[supplied])?;
                if supplied != target.1
                    || store
                        .namespace
                        .as_deref()
                        .is_some_and(|namespace| namespace != target.0)
                {
                    return Err(reference_conflict());
                }
                supplied
            }
            None => prefix,
        };
        let space = Self::resolve(store, input, group)?;
        if space.session.sign_in.namespace != target.0 {
            return Err(reference_conflict());
        }
        Ok((space, key.to_owned()))
    }

    pub fn path(&self, tail: &[&str]) -> Result<String> {
        let mut segments = vec![
            NAMESPACES,
            &self.session.sign_in.namespace,
            SPACES,
            &self.slug,
        ];
        segments.extend_from_slice(tail);
        api_path(&segments)
    }

    pub fn knowledge_path(&self, entry: &str, suffix: Option<&str>) -> Result<String> {
        if entry.eq_ignore_ascii_case("rules") {
            return Err(Failure::not_found());
        }
        let mut tail = vec![KNOWLEDGE_GROUP];
        tail.extend(entry.split('/'));
        if let Some(suffix) = suffix {
            tail.push(suffix);
        }
        self.path(&tail)
    }

    pub fn argument(&self) -> String {
        output::shell_word(&format!("{}/{}", self.session.sign_in.namespace, self.slug))
    }
}

pub(crate) fn resolve_namespace_sign_in(
    store: &Store,
    namespace: &str,
    group: &str,
) -> Result<Session> {
    api_path(&[namespace])?;
    let mut store = store.clone();
    store.namespace = Some(namespace.to_owned());
    resolve_sign_in(&store, group)
}

pub(crate) fn resolve_sign_in(store: &Store, group: &str) -> Result<Session> {
    let session = store.session()?;
    if !session.sign_in.lists(WEB_API_SURFACE) {
        return Err(unsupported(&[group.to_owned()]));
    }
    Ok(session)
}

pub(crate) fn resolve_sign_in_for_surface(
    store: &Store,
    group: &str,
    surface: &str,
) -> Result<Session> {
    let session = resolve_sign_in(store, group)?;
    if !session.sign_in.lists(surface) {
        return Err(unsupported(&[group.to_owned()]));
    }
    Ok(session)
}

pub(crate) fn qualified_space(input: &str) -> Result<(&str, &str)> {
    let (namespace, slug) = input.split_once('/').ok_or_else(invalid_space)?;
    if slug.contains('/') {
        return Err(invalid_space());
    }
    api_path(&[namespace, slug])?;
    Ok((namespace, slug))
}

pub(crate) fn invalid_reference() -> Failure {
    Failure::local(
        CLI_USAGE,
        "Use #key or namespace/space#key with exactly one '#'.",
    )
}

fn invalid_space() -> Failure {
    Failure::local(CLI_USAGE, "Use a space slug or namespace/space.")
}

pub(crate) fn missing_space(store: &Store, key: &str) -> Failure {
    if store.agent.is_some() {
        Failure::local(
            CLI_USAGE,
            format!("{key} needs its space. Add --space <slug>."),
        )
    } else {
        Failure::local(
            CLI_USAGE,
            "Supply --space namespace/space or a full text reference.",
        )
    }
}

fn reference_conflict() -> Failure {
    Failure::local(
        CLI_USAGE,
        "The reference and --space name different spaces.",
    )
}

pub(crate) fn is_knowledge_key(entry: &str) -> bool {
    entry.strip_prefix("K-").is_some_and(|number| {
        number
            .parse::<i64>()
            .is_ok_and(|number| number > 0 && entry == format!("K-{number}"))
    }) || Uuid::parse_str(entry).is_ok()
}
