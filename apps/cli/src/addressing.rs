use lorebay_types::is_reserved;
use reqwest::Method;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::commands::{api_path, unsupported};
use crate::constants::{
    CLI_USAGE, CODE, KNOWLEDGE_GROUP, LOGIN_REQUIRED_EXIT, NAMESPACES, NOT_FOUND_GENERIC, SPACES,
    TASK_GROUP, WEB_API_SURFACE,
};
use crate::credentials::{CliSignIn, Selection, Session, SignIn, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output;
use crate::personal_token;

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
    pub async fn resolve(store: &Store, input: &str, group: &str) -> Result<Self> {
        if input.contains('/') {
            let (namespace, slug) = qualified_space(input)?;
            return Self::named(store, namespace, slug, group).await;
        }
        api_path(&[input])?;
        let session = resolve_sign_in(store, group).await?;
        Ok(Self::builder().session(session).slug(input).build())
    }

    pub async fn named(store: &Store, namespace: &str, slug: &str, group: &str) -> Result<Self> {
        api_path(&[namespace, slug])?;
        let session = resolve_namespace_sign_in(store, namespace, group).await?;
        Ok(Self::builder().session(session).slug(slug).build())
    }

    /// The space `space use` kept for the picked sign-in; never one for an agent.
    pub async fn kept(store: &Store, group: &str) -> Result<Option<Self>> {
        if store.agent.is_some() || store.token.is_some() {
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
        session.refresh_limits().await?;
        session.sign_in.kept_space = Some(kept.id.clone());
        let space = Self::builder().session(session).slug(kept.slug).id(kept.id);
        Ok(Some(space.build()))
    }

    pub async fn required(store: &Store, supplied: Option<&str>, group: &str) -> Result<Self> {
        if let Some(supplied) = supplied {
            return Self::resolve(store, supplied, group).await;
        }
        Self::kept(store, group)
            .await?
            .ok_or_else(|| missing(store, "This command needs a space.".to_owned()))
    }

    /// The space of a record named by `key` alone.
    pub async fn of_record(
        store: &Store,
        supplied: Option<&str>,
        key: &str,
        group: &str,
    ) -> Result<Self> {
        if let Some(supplied) = supplied.or_else(|| store.agent_space()) {
            return Self::resolve(store, supplied, group).await;
        }
        Self::kept(store, group)
            .await?
            .ok_or_else(|| missing(store, format!("{key} needs its space.")))
    }

    pub async fn knowledge(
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
            let space = Self::of_record(store, supplied, reference, group).await?;
            return Ok((space, reference.to_owned()));
        }
        Self::item(store, supplied, reference, group).await
    }

    pub async fn task(
        store: &Store,
        supplied: Option<&str>,
        reference: &str,
    ) -> Result<(Self, String)> {
        Self::item(store, supplied, reference, TASK_GROUP).await
    }

    pub async fn item(
        store: &Store,
        supplied: Option<&str>,
        reference: &str,
        group: &str,
    ) -> Result<(Self, String)> {
        let (prefix, key) = match reference.split_once('#') {
            Some((_, key)) if key.is_empty() || key.contains('#') => {
                return Err(invalid_reference());
            }
            Some(parts) => parts,
            None => ("", reference),
        };
        api_path(&[key])?;
        if prefix.is_empty() {
            let space = Self::of_record(store, supplied, key, group).await?;
            return Ok((space, key.to_owned()));
        }
        let target = qualified_space(prefix).map_err(|_| {
            if prefix.contains('/') {
                invalid_reference()
            } else {
                missing_namespace()
            }
        })?;
        if let Some(supplied) = supplied {
            let same = if supplied.contains('/') {
                qualified_space(supplied)? == target
            } else {
                api_path(&[supplied])?;
                supplied == target.1
            };
            if !same {
                return Err(reference_conflict());
            }
        }
        // The reference's own namespace goes to the server, which refuses another one's.
        let space = Self::resolve(store, prefix, group).await?;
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
        let namespace = &self.session.sign_in.slug;
        output::shell_word(&format!("{namespace}/{}", self.reference()))
    }
}

/// The sign-in for a namespace a reference, an address or `namespace show` names, which the
/// request then carries as typed.
pub(crate) async fn resolve_namespace_sign_in(
    store: &Store,
    namespace: &str,
    group: &str,
) -> Result<Session> {
    let path = api_path(&[NAMESPACES, namespace])?;
    if store.token.is_some() {
        let session = resolve_sign_in(store, group).await?;
        personal_token::check_namespace(&session, namespace).await?;
        return Ok(session);
    }
    if let Some(agent) = &store.agent {
        let flag = store.namespace.as_deref();
        if flag.is_some_and(|flag| flag != namespace && !agent.is_named(flag)) {
            return Err(Failure::local(
                CLI_USAGE,
                "--namespace and the command name different namespaces.",
            ));
        }
        let mut store = store.clone();
        store.namespace = Some(namespace.to_owned());
        return resolve_sign_in(&store, group).await;
    }
    let mut session = match store.select(&store.read()?, Some(namespace))? {
        Selection::Picked(sign_in) => {
            let mut session = Session::builder()
                .store(store.clone())
                .sign_in(SignIn::from(*sign_in))
                .build();
            require_web_api(&session, group)?;
            session.refresh_limits().await?;
            session
        }
        Selection::Ask(sign_ins) => {
            let surfaces = (group, [WEB_API_SURFACE].as_slice());
            read_with_each(store, sign_ins, surfaces, |_| Ok(path.clone()))
                .await?
                .0
        }
        Selection::SignedOut => return Err(Failure::login_required()),
    };
    session.sign_in.namespace = namespace.to_owned();
    Ok(session)
}

/// Reads with each sign-in in turn, and answers with the one the server lets read and what it
/// read. Its store stays on that sign-in.
pub(crate) async fn read_with_each(
    store: &Store,
    sign_ins: Vec<CliSignIn>,
    (group, surfaces): (&str, &[&str]),
    path: impl Fn(&SignIn) -> Result<String>,
) -> Result<(Session, Value)> {
    let (mut listed, mut refused) = (false, None);
    for sign_in in sign_ins {
        let sign_in = SignIn::from(sign_in);
        if !surfaces.iter().all(|surface| sign_in.lists(surface)) {
            continue;
        }
        listed = true;
        let mut session = Session::builder()
            .store(store.pinned(&sign_in))
            .sign_in(sign_in)
            .build();
        session.refresh_limits().await?;
        let path = path(&session.sign_in)?;
        match Http::for_session(&session)?
            .authorized(&session, Method::GET, &path, None)
            .await
        {
            Ok(body) => return Ok((session, body)),
            Err(error) if error.body()[CODE] == NOT_FOUND_GENERIC => {}
            // One stopped or ended sign-in must not block what another one can read.
            Err(error) if error.exit_code() == LOGIN_REQUIRED_EXIT => {
                refused.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
    }
    if !listed {
        return Err(unsupported(&[group.to_owned()]));
    }
    Err(refused.unwrap_or_else(Failure::not_found))
}

pub(crate) async fn resolve_sign_in(store: &Store, group: &str) -> Result<Session> {
    check_and_refresh_sign_in(store, group, None).await
}

pub(crate) async fn resolve_sign_in_for_surface(
    store: &Store,
    group: &str,
    surface: &str,
) -> Result<Session> {
    check_and_refresh_sign_in(store, group, Some(surface)).await
}

async fn check_and_refresh_sign_in(
    store: &Store,
    group: &str,
    surface: Option<&str>,
) -> Result<Session> {
    let mut session = store.session()?;
    require_web_api(&session, group)?;
    if let Some(surface) = surface
        && !session.sign_in.lists(surface)
    {
        return Err(unsupported(&[group.to_owned()]));
    }
    session.refresh_limits().await?;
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

fn missing_namespace() -> Failure {
    Failure::local(
        CLI_USAGE,
        "Include the namespace before '/': use namespace/space#key, or #key with --space.",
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
    // An agent or personal token never takes the device's space, so it is not told to set one.
    let advice = if store.agent.is_some() || store.token.is_some() {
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
