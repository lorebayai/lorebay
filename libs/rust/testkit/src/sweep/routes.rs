use anyhow::{Context, Result, ensure};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::{AuthKind, OrgHandle, PersonHandle, RunningServer, SetupLinks, TokenHandle};

use super::mcp::tool;
use super::{Ledger, record, text};

// Audited against auth::routes, web_api::routes and file_routes. The dynamic
// OpenAPI gate below catches documented additions missing from this table.
pub const NAMESPACE_ROUTES: &[(&str, &str)] = &[
    ("DELETE", "/v1/namespaces/{namespace}/people/{person}"),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    ),
    ("GET", "/v1/namespaces/{namespace}"),
    ("GET", "/v1/namespaces/{namespace}/agents"),
    ("GET", "/v1/namespaces/{namespace}/people"),
    ("GET", "/v1/namespaces/{namespace}/requests"),
    ("GET", "/v1/namespaces/{namespace}/requests/{request}"),
    ("GET", "/v1/namespaces/{namespace}/spaces"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/files"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/content",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/knowledge"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/members"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/requests"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
    ),
    ("PATCH", "/v1/namespaces/{namespace}/people/{person}"),
    ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}"),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/agents/{agent}/disconnect",
    ),
    ("POST", "/v1/namespaces/{namespace}/people"),
    ("POST", "/v1/namespaces/{namespace}/sign-ins"),
    ("POST", "/v1/namespaces/{namespace}/spaces"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/members"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
    ),
    ("GET", "/v1/namespaces/{namespace}/inbox/counts"),
];

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Target {
    pub namespace: OrgHandle,
    pub owner: PersonHandle,
    pub agent: TokenHandle,
    pub space: Value,
    pub task: Value,
    pub entry: Value,
    pub request: Value,
    pub file: Value,
    pub store: Value,
    pub person_id: String,
    pub agent_name: String,
}

impl Target {
    pub fn path(&self, template: &str) -> Result<String> {
        Ok(template
            .replace("{namespace}", &self.namespace.slug)
            .replace("{space}", text(&self.space, "slug")?)
            .replace("{task}", text(&self.task, "key")?)
            .replace("{entry}", text(&self.entry, "key")?)
            .replace("{request}", text(&self.request, "key")?)
            .replace("{proposal}", text(&self.request["proposals"][0], "id")?)
            .replace("{file}", text(&self.file, "key")?)
            .replace("{member}", &self.owner.username)
            .replace("{person}", &self.person_id)
            .replace("{agent}", &self.agent_name))
    }

    pub async fn snapshot(&self, server: &RunningServer) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        for suffix in ["spaces", "people", "agents"] {
            let path = format!("/v1/namespaces/{}/{suffix}", self.namespace.slug);
            values.push(read(server, &path, &self.owner.browser).await?);
        }
        for suffix in [
            "",
            "/tasks",
            "/knowledge",
            "/members",
            "/requests",
            "/files",
        ] {
            let path = self.path(&format!(
                "/v1/namespaces/{{namespace}}/spaces/{{space}}{suffix}"
            ))?;
            values.push(read(server, &path, &self.owner.browser).await?);
        }
        for template in [
            "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}?include=outline",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
        ] {
            values.push(read(server, &self.path(template)?, &self.owner.browser).await?);
        }
        Ok(values)
    }
}

pub async fn provision(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<Target> {
    let space = provision_space(server, owner, namespace).await?;
    let agent = server
        .host
        .mint_token(owner, namespace, AuthKind::AgentSignIn)
        .await?;
    let task = tool(
        server,
        namespace,
        &agent,
        "create_task",
        json!({"space_id":space["id"], "title":"tenant-private-marker"}),
    )
    .await?;
    let base = format!(
        "/v1/namespaces/{}/spaces/{}",
        namespace.slug,
        text(&space, "slug")?
    );
    let entry = created(server.request(Method::POST, &format!("{base}/knowledge"), Some(&owner.browser))
        .json(&json!({"path":"private.md", "summary":"private knowledge", "content":"tenant-private-marker"})).send().await?).await?;
    let request = tool(
        server,
        namespace,
        &agent,
        "create_request",
        json!({"task_id":task["task_id"], "action":"create", "path":"proposed.md",
            "summary":"private proposal", "content":"tenant-private-marker"}),
    )
    .await?;
    let (file, store) = provision_files(server, namespace, &agent, &task).await?;
    let (person_id, agent_name) = identifiers(server, owner, namespace).await?;
    Ok(Target::builder()
        .namespace(namespace.clone())
        .owner(owner.clone())
        .agent(agent)
        .space(space)
        .task(task)
        .entry(entry)
        .request(request)
        .file(file)
        .store(store)
        .person_id(person_id)
        .agent_name(agent_name)
        .build())
}

pub async fn namespace_routes(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let before = target.snapshot(server).await?;
    for (method, template) in NAMESPACE_ROUTES {
        let path = target.path(template)?;
        let method = Method::from_bytes(method.as_bytes())?;
        for base in [&server.internal, &server.public_api] {
            // Sign-in consent and inbox are Internal-only.
            let mut request = server
                .client
                .request(method.clone(), format!("{base}{path}"))
                .header("Lorebay-Client-Address", "127.0.0.1")
                .bearer_auth(&outsider.bearer);
            request = if template.ends_with("/files/{file}/upload") {
                request
                    .header("content-type", "application/octet-stream")
                    .body(Vec::new())
            } else if method == Method::POST && template.ends_with("/people") {
                request.json(&json!({"setup_link":"019b0200-0000-7000-8000-000000000099", "revision":1, "code":"unknown"}))
            } else if matches!(method, Method::POST | Method::PATCH | Method::PUT) {
                request.json(&json!({}))
            } else {
                request
            };
            let response = request.send().await?;
            namespace_response(
                response,
                target,
                (&method, template, base == &server.public_api),
                outsider.kind,
                server.host.setup_links(),
            )
            .await
            .with_context(|| format!("{} {path} on {base}", method))?;
        }
        record(ledger, method.as_str(), template);
    }
    ensure!(
        target.snapshot(server).await? == before,
        "foreign HTTP calls changed target state"
    );
    Ok(())
}

pub async fn openapi_complete(server: &RunningServer, ledger: &Ledger) -> Result<()> {
    let document: Value = server
        .request(Method::GET, "/openapi.json", None)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    for (path, operations) in document["paths"].as_object().context("OpenAPI paths")? {
        for method in operations.as_object().context("OpenAPI operations")?.keys() {
            if [
                "get", "post", "put", "patch", "delete", "head", "options", "trace",
            ]
            .contains(&method.as_str())
            {
                ensure!(
                    ledger.contains(&format!("{} {path}", method.to_uppercase())),
                    "unexecuted OpenAPI route: {method} {path}"
                );
            }
        }
    }
    Ok(())
}

pub async fn read(server: &RunningServer, path: &str, token: &TokenHandle) -> Result<Value> {
    let response = server
        .request(Method::GET, path, Some(token))
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status == StatusCode::OK, "GET {path}: {status} {body}");
    Ok(body)
}

pub async fn created(response: Response) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status == StatusCode::CREATED, "create: {status} {body}");
    Ok(body)
}

pub fn successful_tool(result: Value) -> Result<Value> {
    ensure!(result["isError"] == false, "tool failed: {result}");
    Ok(result["structuredContent"].clone())
}

pub async fn denied(response: Response, kind: AuthKind) -> Result<()> {
    let status = response.status();
    let body: Value = response.json().await?;
    let not_found = status == StatusCode::NOT_FOUND && body["code"] == "not_found.generic";
    let person_only = kind == AuthKind::AgentSignIn
        && status == StatusCode::FORBIDDEN
        && body["code"] == "caller.person_only";
    ensure!(
        not_found || person_only,
        "isolation refusal: {status} {body}"
    );
    ensure!(
        !body.to_string().contains("tenant-private-marker"),
        "private content in problem"
    );
    Ok(())
}

pub async fn problem(response: Response, expected: StatusCode, code: &str) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(
        status == expected && body["code"] == code,
        "expected {expected} {code}, got {status}: {body}"
    );
    Ok(body)
}

async fn identifiers(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<(String, String)> {
    let people = read(
        server,
        &format!("/v1/namespaces/{}/people", namespace.slug),
        &owner.browser,
    )
    .await?;
    let person = people["items"]
        .as_array()
        .context("people")?
        .iter()
        .find(|person| person["username"] == owner.username)
        .context("owner person")?;
    let agents = read(
        server,
        &format!("/v1/namespaces/{}/agents", namespace.slug),
        &owner.browser,
    )
    .await?;
    Ok((
        text(person, "id")?.to_owned(),
        text(&agents["items"][0], "name")?.to_owned(),
    ))
}

async fn provision_files(
    server: &RunningServer,
    namespace: &OrgHandle,
    agent: &TokenHandle,
    task: &Value,
) -> Result<(Value, Value)> {
    let file = tool(
        server,
        namespace,
        agent,
        "upload_file",
        json!({"task_id":task["task_id"], "name":"private.txt", "description":"private file",
            "size":21, "content":"tenant-private-marker", "encoding":"utf-8"}),
    )
    .await?;
    let store = tool(
        server,
        namespace,
        agent,
        "upload_file",
        json!({"task_id":task["task_id"],
        "name":"pending.txt", "description":"pending file", "size":6}),
    )
    .await?;
    Ok((file, store))
}

async fn namespace_response(
    response: Response,
    target: &Target,
    (method, template, public): (&Method, &str, bool),
    kind: AuthKind,
    setup_links: SetupLinks,
) -> Result<()> {
    if template.ends_with("/inbox/counts") && !public {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
        return Ok(());
    }
    if public && kind == AuthKind::BrowserSession {
        if template.ends_with("/sign-ins") || template.ends_with("/inbox/counts") {
            problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
        } else {
            problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await?;
        }
        return Ok(());
    }
    if *method == Method::POST && template.ends_with("/people") && kind == AuthKind::BrowserSession
    {
        let (status, code) = if target.namespace.id == target.owner.personal.id {
            (StatusCode::CONFLICT, "tenant.personal_namespace")
        } else {
            setup_links.refusal()
        };
        problem(response, status, code).await?;
        return Ok(());
    }
    if *method == Method::POST && template.ends_with("/people") && kind != AuthKind::BrowserSession
    {
        problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await?;
        return Ok(());
    }
    denied(response, kind).await?;
    Ok(())
}

pub(super) async fn provision_space(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<Value> {
    let path = format!("/v1/namespaces/{}/spaces", namespace.slug);
    let space = created(
        server
            .request(Method::POST, &path, Some(&owner.browser))
            .json(&json!({"name":"Private sweep space", "summary":"tenant-private-marker"}))
            .send()
            .await?,
    )
    .await?;
    Ok(space)
}

pub(super) async fn discovery(server: &RunningServer) -> Result<Value> {
    Ok(server
        .request(Method::GET, "/v1/discovery", None)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
