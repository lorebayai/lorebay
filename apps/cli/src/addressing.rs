use lorebay_types::is_reserved;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::commands::{api_path, unsupported};
use crate::constants::{
    CLI_USAGE, KNOWLEDGE_GROUP, NAMESPACES, SPACES, TASK_GROUP, WEB_API_SURFACE,
};
use crate::credentials::{Session, SignIn, Store};
use crate::error::{Failure, Result};
use crate::output;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Space {
    pub session: Session,
    pub slug: String,
    /// Set where the space is known by ID, since another space can claim its slug.
    #[builder(default = None)]
    pub id: Option<String>,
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

    /// The space `space use` kept for the picked sign-in; never one for an agent.
    pub fn kept(store: &Store, group: &str) -> Result<Option<Self>> {
        if store.agent.is_some() {
            return Ok(None);
        }
        let sign_in = store.load()?.ok_or_else(Failure::login_required)?;
        let Some(kept) = sign_in.kept_space.clone() else {
            return Ok(None);
        };
        let mut session = Session::builder()
            .store(store.clone())
            .sign_in(SignIn::from(sign_in))
            .build();
        require_web_api(&session, group)?;
        session.sign_in.kept_space = Some(kept.id.clone());
        let space = Self::builder().session(session).slug(kept.slug).id(kept.id);
        Ok(Some(space.build()))
    }

    pub fn required(store: &Store, supplied: Option<&str>, group: &str) -> Result<Self> {
        if let Some(supplied) = supplied {
            return Self::resolve(store, supplied, group);
        }
        Self::kept(store, group)?
            .ok_or_else(|| missing(store, "This command needs a space.".to_owned()))
    }

    /// The space of a record named by `key` alone.
    pub fn of_record(
        store: &Store,
        supplied: Option<&str>,
        key: &str,
        group: &str,
    ) -> Result<Self> {
        if let Some(supplied) = supplied.or_else(|| store.agent_space()) {
            return Self::resolve(store, supplied, group);
        }
        Self::kept(store, group)?.ok_or_else(|| missing(store, format!("{key} needs its space.")))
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
        // `guides/old ?#x.md` can't be a reference, so it is a path in the space the person acts in.
        let only_a_path = reference.split_once('#').is_some_and(|(prefix, _)| {
            !prefix
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || "-_/".contains(char))
        });
        if !text_reference && (supplied.is_some() || only_a_path) {
            let levels: Vec<_> = reference.split('/').collect();
            api_path(&levels)?;
            let space = Self::of_record(store, supplied, reference, group)?;
            return Ok((space, reference.to_owned()));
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
            api_path(&[reference])?;
            let space = Self::of_record(store, supplied, reference, group)?;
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

    /// What the server takes to name this space.
    pub fn reference(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.slug)
    }

    pub fn path(&self, tail: &[&str]) -> Result<String> {
        let mut segments = vec![
            NAMESPACES,
            &self.session.sign_in.namespace,
            SPACES,
            self.reference(),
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
        let namespace = &self.session.sign_in.namespace;
        output::shell_word(&format!("{namespace}/{}", self.reference()))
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
    require_web_api(&session, group)?;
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

fn require_web_api(session: &Session, group: &str) -> Result<()> {
    if !session.sign_in.lists(WEB_API_SURFACE) {
        return Err(unsupported(&[group.to_owned()]));
    }
    Ok(())
}

fn invalid_space() -> Failure {
    Failure::local(CLI_USAGE, "Use a space slug or namespace/space.")
}

fn reference_conflict() -> Failure {
    Failure::local(
        CLI_USAGE,
        "The reference and --space name different spaces.",
    )
}

fn missing(store: &Store, need: String) -> Failure {
    // An agent never takes the device's space, so it is not told to set one.
    let advice = if store.agent.is_some() {
        "Add --space <slug>."
    } else {
        "Add --space <slug>, or set one with lorebay space use <slug>."
    };
    Failure::local(CLI_USAGE, format!("{need} {advice}"))
}

pub(crate) fn valid_username(value: &str) -> bool {
    let edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    value.len() <= USERNAME_MAX_BYTES
        && value.bytes().next().is_some_and(edge)
        && value.bytes().next_back().is_some_and(edge)
        && value.bytes().all(|byte| edge(byte) || byte == b'-')
        && !is_reserved(value)
}

const USERNAME_MAX_BYTES: usize = 63;

pub(crate) fn is_knowledge_key(entry: &str) -> bool {
    entry.strip_prefix("K-").is_some_and(|number| {
        number
            .parse::<i64>()
            .is_ok_and(|number| number > 0 && entry == format!("K-{number}"))
    }) || Uuid::parse_str(entry).is_ok()
}
