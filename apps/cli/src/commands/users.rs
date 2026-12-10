use crate::addressing;
use crate::args::UserCommand;
use crate::credentials::Store;
use crate::error::Result;
use crate::output::{Outcome, shell_word};

use super::{Listing, api_path, list_page};

pub(super) async fn run(command: UserCommand, store: &Store) -> Result<Outcome> {
    match command {
        UserCommand::List(page) => {
            let namespace = addressing::namespace(store, "user")?;
            list_page(
                store,
                page,
                Listing::builder()
                    .path(api_path(&["namespaces", &namespace, USERS])?)
                    .command(format!("user list --namespace {}", shell_word(&namespace)))
                    .columns(vec!["Username"])
                    .fields(vec!["username"])
                    .build(),
            )
            .await
        }
    }
}

const USERS: &str = "people";
