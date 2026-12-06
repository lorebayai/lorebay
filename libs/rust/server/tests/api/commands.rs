use clap::error::ErrorKind;
use lorebay_server::ServerCommand;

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
