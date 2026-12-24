use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::addressing;
use crate::constants::{NAMESPACES, PERSON_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{Http, required_text};
use crate::output::Outcome;
use crate::writes::WriteKey;

use super::api_path;

const PEOPLE: &str = "people";

pub(super) async fn run(
    store: &Store,
    name: String,
    id: Option<String>,
    username: Option<String>,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, PERSON_GROUP)?;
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
    let result = Http::new()?
        .authorized_keyed(
            &session,
            (Method::POST, &path),
            Some(&Value::Object(request)),
            &write,
        )
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(store, exit).await?;
    let body = result?;
    let message = required_text(&body, "message")?.to_owned();
    Ok(Outcome::sentence(body, message))
}
