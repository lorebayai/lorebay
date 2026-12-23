use chrono::{SecondsFormat, Utc};
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};

use crate::agent_shell::{self, AgentShell};
use crate::constants::{AGENT_NO_SPACE, CODE, DEFAULT_DEVICE_NAME, DETAIL, NAMESPACES};
use crate::credentials::{Credential, Session, SignIn, Store};
use crate::device::current_device_name;
use crate::error::{Failure, Result};
use crate::http::{Discovery, Http, invalid_response, login_address};
use crate::links::authority;
use crate::output::Outcome;

use super::api_path;

pub(super) async fn run(store: &Store) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_status(store, agent).await;
    }
    let saved = store.read()?;
    let Some(address) = saved.current_server.as_deref() else {
        let detail = "Not signed in. Run lorebay login --server <server>.";
        let body = json!({"server": null, "sign_in": null, (DETAIL): detail});
        return Ok(Outcome::sentence(body, detail));
    };
    // Several namespaces are refused here, before any call.
    let sign_in = store.select(&saved)?;
    let http = Http::new()?;
    let server = ServerSummary::read(http.discover(address).await?)?;
    let Some(sign_in) = sign_in else {
        let ServerSummary { host, address, .. } = &server;
        let detail = format!("Not signed in to {host}. Run lorebay login --server {address}.");
        let body = json!({"server": server.record, "sign_in": null, (DETAIL): detail});
        return Ok(Outcome::sentence(body, detail).with_human_header(server.line));
    };
    let session = Session::builder()
        .store(store.clone())
        .sign_in(SignIn::from(sign_in))
        .build();
    signed_in(&http, &session, server).await
}

async fn agent_status(store: &Store, agent: &AgentShell) -> Result<Outcome> {
    let server = ServerSummary::read(agent.discovery.clone())?;
    let names = agent_shell::read_names(store, agent).await?;
    let session = store.session()?;
    let namespace_slug = session.sign_in.namespace.as_str();
    let path = api_path(&[NAMESPACES, namespace_slug])?;
    let (ns_label, ns_record) = match Http::new()?
        .authorized(&session, Method::GET, &path, None)
        .await
    {
        Ok(namespace) => {
            let name = required(&namespace, "name")?.to_owned();
            let record = json!({
                "id": required(&namespace, "id")?,
                "slug": required(&namespace, "slug")?,
                "name": name,
            });
            (name, record)
        }
        Err(Failure::Server { body, .. }) if body[CODE] == AGENT_NO_SPACE => (
            namespace_slug.to_owned(),
            json!({"id": null, "slug": namespace_slug, "name": null}),
        ),
        Err(error) => return Err(error),
    };
    let (tool_short, tool_long) = agent.tool.names();
    let line = format!(
        "Signed in as {} ({tool_short}) for {} in {ns_label} · through {tool_long}'s connection",
        names.agent, names.sponsor_name
    );
    let body = json!({"server": server.record, "sign_in": {
        "kind": "agent_connection",
        "agent": {"id": agent.id.to_string(), "name": names.agent},
        "person": {"id": names.sponsor_id, "name": names.sponsor_name},
        "namespace": ns_record,
        "tool": agent.tool,
    }});
    Ok(Outcome::sentence(body, line).with_human_header(server.line))
}

async fn signed_in(http: &Http, session: &Session, server: ServerSummary) -> Result<Outcome> {
    let namespace_slug = session.sign_in.namespace.as_str();
    let path = api_path(&[NAMESPACES, namespace_slug])?;
    let namespace = http.authorized(session, Method::GET, &path, None).await?;
    let person_id = required(&namespace, "person_id")?;
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("person_id", person_id)
        .finish();
    let path = api_path(&[NAMESPACES, namespace_slug, "people"])?;
    let people = http
        .authorized(session, Method::GET, &format!("{path}?{query}"), None)
        .await?;
    // The server records a use only to the hour and returns it nowhere.
    let used = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let person = required(&people["items"][0], "name")?;
    let namespace_name = required(&namespace, "name")?;
    let Credential::Person(cli_sign_in) = &session.sign_in.credential else {
        return Err(invalid_response());
    };
    let device = cli_sign_in
        .device
        .clone()
        .or_else(current_device_name)
        .unwrap_or_else(|| DEFAULT_DEVICE_NAME.to_owned());
    let line =
        format!("Signed in as {person} in {namespace_name} · CLI sign-in {device} · used now");
    let body = json!({"server": server.record, "sign_in": {
        "kind": "cli_sign_in",
        "person": {"id": person_id, "name": person},
        "namespace": {"id": required(&namespace, "id")?,
            "slug": required(&namespace, "slug")?, "name": namespace_name},
        "device": device,
        "last_used_at": used,
    }});
    Ok(Outcome::sentence(body, line).with_human_header(server.line))
}

fn required<'a>(record: &'a Value, field: &str) -> Result<&'a str> {
    record[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(invalid_response)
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
