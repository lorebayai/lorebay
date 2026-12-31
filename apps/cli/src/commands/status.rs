use chrono::{SecondsFormat, Utc};
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::Url;

use crate::agent_shell::{self, AgentShell, Source};
use crate::args::Page;
use crate::cli_env::DEFAULT_REQUEST_TIMEOUT;
use crate::constants::{
    AGENT_DISCONNECTED, AGENT_NO_SPACE, CODE, DEFAULT_DEVICE_NAME, DETAIL, NAMESPACES,
    SPACE_SPONSOR_REMOVED,
};
use crate::credentials::{self, Credential, Session, SignIn, Store};
use crate::device::{current_device_name, read_named};
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http, invalid_response, login_address, required_text};
use crate::links::authority;
use crate::output::Outcome;

use super::api_path;

pub(super) async fn run(store: &Store) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_status(store, agent).await;
    }
    if let Some(sign_in) = &store.token {
        let Credential::Token(token) = &sign_in.credential else {
            return Err(invalid_response());
        };
        let server = ServerSummary::read(token.discovery.clone())?;
        let session = store.session()?;
        return signed_in(&Http::for_session(&session)?, &session, server).await;
    }
    let saved = store.read()?;
    let Some(current) = &saved.current else {
        let detail = "Not signed in. Run lorebay login --server <server>.";
        let body = json!({"server": null, "sign_in": null, (DETAIL): detail});
        return Ok(Outcome::sentence(body, detail));
    };
    // With no current sign-in among several this is refused here, before any call.
    let sign_in = store.load()?;
    let request_timeout = sign_in
        .as_ref()
        .map_or(DEFAULT_REQUEST_TIMEOUT, |s| s.limits().request_timeout);
    let discovery = Http::with_timeout(store.env, request_timeout)?
        .discover(&current.server)
        .await?;
    let limits = discovery.limits.clone();
    let server = ServerSummary::read(discovery)?;
    let Some(mut sign_in) = sign_in else {
        let ServerSummary { host, address, .. } = &server;
        let detail = format!("Not signed in to {host}. Run lorebay login --server {address}.");
        let body = json!({"server": server.record, "sign_in": null, (DETAIL): detail});
        return Ok(Outcome::sentence(body, detail).with_human_header(server.line));
    };
    let fetched_at = credentials::now();
    store
        .patch_limits(sign_in.id, limits.clone(), fetched_at)
        .await?;
    sign_in.limits = limits;
    sign_in.limits_fetched_at = Some(fetched_at);
    let session = Session::builder()
        .store(store.clone())
        .sign_in(SignIn::from(sign_in))
        .build();
    let http = Http::for_session(&session)?;
    signed_in(&http, &session, server).await
}

async fn agent_status(store: &Store, agent: &AgentShell) -> Result<Outcome> {
    let server = ServerSummary::read(agent.discovery.clone())?;
    let names = agent_shell::read_names(store, agent).await?;
    let session = store.session()?;
    let (ns_label, ns_record, notice) = agent_namespace(&session).await?;
    let mut sign_in = json!({
        "agent": {"id": agent.id.to_string(), "name": names.agent},
        "person": {"id": names.sponsor_id, "name": names.sponsor_name},
        "namespace": ns_record,
    });
    let (kind, acting, through) = match &agent.source {
        Source::Run(_) => ("unattended_run", names.agent, "unattended run".to_owned()),
        Source::Shell(shell) => {
            let (tool_short, tool_long) = shell.tool.names();
            sign_in["tool"] = json!(shell.tool);
            (
                "agent_connection",
                format!("{} ({tool_short})", names.agent),
                format!("through {tool_long}'s connection"),
            )
        }
    };
    sign_in["kind"] = json!(kind);
    let line = format!(
        "Signed in as {acting} for {} in {ns_label} · {through}",
        names.sponsor_name
    );
    let mut body = json!({"server": server.record, "sign_in": sign_in});
    if let Some(notice) = &notice {
        body["notice"] = json!(notice);
    }
    let outcome = Outcome::sentence(body, line).with_human_header(server.line);
    Ok(match notice {
        Some(notice) => outcome.with_human_footer(notice),
        None => outcome,
    })
}

async fn agent_namespace(session: &Session) -> Result<(String, Value, Option<String>)> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace])?;
    match Http::for_session(session)?
        .authorized(session, Method::GET, &path, None)
        .await
    {
        Ok(namespace) => {
            let name = required_text(&namespace, "name")?.to_owned();
            Ok((name, namespace_record(&namespace)?, None))
        }
        Err(Failure::Server { body, .. })
            if matches!(
                body[CODE].as_str(),
                Some(AGENT_NO_SPACE | AGENT_DISCONNECTED | SPACE_SPONSOR_REMOVED)
            ) =>
        {
            let slug = &session.sign_in.slug;
            let notice = match body[CODE].as_str() {
                Some(AGENT_DISCONNECTED | SPACE_SPONSOR_REMOVED) => {
                    Some(required_text(&body, DETAIL)?.to_owned())
                }
                _ => None,
            };
            Ok((
                slug.clone(),
                json!({"id": null, "slug": slug, "name": null}),
                notice,
            ))
        }
        Err(error) => Err(error),
    }
}

async fn signed_in(http: &Http, session: &Session, server: ServerSummary) -> Result<Outcome> {
    let (namespace, person) = read_named(&session.sign_in.namespace, async |path: String| {
        http.authorized(session, Method::GET, &path, None).await
    })
    .await?;
    let id = required_text(&namespace, "id")?;
    let slug = required_text(&namespace, "slug")?;
    session
        .store
        .keep_slugs(&session.sign_in, &[(id, slug)])
        .await?;
    let person_id = required_text(&namespace, "person_id")?;
    // The server records a use only to the hour and returns it nowhere.
    let used = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let person = required_text(&person, "name")?;
    let namespace_name = required_text(&namespace, "name")?;
    if matches!(&session.sign_in.credential, Credential::Token(_)) {
        return token_signed_in(
            session,
            server,
            (&namespace, &person.to_owned(), person_id, namespace_name),
        )
        .await;
    }
    let Credential::Person(cli_sign_in) = &session.sign_in.credential else {
        return Err(invalid_response());
    };
    let device = cli_sign_in
        .device
        .clone()
        .or_else(|| current_device_name(cli_sign_in.limits().device_name_max_chars))
        .unwrap_or_else(|| DEFAULT_DEVICE_NAME.to_owned());
    let line =
        format!("Signed in as {person} in {namespace_name} · CLI sign-in {device} · used now");
    let body = json!({"server": server.record, "sign_in": {
        "kind": "cli_sign_in",
        "person": {"id": person_id, "name": person},
        "namespace": namespace_record(&namespace)?,
        "device": device,
        "last_used_at": used,
    }});
    Ok(Outcome::sentence(body, line).with_human_header(server.line))
}

async fn token_signed_in(
    session: &Session,
    server: ServerSummary,
    (namespace, person, person_id, namespace_name): (&Value, &String, &str, &str),
) -> Result<Outcome> {
    let listing = super::pages::Listing::builder()
        .path(api_path(&[
            NAMESPACES,
            &session.sign_in.namespace,
            "tokens",
        ])?)
        .command(String::new())
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let mut page = Page { after: None };
    loop {
        let body = super::pages::read_page(session, &page, &listing).await?;
        let token = body["items"]
            .as_array()
            .ok_or_else(invalid_response)?
            .iter()
            .find(|row| row["kind"] == "token" && row["current"] == true);
        if let Some(token) = token {
            let name = required_text(token, "name")?;
            let line =
                format!("Signed in as {person} in {namespace_name} · token {name} · used now");
            let body = json!({"server":server.record,"sign_in":{"kind":"token","person":{"id":person_id,"name":person},"namespace":namespace_record(namespace)?,"token":{"id":token["id"],"name":name},"last_used_at":token["last_used_at"]}});
            return Ok(Outcome::sentence(body, line).with_human_header(server.line));
        }
        page.after = Some(required_text(&body, "next_cursor")?.to_owned());
    }
}

fn namespace_record(namespace: &Value) -> Result<Value> {
    let mut record = json!({
        "id": required_text(namespace, "id")?,
        "slug": required_text(namespace, "slug")?,
        "name": required_text(namespace, "name")?,
        "kind": required_text(namespace, "kind")?,
    });
    if let Some(person_name) = namespace.get("person_name") {
        record["person_name"] = person_name.clone();
    }
    Ok(record)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ServerSummary {
    host: String,
    address: String,
    line: String,
    record: Value,
}

impl ServerSummary {
    fn read(discovery: Discovery) -> Result<Self> {
        let web = Url::parse(&discovery.bases.web).map_err(|_| invalid_response())?;
        let host = authority(&web);
        let edition = discovery
            .edition
            .filter(|edition| !edition.is_empty())
            .ok_or_else(invalid_response)?;
        let names: Vec<_> = discovery
            .extensions
            .ok_or_else(invalid_response)?
            .into_iter()
            .map(|extension| extension.name)
            .collect();
        let listed = if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ").replace('_', "-")
        };
        Ok(Self::builder()
            .line(format!("{host} · {edition} · extensions: {listed}"))
            .record(json!({"host": host, "edition": edition, "extensions": names}))
            .host(host)
            .address(login_address(&web))
            .build())
    }
}
