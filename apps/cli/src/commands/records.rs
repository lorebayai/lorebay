use lorebay_types::{
    SPACE_LINK_SECTIONS, canonical_link_key, is_reserved, parse_file_version, positive_link_number,
};
use reqwest::Method;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::addressing::{Space, is_knowledge_key, qualified_space, read_with_each};
use crate::constants::{
    CLI_USAGE, FILE_GROUP, GOAL_GROUP, KNOWLEDGE_GROUP, NAMESPACES, OPEN_COMMAND, PIN_GROUP,
    PIN_TARGETS, PINS_SURFACE, REQUEST_GROUP, TASK_GROUP, WEB_API_SURFACE,
};
use crate::credentials::{SignIn, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::links::{self, Address, Given, Link, ShortLink};

use super::{api_path, unsupported};

pub(super) const LINK_WITH_SPACE: &str =
    "--space names the space of a #key reference; an address or a short link names its own.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RecordKind {
    Entry,
    File,
    Goal,
    Request,
    Suggestion,
    Task,
}

impl RecordKind {
    fn letter(self) -> &'static str {
        match self {
            Self::Entry => "k",
            Self::File => "f",
            Self::Goal => "g",
            Self::Request => "r",
            Self::Suggestion => "n",
            Self::Task => "t",
        }
    }

    fn link_kind(self) -> &'static str {
        match self {
            Self::Entry => "knowledge",
            Self::File => "file",
            Self::Goal => "goal",
            Self::Request => "request",
            Self::Suggestion => "suggestion",
            Self::Task => "task",
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Entry => KNOWLEDGE_GROUP,
            Self::File => FILE_GROUP,
            Self::Goal => GOAL_GROUP,
            Self::Request => REQUEST_GROUP,
            Self::Suggestion | Self::Task => TASK_GROUP,
        }
    }

    fn wrong_kind(self) -> Failure {
        let noun = match self {
            Self::Entry => "a Knowledge entry",
            Self::File => "a file",
            Self::Goal => "a goal",
            Self::Request => "a request",
            Self::Suggestion => "a suggestion",
            Self::Task => "a task",
        };
        Failure::local(
            CLI_USAGE,
            format!("This command takes {noun}. Give its key, ID, address or short link."),
        )
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Named {
    /// The store for the rest of the command, on the sign-in that could read the link.
    pub store: Store,
    /// The qualified space from the link, or `--space` as given.
    pub space: Option<String>,
    /// The key, ID or Knowledge path from the link, or the argument as given.
    pub item: String,
    /// The Knowledge revision (`?r=`) or file or goal version (`?v=`) a link names.
    pub revision: Option<i64>,
}

#[derive(Clone, Debug)]
pub(super) enum Target {
    CheckFile,
    File(String),
    Goal(String),
    GoalHistory,
    Knowledge(String),
    Request(String),
    Space,
    SpaceSection,
    Task(String),
    TaskFile { task: String, name: String },
}

pub(super) async fn named(
    store: &Store,
    supplied: Option<&str>,
    input: &str,
    kind: RecordKind,
) -> Result<Named> {
    let (given, fragment) = given_for_kind(input, supplied, kind)?;
    let Given::Link { raw, url } = given else {
        return Ok(Named {
            store: store.clone(),
            space: supplied.map(str::to_owned),
            item: input.to_owned(),
            revision: None,
        });
    };
    if supplied.is_some() {
        return Err(Failure::local(CLI_USAGE, LINK_WITH_SPACE));
    }
    let (api, link) = links::on_server(store, raw, &url, None)?;
    let (store, address, fragment) = match link {
        Link::Address(address) => (store.clone(), address, fragment),
        Link::Short(short) => {
            if fragment.is_some() {
                return Err(links::not_a_link(input));
            }
            if short.kind != kind.letter() {
                return Err(kind.wrong_kind());
            }
            let (store, link) = read_short(store, &short, kind.link_kind(), &api).await?;
            if kind == RecordKind::Suggestion {
                return named_short_suggestion(&store, &link, &api).await;
            }
            if kind == RecordKind::Request && link.get("space").is_some_and(Value::is_null) {
                let item = link["id"].as_str().ok_or_else(Failure::not_found)?;
                Uuid::parse_str(item).map_err(|_| Failure::not_found())?;
                return Ok(Named {
                    store,
                    space: None,
                    item: item.to_owned(),
                    revision: None,
                });
            }
            let mut address = canonical_address(&store, &link, &api)?;
            if matches!(kind, RecordKind::Entry | RecordKind::File) {
                address.query.extend(short.query.iter().cloned());
            }
            (store, address, None)
        }
    };
    named_address(&store, &address, &api, (kind, fragment)).await
}

fn given_for_kind<'a>(
    input: &'a str,
    supplied: Option<&str>,
    kind: RecordKind,
) -> Result<(Given<'a>, Option<&'a str>)> {
    if !input.contains("://")
        && ((kind == RecordKind::Entry && supplied.is_some())
            || !input.contains('/')
            || is_qualified_reference(input))
    {
        return Ok((Given::Reference(input), None));
    }
    if kind == RecordKind::Suggestion
        && let Some((base, fragment)) = input.split_once('#')
    {
        return match links::given(base)? {
            Given::Link { raw, url } => Ok((Given::Link { raw, url }, Some(fragment))),
            Given::Reference(_) => Ok((Given::Reference(input), None)),
        };
    }
    Ok((links::given(input)?, None))
}

async fn named_short_suggestion(store: &Store, link: &Value, api: &str) -> Result<Named> {
    let key = link["key"].as_str().ok_or_else(Failure::not_found)?;
    let raw = link["address"].as_str().ok_or_else(Failure::not_found)?;
    let (base, fragment) = raw.split_once('#').ok_or_else(Failure::not_found)?;
    let address = parse_address(store, base, api)?;
    let mut named = named_address(
        store,
        &address,
        api,
        (RecordKind::Suggestion, Some(fragment)),
    )
    .await?;
    named.item = key.to_owned();
    Ok(named)
}

/// Resolves a record argument that must live in `space`, accepting keys, IDs, addresses and short links.
pub(super) async fn same_space_item(
    space: &Space,
    input: &str,
    kind: RecordKind,
    flag: &str,
) -> Result<String> {
    if kind == RecordKind::Entry && is_entry_path(&space.session.store, input) {
        return Ok(input.to_owned());
    }
    let named = named(&space.session.store, None, input, kind).await?;
    let (other, item) = match (named.space.as_deref(), named.item.split_once('#')) {
        (Some(other), _) => (Some(other), named.item.as_str()),
        (None, Some((prefix, item))) if is_qualified_reference(&named.item) => (Some(prefix), item),
        _ => (None, named.item.as_str()),
    };
    if let Some(other) = other {
        let other = Space::resolve(&named.store, other, kind.group()).await?;
        let left = super::spaces::read(space, true).await?;
        let right = super::spaces::read(&other, true).await?;
        if !left.body["id"].is_string() || left.body["id"] != right.body["id"] {
            return Err(Failure::local(
                CLI_USAGE,
                format!("{flag} must name a record in the same space."),
            ));
        }
    }
    Ok(item.to_owned())
}

// A Knowledge path may contain dots, colons or '#', so treat it as a link or reference only when
// it has a scheme, matches the signed-in server's host, or ends in a `#key`/`#id` reference.
fn is_entry_path(store: &Store, input: &str) -> bool {
    if input.contains("://") {
        return false;
    }
    if let Ok(Given::Link { raw, url }) = links::given(input)
        && links::on_server(store, raw, &url, None).is_ok()
    {
        return false;
    }
    !input
        .split_once('#')
        .is_some_and(|(prefix, key)| is_knowledge_key(key) && qualified_space(prefix).is_ok())
}

// A namespace can be named `localhost`, so `namespace/space#key` is checked before host detection.
pub(super) fn is_qualified_reference(input: &str) -> bool {
    input
        .split_once('#')
        .is_some_and(|(prefix, _)| qualified_space(prefix).is_ok())
}

pub(super) fn address_parts<'a>(parts: &'a [&str]) -> Result<(&'a str, &'a str, &'a [&'a str])> {
    let [namespace, slug, rest @ ..] = parts else {
        return Err(Failure::not_found());
    };
    if is_reserved(namespace) || *slug == SETTINGS {
        return Err(Failure::not_found());
    }
    Ok((namespace, slug, rest))
}

pub(super) async fn link_space(
    store: &Store,
    namespace: &str,
    slug: &str,
    api: &str,
    group: &str,
) -> Result<Space> {
    let space = Space::named(store, namespace, slug, group).await?;
    if space.session.sign_in.bases.api != api {
        return Err(Failure::login_required());
    }
    Ok(space)
}

/// Reads a short link, and returns the store of the sign-in that could.
pub(super) async fn read_short(
    store: &Store,
    short: &ShortLink,
    kind: &str,
    api: &str,
) -> Result<(Store, Value)> {
    let query = match kind {
        "space" => None,
        "file" => match query_value(&short.query, COMPARE) {
            Some(_) => None,
            None => version_query(&short.query)?.map(|version| (VERSION_QUERY, version)),
        },
        "knowledge" => {
            knowledge_versions(&short.query)?;
            revision(&short.query)?.map(|version| (REVISION_QUERY, version))
        }
        "goal" => {
            if query_value(&short.query, VERSION_QUERY).is_some() {
                return Err(unsupported(&[GOAL_VERSIONS.to_owned()]));
            }
            refuse_versions(&short.query)?;
            revision(&short.query)?.map(|version| (REVISION_QUERY, version))
        }
        _ => {
            refuse_versions(&short.query)?;
            revision(&short.query)?.map(|version| (REVISION_QUERY, version))
        }
    };
    let access = (OPEN_COMMAND, [WEB_API_SURFACE].as_slice());
    resolve_short(store, (short, kind, query), api, access).await
}

pub(super) async fn read_short_pin(
    store: &Store,
    short: &ShortLink,
    api: &str,
) -> Result<(Store, Value)> {
    let kind = match short.kind.as_str() {
        "f" => "file",
        "g" => "goal",
        "k" => "knowledge",
        _ => return Err(Failure::local(CLI_USAGE, PIN_TARGETS)),
    };
    let access = (PIN_GROUP, [WEB_API_SURFACE, PINS_SURFACE].as_slice());
    resolve_short(store, (short, kind, None), api, access).await
}

/// A link names no namespace, so without `--namespace` each of a person's sign-ins may read it.
async fn resolve_short(
    store: &Store,
    (short, kind, query): (&ShortLink, &str, Option<(&str, i64)>),
    api: &str,
    (group, surfaces): (&str, &[&str]),
) -> Result<(Store, Value)> {
    let path = |sign_in: &SignIn| {
        if sign_in.bases.api != api {
            return Err(Failure::login_required());
        }
        let mut path = api_path(&[NAMESPACES, &sign_in.namespace, LINKS, &short.token])?;
        if let Some((name, version)) = query {
            path.push_str(&format!("?{name}={version}"));
        }
        Ok(path)
    };
    let (session, link) =
        if store.agent.is_none() && store.token.is_none() && store.namespace.is_none() {
            let saved = store.read()?;
            let sign_ins: Vec<_> = saved.on_current_server().into_iter().cloned().collect();
            if sign_ins.is_empty() {
                return Err(Failure::login_required());
            }
            read_with_each(store, sign_ins, (group, surfaces), path).await?
        } else {
            let mut session = store.session()?;
            if !surfaces
                .iter()
                .all(|surface| session.sign_in.lists(surface))
            {
                return Err(unsupported(&[group.to_owned()]));
            }
            session.refresh_limits().await?;
            let path = path(&session.sign_in)?;
            let http = Http::for_session(&session)?;
            let link = http.authorized(&session, Method::GET, &path, None).await?;
            (session, link)
        };
    if link["kind"] != kind {
        return Err(Failure::not_found());
    }
    Ok((session.store, link))
}

pub(super) fn canonical_address(store: &Store, link: &Value, api: &str) -> Result<Address> {
    let address = link["address"].as_str().ok_or_else(Failure::not_found)?;
    parse_address(store, address, api)
}

fn parse_address(store: &Store, address: &str, api: &str) -> Result<Address> {
    let Given::Link {
        raw: canonical,
        url,
    } = links::given(address).map_err(|_| Failure::not_found())?
    else {
        return Err(Failure::not_found());
    };
    let (_, Link::Address(address)) = links::on_server(store, canonical, &url, Some(api))? else {
        return Err(Failure::not_found());
    };
    Ok(address)
}

fn address_revision(
    query: &[(String, String)],
    kind: RecordKind,
    target: &Target,
) -> Result<Option<i64>> {
    if matches!(
        target,
        Target::File(_) | Target::Goal(_) | Target::TaskFile { .. }
    ) {
        return version_query(query);
    }
    let allowed = if kind == RecordKind::Entry {
        knowledge_versions(query)
    } else {
        refuse_versions(query)
    };
    allowed.and_then(|()| revision(query).map(|value| value.filter(|_| kind == RecordKind::Entry)))
}

async fn named_address(
    store: &Store,
    address: &Address,
    api: &str,
    (kind, fragment): (RecordKind, Option<&str>),
) -> Result<Named> {
    let parts: Vec<_> = address.segments.iter().map(String::as_str).collect();
    let (namespace, slug, rest) = address_parts(&parts)?;
    let target = if kind == RecordKind::Request {
        match request_key(&address.query)? {
            Some(key) => Target::Request(key),
            None => target(rest)?,
        }
    } else {
        target(rest)?
    };
    let revision = address_revision(&address.query, kind, &target);
    if matches!(target, Target::GoalHistory | Target::CheckFile)
        || (!rest.is_empty() && revision.is_err())
    {
        let space = link_space(store, namespace, slug, api, kind.group()).await?;
        super::spaces::read(&space, true).await?;
    }
    let revision = revision?;
    let item = match (kind, target) {
        (RecordKind::Task, Target::Task(item))
        | (RecordKind::Request, Target::Request(item))
        | (RecordKind::Entry, Target::Knowledge(item))
        | (RecordKind::File, Target::File(item))
        | (RecordKind::Goal, Target::Goal(item)) => item,
        (RecordKind::Suggestion, Target::Goal(_) | Target::Task(_)) => {
            let fragment = fragment.ok_or_else(|| kind.wrong_kind())?;
            key_or_uuid(fragment, 'S')?
        }
        (RecordKind::File, Target::TaskFile { task, name }) => format!("{task}/{name}"),
        (RecordKind::Goal, Target::GoalHistory) => {
            return Err(unsupported(&[GOAL_HISTORY.to_owned()]));
        }
        (RecordKind::File, Target::CheckFile) => {
            return Err(unsupported(&[CHECK_FILES.to_owned()]));
        }
        _ => return Err(kind.wrong_kind()),
    };
    let space = link_space(store, namespace, slug, api, kind.group()).await?;
    Ok(Named {
        store: space.session.store,
        space: Some(format!("{namespace}/{slug}")),
        item,
        revision,
    })
}

pub(super) const CHECK_FILES: &str = "check files";
pub(super) const GOAL_HISTORY: &str = "goal history";

const CHECKS: &str = "checks";
const HISTORY: &str = "history";
const COMPARE: &str = "compare";
const FILES: &str = "files";
const GOAL_VERSIONS: &str = "goal versions";
const GOALS: &str = "goals";
const KNOWLEDGE: &str = "knowledge";
const LINKS: &str = "links";
const LIVE: &str = "live";
const REQUEST_QUERY: &str = "request";
const REQUESTS: &str = "requests";
const REVISION_QUERY: &str = "r";
const SETTINGS: &str = "settings";
pub(super) const TASK_ID_ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
const TASK_ID_CHARS: usize = 26;
const TASKS: &str = "tasks";
const VERSION_QUERY: &str = "v";

pub(super) fn canonical_key(text: &str, letter: char) -> Option<String> {
    canonical_link_key(text, letter)
}

fn key_or_uuid(text: &str, letter: char) -> Result<String> {
    canonical_key(text, letter)
        .or_else(|| Uuid::parse_str(text).ok().map(|_| text.to_owned()))
        .ok_or_else(Failure::not_found)
}

pub(super) fn positive(text: &str) -> Option<i64> {
    positive_link_number(text)
}

fn query_value<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

pub(super) fn refuse_versions(query: &[(String, String)]) -> Result<()> {
    if query_value(query, VERSION_QUERY).is_some() || query_value(query, COMPARE).is_some() {
        return Err(Failure::not_found());
    }
    Ok(())
}

pub(super) fn knowledge_versions(query: &[(String, String)]) -> Result<()> {
    if query_value(query, VERSION_QUERY).is_none() && query_value(query, COMPARE).is_some() {
        return Err(unsupported(&[COMPARE.to_owned()]));
    }
    refuse_versions(query)
}

pub(super) fn compare_query(query: &[(String, String)]) -> Result<Option<(i64, i64)>> {
    let mut values = query.iter().filter(|(key, _)| key == COMPARE);
    let Some((_, value)) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() || query_value(query, VERSION_QUERY).is_some() {
        return Err(Failure::local(
            CLI_USAGE,
            "Choose one compare range without v.",
        ));
    }
    let range = value
        .split_once("..")
        .and_then(|(from, to)| Some((parse_file_version(from)?, parse_file_version(to)?)));
    range.map(Some).ok_or_else(|| {
        Failure::local(
            CLI_USAGE,
            "Use compare=<first>..<last> with two positive versions.",
        )
    })
}

pub(super) fn version_query(query: &[(String, String)]) -> Result<Option<i64>> {
    if query_value(query, COMPARE).is_some() {
        return Err(unsupported(&[COMPARE.to_owned()]));
    }
    let mut values = query.iter().filter(|(key, _)| key == VERSION_QUERY);
    let Some((_, value)) = values.next() else {
        return Ok(None);
    };
    if let Some(version) = parse_file_version(value)
        && values.next().is_none()
    {
        return Ok(Some(version));
    }
    Err(Failure::local(CLI_USAGE, "Choose one positive version."))
}

pub(super) fn reject_short_file_version(store: &Store, input: &str, route: &str) -> Result<()> {
    let Ok(Given::Link { raw, url }) = links::given(input) else {
        return Ok(());
    };
    let (_, Link::Short(short)) = links::on_server(store, raw, &url, None)? else {
        return Ok(());
    };
    if short.kind != RecordKind::File.letter() {
        return Err(RecordKind::File.wrong_kind());
    }
    if let Some(version) = version_query(&short.query)? {
        return Err(Failure::local(
            CLI_USAGE,
            format!(
                "This link names version {version}; file {route} is for the whole link. Pass the file key or ID, or a link without ?v=."
            ),
        ));
    }
    Ok(())
}

pub(super) fn merge_version(link: Option<i64>, flag: Option<i64>) -> Result<Option<i64>> {
    if let (Some(link), Some(flag)) = (link, flag)
        && link != flag
    {
        return Err(Failure::local(
            CLI_USAGE,
            format!("The link names version {link}, and --version names {flag}."),
        ));
    }
    Ok(flag.or(link))
}

pub(super) fn request_key(query: &[(String, String)]) -> Result<Option<String>> {
    query_value(query, REQUEST_QUERY)
        .map(|text| key_or_uuid(text, 'R'))
        .transpose()
}

pub(super) fn revision(query: &[(String, String)]) -> Result<Option<i64>> {
    query_value(query, REVISION_QUERY)
        .map(|text| positive(text).ok_or_else(Failure::not_found))
        .transpose()
}

pub(super) fn target(rest: &[&str]) -> Result<Target> {
    Ok(match rest {
        [] => Target::Space,
        [section] if SPACE_LINK_SECTIONS.contains(section) => Target::SpaceSection,
        [GOALS, goal] | [GOALS, goal, LIVE] => Target::Goal(key_or_uuid(goal, 'G')?),
        [GOALS, goal, HISTORY] => {
            key_or_uuid(goal, 'G')?;
            Target::GoalHistory
        }
        [GOALS, goal, CHECKS, check, FILES, _, ..] => {
            key_or_uuid(goal, 'G')?;
            canonical_key(check, 'C').ok_or_else(Failure::not_found)?;
            Target::CheckFile
        }
        [TASKS, key] | [TASKS, key, LIVE] => Target::Task(task_key_or_id(key)?),
        [KNOWLEDGE, segment] => {
            Target::Knowledge(canonical_key(segment, 'K').unwrap_or_else(|| (*segment).to_owned()))
        }
        [KNOWLEDGE, path @ ..] => Target::Knowledge(path.join("/")),
        [FILES, file] => Target::File(key_or_uuid(file, 'F')?),
        [FILES, task, name @ ..] => Target::TaskFile {
            task: canonical_key(task, 'T').ok_or_else(Failure::not_found)?,
            name: name.join("/"),
        },
        [REQUESTS, key] => Target::Request(key_or_uuid(key, 'R')?),
        _ => return Err(Failure::not_found()),
    })
}

pub(super) fn is_task_id(text: &str) -> bool {
    text.len() == TASK_ID_CHARS
        && matches!(text.as_bytes().first(), Some(b'0'..=b'7'))
        && text.bytes().all(|byte| TASK_ID_ALPHABET.contains(&byte))
}

fn task_key_or_id(text: &str) -> Result<String> {
    if let Some(key) = canonical_key(text, 'T') {
        return Ok(key);
    }
    is_task_id(text)
        .then(|| text.to_owned())
        .ok_or_else(Failure::not_found)
}
