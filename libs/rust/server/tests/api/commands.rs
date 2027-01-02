use clap::error::ErrorKind;
use lorebay_server::{Server, ServerAdmin, ServerCommand};

use crate::helpers::{Fixture, users_file_builder, write_users_file};
use crate::listeners::configure;

#[test]
fn shared_commands_parse_default_serve_and_clap_responses() {
    for (args, expected) in [
        (vec!["host-server"], None),
        (vec!["host-server", "serve"], None),
        (
            vec!["host-server", "unknown"],
            Some(ErrorKind::InvalidSubcommand),
        ),
        (vec!["host-server", "--help"], Some(ErrorKind::DisplayHelp)),
    ] {
        match (ServerCommand::try_parse_from(args), expected) {
            (Ok(ServerCommand::Serve), None) => {}
            (Err(error), Some(kind)) => {
                assert_eq!(error.kind(), kind);
                if kind == ErrorKind::DisplayHelp {
                    assert_eq!(error.exit_code(), 0);
                    assert!(error.to_string().contains("Usage: host-server"));
                }
            }
            (result, expected) => panic!("{result:?}; expected {expected:?}"),
        }
    }
}

#[tokio::test]
async fn check_accepts_stored_id_shaped_server_admin_usernames() {
    let id_shaped = "550e8400-e29b-41d4-a716-446655440000";
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);

    let mut database_accounts = fixture.config.clone();
    database_accounts.server_admins = vec![
        ServerAdmin::builder()
            .name("Admin")
            .username(id_shaped)
            .build(),
    ];
    Server::builder(database_accounts.clone())
        .check()
        .await
        .unwrap();

    let mut with_users_file = database_accounts;
    with_users_file.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.yaml",
        &[id_shaped],
    ));
    users_file_builder(with_users_file).check().await.unwrap();

    for invalid in ["api", "BadName"] {
        let mut refused = fixture.config.clone();
        refused.server_admins = vec![
            ServerAdmin::builder()
                .name("Admin")
                .username(invalid)
                .build(),
        ];
        let error = Server::builder(refused).check().await.unwrap_err();
        assert!(
            error.to_string().contains(&format!(
                "invalid username for Server admin Admin ({invalid})"
            )),
            "{error:#}"
        );
    }
    fixture.close().await;
}
