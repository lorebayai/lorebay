use reqwest::Method;

use crate::addressing;
use crate::args::ProfileCommand;
use crate::constants::{PROFILE_GROUP, PROFILE_SURFACE};
use crate::credentials::Store;
use crate::error::Result;
use crate::http::Http;
use crate::output::{Field, Fields, Outcome};

use super::display_field;

pub(super) async fn run(command: ProfileCommand, store: &Store) -> Result<Outcome> {
    match command {
        ProfileCommand::Show => show(store).await,
    }
}

async fn show(store: &Store) -> Result<Outcome> {
    let session = addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE)?;
    let profile = Http::new()?
        .authorized(&session, Method::GET, PROFILE_PATH, None)
        .await?;
    let values = [
        ("Name", "name"),
        ("Username", "username"),
        ("Email", "email"),
        ("Time zone", "time_zone"),
    ]
    .into_iter()
    .filter(|(_, field)| !profile[*field].is_null())
    .map(|(label, field)| Field::SingleLine(label, display_field(&profile, field)))
    .collect::<Vec<_>>();
    Ok(Outcome::new(
        profile,
        Fields::builder().values(values).build(),
    ))
}

const PROFILE_PATH: &str = "/v1/me/profile";
