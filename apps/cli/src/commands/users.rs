use crate::addressing;
use crate::args::UserCommand;
use crate::constants::{NAMESPACES, USER_GROUP};
use crate::credentials::Store;
use crate::error::Result;
use crate::output::{Outcome, shell_word};

use super::{Listing, api_path, list_page};

pub(super) async fn run(command: UserCommand, store: &Store) -> Result<Outcome> {
    match command {
        UserCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, USER_GROUP)?;
            let namespace = &session.sign_in.namespace;
            list_page(
                &session,
                page,
                Listing::builder()
                    .path(api_path(&[NAMESPACES, namespace, USERS])?)
                    .command(format!("user list --namespace {}", shell_word(namespace)))
                    .columns(vec!["Username"])
                    .fields(vec!["username"])
                    .build(),
            )
            .await
        }
    }
}

const USERS: &str = "people";
