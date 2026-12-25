use lorebay_core::{
    Caller, FileAt, FileDetailBody, FileStreams, FileVersion, GoalError, KnowledgeTarget,
    LibraryState, LinkedSpace, RequestLink, SpaceIdentity, SpaceNamespace, decode_task_id,
    get_goal, read_knowledge_entry, read_knowledge_version, read_namespace, read_person_request,
    read_space, read_space_file, read_task, request_link_value, resolve_short_link, space_address,
    space_link_value,
};
use lorebay_types::{is_reserved, parse_file_version};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use url::{Host, Url};
use uuid::Uuid;

use super::{Arguments, ToolError};

const SHORT_KINDS: [&str; 9] = ["c", "f", "g", "k", "n", "r", "s", "t", "u"];
const SPACE_SECTIONS: [&str; 7] = [
    "feed",
    "files",
    "goals",
    "knowledge",
    "members",
    "settings",
    "tasks",
];

enum ParsedLink {
    Address {
        segments: Vec<String>,
        query: Vec<(String, String)>,
    },
    Short {
        kind: String,
        token: String,
        query: Vec<(String, String)>,
    },
}

enum Target {
    File(String),
    Goal(String),
    Knowledge(String),
    Request(String),
    Space,
    Task(String),
}

pub(super) async fn open(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let raw = arguments.string("link")?;
    let web = state.settings().web_base.as_str();
    match parse_link(&raw, web).ok_or_else(ToolError::link_not_found)? {
        ParsedLink::Short { kind, token, query } => {
            if kind != "s" && (has_query(&query, "v") || has_query(&query, "compare")) {
                return Err(ToolError::link_not_found());
            }
            resolve_short_link(state, caller, &token)
                .await
                .map_err(ToolError::from)
        }
        ParsedLink::Address { segments, query } => {
            open_address(state, streams, caller, (&segments, &query)).await
        }
    }
}

async fn open_address(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (segments, query): (&[String], &[(String, String)]),
) -> Result<Value, ToolError> {
    let parts: Vec<&str> = segments.iter().map(String::as_str).collect();
    let [namespace, slug, rest @ ..] = parts.as_slice() else {
        return Err(ToolError::link_not_found());
    };
    if is_reserved(namespace) || *slug == "settings" || has_query(query, "compare") {
        return Err(ToolError::link_not_found());
    }
    let ns = read_namespace(state, caller, namespace)
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let ns = SpaceNamespace {
        id: ns.id,
        slug: ns.slug,
    };
    let target = parse_target(rest).ok_or_else(ToolError::link_not_found)?;
    if !matches!(target, Target::Goal(_) | Target::File(_)) && has_query(query, "v") {
        return Err(ToolError::link_not_found());
    }
    let request = request_query(query)?;
    match target {
        Target::Space => match request {
            Some(key) => resolve_request(state, caller, &ns, slug, &key).await,
            None => resolve_space(state, caller, &ns, slug).await,
        },
        Target::Request(key) => resolve_request(state, caller, &ns, slug, &key).await,
        Target::Task(task) => resolve_task(state, caller, &ns, slug, &task).await,
        Target::Goal(goal) => {
            resolve_goal(state, caller, &ns, slug, &goal, version_query(query)?).await
        }
        Target::File(file) => {
            let version = version_query(query)?;
            resolve_file(state, streams, caller, (&ns, slug), (&file, version)).await
        }
        Target::Knowledge(path) => {
            resolve_knowledge(state, caller, &ns, slug, &path, revision_query(query)?).await
        }
    }
}

async fn resolve_space(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    slug: &str,
) -> Result<Value, ToolError> {
    let space = read_space(state, caller, slug)
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let short_link = space.short_link.clone();
    Ok(space_link_value(
        &state.settings().web_base,
        short_link.as_deref(),
        ns,
        LinkedSpace::Member(Box::new(space)),
    ))
}

async fn resolve_request(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    slug: &str,
    key: &str,
) -> Result<Value, ToolError> {
    let request = read_person_request(state, caller, slug, key)
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let short_link = request.details.short_link.clone();
    let link = RequestLink {
        id: request.details.id,
        key: request.details.key,
        namespace: ns.clone(),
        space: request.details.space,
    };
    Ok(request_link_value(
        &state.settings().web_base,
        short_link.as_deref(),
        link,
    ))
}

async fn resolve_task(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    slug: &str,
    task: &str,
) -> Result<Value, ToolError> {
    let read = read_task(state, caller, slug, task, None)
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let web = &state.settings().web_base;
    let address = format!(
        "{}/tasks/{}",
        space_address(web, &ns.slug, &read.space.slug),
        read.task.key
    );
    Ok(json!({
        "kind": "task",
        "task_id": read.task.task_id.expose(),
        "key": read.task.key,
        "short_link": null,
        "address": address,
        "namespace": ns,
        "space": space_ref(&read.space),
        "notice": null,
    }))
}

async fn resolve_goal(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    slug: &str,
    goal: &str,
    version: Option<i64>,
) -> Result<Value, ToolError> {
    let read = get_goal(state, caller, slug, goal, version)
        .await
        .map_err(goal_err)?;
    let space = read_space(state, caller, &read.goal.space.id.to_string())
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let web = &state.settings().web_base;
    let address = format!(
        "{}/goals/{}",
        space_address(web, &ns.slug, &space.slug),
        read.goal.key
    );
    let mut body = json!({
        "kind": "goal",
        "id": read.goal.id,
        "key": read.goal.key,
        "short_link": read.goal.short_link,
        "address": address,
        "namespace": ns,
        "space": {"id": space.id, "slug": space.slug, "name": space.name},
        "notice": null,
    });
    if let Some(requested) = version {
        let current = get_goal(state, caller, slug, goal, None)
            .await
            .map_err(goal_err)?;
        let latest = current.goal.terms.version;
        body["version"] = json!(requested);
        body["latest_version"] = json!(latest);
        if latest > requested {
            body["notice"] = json!(format!("A later version exists: version {latest}."));
        }
    }
    Ok(body)
}

async fn resolve_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (ns, slug): (&SpaceNamespace, &str),
    (file, version): (&str, Option<i64>),
) -> Result<Value, ToolError> {
    let at = FileAt::builder().space(slug).file(file).build();
    let read = read_space_file(state, streams, caller, at, version)
        .await
        .map_err(|error| link_err(error.code(), error.into()))?;
    let FileDetailBody::Live(detail) = read.detail else {
        return Err(ToolError::link_not_found());
    };
    let web = &state.settings().web_base;
    let base = space_address(web, &ns.slug, &detail.space.slug);
    let file_record = &detail.file.file;
    let address = match (&detail.task, &file_record.file_name) {
        (Some(task), Some(name)) => format!("{base}/files/{}/{name}", task.key),
        _ => format!("{base}/files/{}", file_record.key),
    };
    let mut body = json!({
        "kind": "file",
        "id": file_record.id,
        "key": file_record.key,
        "short_link": null,
        "address": address,
        "namespace": ns,
        "space": space_ref(&detail.space),
        "notice": null,
    });
    if let Some(requested) = version {
        let latest = detail
            .versions
            .iter()
            .map(|entry| match entry {
                FileVersion::Live { number, .. } => *number,
                FileVersion::Erased(erased) => erased.number,
            })
            .max()
            .unwrap_or(requested as u64);
        body["version"] = json!(requested);
        body["latest_version"] = json!(latest);
        if latest > requested as u64 {
            body["notice"] = json!(format!("A later version exists: version {latest}."));
        }
    }
    Ok(body)
}

async fn resolve_knowledge(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    slug: &str,
    path: &str,
    revision: Option<i64>,
) -> Result<Value, ToolError> {
    let target = KnowledgeTarget::from_reference(path.to_owned())
        .map_err(|_| ToolError::link_not_found())?;
    let entry = match revision {
        Some(version) => read_knowledge_version(state, caller, slug, target, version).await,
        None => read_knowledge_entry(state, caller, slug, target).await,
    }
    .map_err(|error| link_err(error.code(), error.into()))?;
    let space = entry.space.ok_or_else(ToolError::link_not_found)?;
    let web = &state.settings().web_base;
    let address = format!(
        "{}/knowledge/{}",
        space_address(web, &ns.slug, &space.slug),
        entry.path
    );
    Ok(json!({
        "kind": "knowledge",
        "id": entry.id,
        "key": entry.key,
        "path": entry.path,
        "short_link": null,
        "address": address,
        "namespace": ns,
        "space": space_ref(&space),
        "notice": null,
    }))
}

fn space_ref(space: &SpaceIdentity) -> Value {
    json!({"id": space.id, "slug": space.slug, "name": space.name})
}

fn goal_err(error: GoalError) -> ToolError {
    if matches!(error, GoalError::Database(_) | GoalError::Internal(_)) {
        ToolError::link_error("server.internal", error.into())
    } else {
        ToolError::link_not_found()
    }
}

fn link_err(code: &str, error: anyhow::Error) -> ToolError {
    ToolError::link_error(code, error)
}

fn parse_link(raw: &str, web_base: &str) -> Option<ParsedLink> {
    let web = Url::parse(web_base).ok()?;
    let head = raw.split(['/', '?', '#']).next().unwrap_or_default();
    let text = if raw.contains("://") {
        raw.to_owned()
    } else if head.contains(['.', ':'])
        || head.starts_with('[')
        || head.eq_ignore_ascii_case("localhost")
    {
        format!("{}://{raw}", web.scheme())
    } else {
        return None;
    };
    let url = Url::parse(&text).ok()?;
    let named = match url.host() {
        Some(Host::Domain(domain)) => valid_domain(domain),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => true,
        None => false,
    };
    if !named
        || !matches!(url.scheme(), "http" | "https")
        || raw_authority(raw).contains('@')
        || url.fragment().is_some()
        || (url.host_str(), url.port()) != (web.host_str(), web.port())
    {
        return None;
    }
    let mut parts: Vec<&str> = url.path_segments()?.collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    let base: Vec<&str> = web
        .path_segments()
        .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
        .unwrap_or_default();
    let rest = parts.strip_prefix(base.as_slice())?;
    let segments = rest
        .iter()
        .map(|part| decode(part))
        .collect::<Option<Vec<_>>>()?;
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    Some(match segments.as_slice() {
        [kind, token] if SHORT_KINDS.contains(&kind.as_str()) => ParsedLink::Short {
            kind: kind.clone(),
            token: token.clone(),
            query,
        },
        _ => ParsedLink::Address { segments, query },
    })
}

fn parse_target(rest: &[&str]) -> Option<Target> {
    Some(match rest {
        [] => Target::Space,
        [section] if SPACE_SECTIONS.contains(section) => Target::Space,
        ["goals", goal] | ["goals", goal, "live"] => Target::Goal(key_or_uuid(goal, 'G')?),
        ["tasks", key] | ["tasks", key, "live"] => Target::Task(task_key_or_id(key)?),
        ["knowledge", segment] => {
            Target::Knowledge(canonical_key(segment, 'K').unwrap_or_else(|| (*segment).to_owned()))
        }
        ["knowledge", path @ ..] if !path.is_empty() => Target::Knowledge(path.join("/")),
        ["files", file] => Target::File(key_or_uuid(file, 'F')?),
        ["files", task, name @ ..] if !name.is_empty() => {
            Target::File(format!("{}/{}", canonical_key(task, 'T')?, name.join("/")))
        }
        ["requests", key] => Target::Request(key_or_uuid(key, 'R')?),
        _ => return None,
    })
}

fn canonical_key(text: &str, letter: char) -> Option<String> {
    let (prefix, number) = text.split_once('-')?;
    let matches = prefix.len() == 1 && prefix.eq_ignore_ascii_case(&letter.to_string());
    positive(number)
        .filter(|_| matches)
        .map(|number| format!("{letter}-{number}"))
}

fn key_or_uuid(text: &str, letter: char) -> Option<String> {
    canonical_key(text, letter).or_else(|| Uuid::parse_str(text).ok().map(|_| text.to_owned()))
}

fn task_key_or_id(text: &str) -> Option<String> {
    canonical_key(text, 'T').or_else(|| decode_task_id(text).map(|_| text.to_owned()))
}

fn positive(text: &str) -> Option<i64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits || text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

fn has_query(query: &[(String, String)], name: &str) -> bool {
    query.iter().any(|(key, _)| key == name)
}

fn request_query(query: &[(String, String)]) -> Result<Option<String>, ToolError> {
    let Some((_, value)) = query.iter().find(|(key, _)| key == "request") else {
        return Ok(None);
    };
    key_or_uuid(value, 'R')
        .map(Some)
        .ok_or_else(ToolError::link_not_found)
}

fn version_query(query: &[(String, String)]) -> Result<Option<i64>, ToolError> {
    let mut values = query.iter().filter(|(key, _)| key == "v");
    let Some((_, value)) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(ToolError::link_not_found());
    }
    parse_file_version(value)
        .map(Some)
        .ok_or_else(ToolError::link_not_found)
}

fn revision_query(query: &[(String, String)]) -> Result<Option<i64>, ToolError> {
    let Some((_, value)) = query.iter().find(|(key, _)| key == "r") else {
        return Ok(None);
    };
    positive(value)
        .map(Some)
        .ok_or_else(ToolError::link_not_found)
}

fn decode(part: &str) -> Option<String> {
    let text = percent_decode_str(part).decode_utf8().ok()?;
    if matches!(text.as_ref(), "" | "." | "..") || text.contains(['/', '\0']) {
        return None;
    }
    Some(text.into_owned())
}

fn raw_authority(input: &str) -> &str {
    let rest = input.split_once("://").map_or(input, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}
