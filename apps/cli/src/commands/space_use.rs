use reqwest::Method;
use serde_json::json;

use crate::addressing::Space;
use crate::agent_shell;
use crate::constants::{DETAIL, SPACE_GROUP};
use crate::credentials::Store;
use crate::error::Result;
use crate::http::Http;
use crate::output::{self, Outcome};

use super::spaces::require_member_space;

pub(super) async fn run(store: &Store, input: &str) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "space use").await;
    }
    let space = Space::resolve(store, input, SPACE_GROUP)?;
    let body = Http::new()?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    // A space the person can see but not open answers without a role.
    let cached = require_member_space(&body)?;
    let slug = output::safe(&cached.space_slug);
    let name = cached
        .space_name
        .map_or_else(|| slug.clone(), |name| output::safe(&name));
    store.keep_space(space.session.sign_in.id, &slug).await?;
    let detail = format!("Commands on this device act in {name} unless --space names another.");
    let namespace = &space.session.sign_in.namespace;
    let body = json!({"namespace": namespace, "space": slug, "name": name, (DETAIL): detail});
    Ok(Outcome::sentence(body, detail))
}
