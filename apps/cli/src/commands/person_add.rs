use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::addressing;
use crate::constants::{NAMESPACES, OUTCOME_WAITING, PERSON_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{Http, required_text};
use crate::output::Outcome;
use crate::writes::WriteKey;

use super::{api_path, display_time};

const PEOPLE: &str = "people";

pub(super) async fn run(
    store: &Store,
    name: String,
    id: Option<String>,
    username: Option<String>,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, PERSON_GROUP).await?;
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, PEOPLE])?;
    let mut request = Map::new();
    request.insert("name".to_owned(), json!(name));
    if let Some(id) = id {
        request.insert("id".to_owned(), json!(id));
    }
    if let Some(username) = username {
        request.insert("username".to_owned(), json!(username));
    }
    let write = WriteKey::begin(store, &session.sign_in, None).await?;
    let result = Http::for_session(&session)?
        .authorized_keyed(
            &session,
            (Method::POST, &path),
            Some(&Value::Object(request)),
            &write,
        )
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(store, exit).await?;
    printed(result?)
}

fn printed(body: Value) -> Result<Outcome> {
    if body["outcome"].as_str() == Some(OUTCOME_WAITING) {
        return Ok(Outcome::completion_with_body(body, "Person added."));
    }
    let message = required_text(&body, "message")?.to_owned();
    let lines = setup_link_lines(&body)?;
    Ok(lines
        .into_iter()
        .fold(Outcome::sentence(body, message), Outcome::with_human_footer))
}

/// The lines under the message: the setup link to pass on, or why a repeat has none.
fn setup_link_lines(body: &Value) -> Result<Vec<String>> {
    let Some(link) = body.get("setup_link") else {
        let notice = body.get("notice").and_then(Value::as_str);
        return Ok(notice.map(str::to_owned).into_iter().collect());
    };
    let name = required_text(&body["person"], "name")?;
    Ok(vec![
        format!(
            "Setup link for {}, good once until {}:",
            required_text(link, "username")?,
            display_time(&link["expires_at"])
        ),
        required_text(link, "url")?.to_owned(),
        format!("Pass it to {name} yourself."),
    ])
}
