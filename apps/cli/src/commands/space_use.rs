use reqwest::Method;
use serde_json::json;

use crate::addressing::Space;
use crate::agent_shell;
use crate::constants::{DETAIL, SPACE_GROUP};
use crate::credentials::{KeptSpace, Store};
use crate::error::Result;
use crate::http::Http;
use crate::output::Outcome;

use super::spaces::require_member_space;

pub(super) async fn run(store: &Store, input: &str) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "space use", None).await;
    }
    let space = Space::resolve(store, input, SPACE_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    // A space the person can see but not open answers without a role.
    let cached = require_member_space(&body)?;
    let slug = cached.space_slug;
    let name = cached.space_name.unwrap_or_else(|| slug.clone());
    let id = cached.space_id.to_string();
    let kept = KeptSpace::builder()
        .id(id.clone())
        .name(name.clone())
        .slug(slug.clone())
        .build();
    store.keep_space(space.session.sign_in.id, kept).await?;
    let detail = format!("Commands on this device act in {name} unless --space names another.");
    let namespace = &space.session.sign_in.slug;
    let body = json!({
        "namespace": namespace,
        "id": id,
        "space": slug,
        "name": name,
        (DETAIL): detail,
    });
    Ok(Outcome::sentence(body, detail))
}
