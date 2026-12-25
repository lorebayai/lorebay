use std::iter::once;

use lorebay_core::{
    Caller, FileAt, FileDetailBody, FileVersion, GoalError, GoalLink, KnowledgeEntry,
    KnowledgeError, KnowledgeTarget, LibraryState, LinkReadError, LinkedSpace, RequestLink,
    SpaceIdentity, SpaceNamespace, decode_task_id, get_goal, goal_link_error, goal_link_value,
    read_knowledge_entry, read_namespace, read_person_request, read_person_request_in_namespace,
    read_space, read_space_file_detail, read_space_link, read_task, request_link_value,
    resolve_short_link, space_address, space_link_json, space_link_value,
};
use lorebay_http::SERVER_INTERNAL;
use lorebay_types::{
    ParsedLink, ParsedShortLink, SPACE_LINK_SECTIONS, canonical_link_key, encoded_record_url,
    is_reserved, parse_file_version, parse_link_on_server, parse_link_url, positive_link_number,
};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::{Arguments, ToolError};

/// Resolves a pasted short link or web address of this server under the caller's read access.
pub(super) async fn open(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let raw = arguments.string("link")?;
    let web = Url::parse(&state.settings().web_base).map_err(|_| ToolError::link_not_found())?;
    let Some(url) = parse_link_url(&raw).map_err(|_| ToolError::link_not_found())? else {
        return Err(ToolError::link_not_found());
    };
    match parse_link_on_server(&raw, &url, &web).ok_or_else(ToolError::link_not_found)? {
        ParsedLink::Short(short) => open_short(state, caller, &short).await,
        ParsedLink::Address(address) => {
            open_address(state, caller, (&address.segments, &address.query)).await
        }
    }
}

enum Target {
    File(Vec<String>),
    Goal(String),
    Knowledge(Vec<String>),
    Request(String),
    Space,
    Task(String),
}

struct SpaceRef<'a> {
    namespace: &'a SpaceNamespace,
    slug: &'a str,
}

async fn open_short(
    state: &LibraryState,
    caller: &Caller,
    short: &ParsedShortLink,
) -> Result<Value, ToolError> {
    if short.kind != "s" && has_query(&short.query, "compare") {
        return Err(ToolError::link_not_found());
    }
    let version = if short.kind == "g" {
        version_query(&short.query)?
    } else if short.kind != "s" && has_query(&short.query, "v") {
        return Err(ToolError::link_not_found());
    } else {
        None
    };
    if short.kind == "s" && has_query(&short.query, "request") {
        let link = read_space_link(state, caller, &short.token)
            .await
            .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
        let ns = link.namespace.clone();
        let space_id = match &link.space {
            LinkedSpace::Member(space) => space.id.clone(),
            LinkedSpace::Found(space) => space.id.clone(),
        };
        let key = request_query(&short.query)?.ok_or_else(ToolError::link_not_found)?;
        let space_ref = SpaceRef {
            namespace: &ns,
            slug: &space_id,
        };
        let mut request = resolve_request(state, caller, &space_ref, &key).await?;
        request["target"] = space_link_json(&state.settings().web_base, &short.token, link);
        return Ok(request);
    }
    resolve_short_link(state, caller, &short.kind, &short.token, version)
        .await
        .map_err(ToolError::from)
}

async fn open_address(
    state: &LibraryState,
    caller: &Caller,
    (segments, query): (&[String], &[(String, String)]),
) -> Result<Value, ToolError> {
    let parts: Vec<&str> = segments.iter().map(String::as_str).collect();
    if has_query(query, "compare") {
        return Err(ToolError::link_not_found());
    }
    if let [namespace] = parts.as_slice() {
        if is_reserved(namespace) {
            return Err(ToolError::link_not_found());
        }
        let key = request_query(query)?.ok_or_else(ToolError::link_not_found)?;
        let ns = load_namespace(state, caller, namespace).await?;
        return resolve_namespace_request(state, caller, &ns, &key).await;
    }
    let [namespace, slug, rest @ ..] = parts.as_slice() else {
        return Err(ToolError::link_not_found());
    };
    if is_reserved(namespace) || *slug == "settings" {
        return Err(ToolError::link_not_found());
    }
    let ns = load_namespace(state, caller, namespace).await?;
    let space_ref = SpaceRef {
        namespace: &ns,
        slug,
    };
    let target = parse_target(rest).ok_or_else(ToolError::link_not_found)?;
    if !matches!(target, Target::Goal(_) | Target::File(_)) && has_query(query, "v") {
        return Err(ToolError::link_not_found());
    }
    let request = request_query(query)?;
    open_target(state, caller, &space_ref, (target, query), request).await
}

async fn open_target(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
    (target, query): (Target, &[(String, String)]),
    request: Option<String>,
) -> Result<Value, ToolError> {
    let resolved = match target {
        Target::Space => match request {
            Some(key) => return resolve_request(state, caller, space_ref, &key).await,
            None => return resolve_space(state, caller, space_ref).await,
        },
        Target::Request(key) => return resolve_request(state, caller, space_ref, &key).await,
        Target::Task(task) => resolve_task(state, caller, space_ref, &task).await?,
        Target::Goal(goal) => {
            resolve_goal(state, caller, space_ref, (&goal, version_query(query)?)).await?
        }
        Target::File(parts) => {
            let version = version_query(query)?;
            resolve_file(state, caller, space_ref, (&parts, version)).await?
        }
        Target::Knowledge(parts) => {
            let revision = revision_query(query)?;
            resolve_knowledge(state, caller, space_ref, (&parts, revision)).await?
        }
    };
    match request {
        Some(key) => {
            let mut body = resolve_request(state, caller, space_ref, &key).await?;
            body["target"] = resolved;
            Ok(body)
        }
        None => Ok(resolved),
    }
}

async fn load_namespace(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<SpaceNamespace, ToolError> {
    let ns = read_namespace(state, caller, namespace)
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
    Ok(SpaceNamespace {
        id: ns.id,
        slug: ns.slug,
    })
}

async fn resolve_namespace_request(
    state: &LibraryState,
    caller: &Caller,
    ns: &SpaceNamespace,
    key: &str,
) -> Result<Value, ToolError> {
    let request = read_person_request_in_namespace(state, caller, key)
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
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

async fn resolve_space(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
) -> Result<Value, ToolError> {
    let space = read_space(state, caller, space_ref.slug)
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
    let short_link = space.short_link.clone();
    Ok(space_link_value(
        &state.settings().web_base,
        short_link.as_deref(),
        space_ref.namespace,
        LinkedSpace::Member(Box::new(space)),
    ))
}

async fn resolve_request(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
    key: &str,
) -> Result<Value, ToolError> {
    let request = read_person_request(state, caller, space_ref.slug, key)
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
    let short_link = request.details.short_link.clone();
    let link = RequestLink {
        id: request.details.id,
        key: request.details.key,
        namespace: space_ref.namespace.clone(),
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
    space_ref: &SpaceRef<'_>,
    task: &str,
) -> Result<Value, ToolError> {
    let read = read_task(state, caller, space_ref.slug, task, None)
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
    let web = &state.settings().web_base;
    let address = format!(
        "{}/tasks/{}",
        space_address(web, &space_ref.namespace.slug, &read.space.slug),
        read.task.key
    );
    Ok(json!({
        "kind": "task",
        "task_id": read.task.task_id.expose(),
        "key": read.task.key,
        "short_link": null,
        "address": address,
        "namespace": space_ref.namespace,
        "space": space_identity_json(&read.space),
        "notice": null,
    }))
}

async fn resolve_goal(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
    (goal, version): (&str, Option<i64>),
) -> Result<Value, ToolError> {
    let read = get_goal(state, caller, space_ref.slug, goal, version)
        .await
        .map_err(goal_err)?;
    let space = read_space(state, caller, &read.goal.space.id.to_string())
        .await
        .map_err(|error| ToolError::link_error(error.code(), error.into()))?;
    let versions = match version {
        Some(requested) => {
            let current = get_goal(state, caller, space_ref.slug, goal, None)
                .await
                .map_err(goal_err)?;
            Some((requested, current.goal.terms.version))
        }
        None => None,
    };
    let short_link = read.goal.short_link.clone();
    let link = GoalLink {
        goal: read.goal,
        namespace: space_ref.namespace.clone(),
        space: SpaceIdentity::builder()
            .id(space.id)
            .slug(space.slug)
            .name(space.name)
            .state(space.state)
            .archived_by(space.archived_by)
            .archived_at(space.archived_at)
            .hold(space.hold)
            .build(),
    };
    Ok(goal_link_value(
        &state.settings().web_base,
        Some(&short_link),
        link,
        versions,
    ))
}

async fn resolve_file(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
    (parts, version): (&[String], Option<i64>),
) -> Result<Value, ToolError> {
    let file = parts.join("/");
    let at = FileAt::builder()
        .space(space_ref.slug)
        .file(file.as_str())
        .build();
    let detail = read_space_file_detail(state, caller, at, version)
        .await
        .map_err(|error| {
            if error.retry_after().is_some() {
                ToolError::from(error)
            } else {
                ToolError::link_error(error.code(), error.into())
            }
        })?;
    let FileDetailBody::Live(detail) = detail else {
        return Err(ToolError::link_not_found());
    };
    let web = &state.settings().web_base;
    let file_record = &detail.file.file;
    let prefix = [
        space_ref.namespace.slug.as_str(),
        &detail.space.slug,
        "files",
    ];
    let address = file_address(
        web,
        &prefix,
        detail.task.as_ref().map(|task| task.key.as_str()),
        (file_record.file_name.as_deref(), file_record.key.as_str()),
    )
    .ok_or_else(ToolError::link_not_found)?;
    let mut body = json!({
        "kind": "file",
        "id": file_record.id,
        "key": file_record.key,
        "short_link": null,
        "address": address,
        "namespace": space_ref.namespace,
        "space": space_identity_json(&detail.space),
        "notice": null,
    });
    if let Some(requested) = version {
        attach_file_version(&mut body, &detail.versions, requested);
    }
    Ok(body)
}

fn file_address(
    web: &str,
    prefix: &[&str; 3],
    task_key: Option<&str>,
    (file_name, file_key): (Option<&str>, &str),
) -> Option<String> {
    if let (Some(task), Some(name)) = (task_key, file_name) {
        let segments: Vec<&str> = once(task).chain(name.split('/')).collect();
        if segments
            .iter()
            .all(|segment| !matches!(*segment, "" | "." | ".."))
        {
            return encoded_record_url(web, prefix, &segments);
        }
    }
    encoded_record_url(web, prefix, &[file_key])
}

fn attach_file_version(body: &mut Value, versions: &[FileVersion], requested: i64) {
    let latest = versions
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

async fn resolve_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space_ref: &SpaceRef<'_>,
    (parts, revision): (&[String], Option<i64>),
) -> Result<Value, ToolError> {
    let full = parts.join("/");
    let entry = match read_knowledge_target(state, caller, space_ref.slug, &full).await {
        Ok(entry) => entry,
        Err(error) if error.code() != SERVER_INTERNAL.code => {
            let [parent @ .., last] = parts else {
                return Err(ToolError::link_not_found());
            };
            if parent.is_empty() || last != "history" {
                return Err(ToolError::link_not_found());
            }
            let parent_path = parent.join("/");
            read_knowledge_target(state, caller, space_ref.slug, &parent_path)
                .await
                .map_err(|error| ToolError::link_error(error.code(), error.into()))?
        }
        Err(error) => return Err(ToolError::link_error(error.code(), error.into())),
    };
    if let Some(requested) = revision
        && entry.version.is_none_or(|latest| requested > latest)
    {
        return Err(ToolError::link_not_found());
    }
    let space = entry.space.ok_or_else(ToolError::link_not_found)?;
    let path_parts: Vec<&str> = entry.path.split('/').collect();
    let address = encoded_record_url(
        &state.settings().web_base,
        &[&space_ref.namespace.slug, &space.slug, "knowledge"],
        &path_parts,
    )
    .ok_or_else(ToolError::link_not_found)?;
    let mut body = json!({
        "kind": "knowledge",
        "id": entry.id,
        "key": entry.key,
        "path": entry.path,
        "short_link": null,
        "address": address,
        "namespace": space_ref.namespace,
        "space": space_identity_json(&space),
        "notice": null,
    });
    if let (Some(requested), Some(latest)) = (revision, entry.version) {
        body["version"] = json!(requested);
        body["latest_version"] = json!(latest);
        if latest > requested {
            body["notice"] = json!(format!("A later version exists: version {latest}."));
        }
    }
    Ok(body)
}

async fn read_knowledge_target(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    path: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let target = KnowledgeTarget::from_reference(path.to_owned())?;
    read_knowledge_entry(state, caller, space, target).await
}

fn space_identity_json(space: &SpaceIdentity) -> Value {
    json!({"id": space.id, "slug": space.slug, "name": space.name})
}

fn goal_err(error: GoalError) -> ToolError {
    match goal_link_error(error) {
        LinkReadError::Internal(error) => ToolError::link_internal(error),
        LinkReadError::NotFound => ToolError::link_not_found(),
    }
}

fn parse_target(rest: &[&str]) -> Option<Target> {
    Some(match rest {
        [] => Target::Space,
        [section] if SPACE_LINK_SECTIONS.contains(section) => Target::Space,
        ["goals", goal] | ["goals", goal, "live"] => Target::Goal(key_or_uuid(goal, 'G')?),
        ["tasks", key] | ["tasks", key, "live"] => Target::Task(task_key_or_id(key)?),
        ["knowledge", segment] => Target::Knowledge(vec![
            canonical_link_key(segment, 'K').unwrap_or_else(|| (*segment).to_owned()),
        ]),
        ["knowledge", path @ ..] if !path.is_empty() => {
            Target::Knowledge(path.iter().map(|segment| (*segment).to_owned()).collect())
        }
        ["files", file] => Target::File(vec![key_or_uuid(file, 'F')?]),
        ["files", task, name @ ..] if !name.is_empty() => {
            let mut parts = vec![canonical_link_key(task, 'T')?];
            parts.extend(name.iter().map(|segment| (*segment).to_owned()));
            Target::File(parts)
        }
        ["requests", key] => Target::Request(key_or_uuid(key, 'R')?),
        _ => return None,
    })
}

fn key_or_uuid(text: &str, letter: char) -> Option<String> {
    canonical_link_key(text, letter).or_else(|| Uuid::parse_str(text).ok().map(|_| text.to_owned()))
}

fn task_key_or_id(text: &str) -> Option<String> {
    canonical_link_key(text, 'T').or_else(|| decode_task_id(text).map(|_| text.to_owned()))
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
    positive_link_number(value)
        .map(Some)
        .ok_or_else(ToolError::link_not_found)
}
