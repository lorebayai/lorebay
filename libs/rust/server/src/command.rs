use std::ffi::OsString;

use clap::{Parser, Subcommand};
use typed_builder::TypedBuilder;

/// Commands shared by standalone servers and embedding hosts.
#[derive(Clone, Debug, Default, Subcommand)]
pub enum ServerCommand {
    /// Bind the configured role listeners and run until shutdown.
    #[default]
    Serve,
}

impl ServerCommand {
    /// Parses arguments including the executable name; omission selects `Serve`.
    pub fn try_parse_from<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        Args::try_parse_from(args).map(|args| args.command.unwrap_or_default())
    }
}

#[derive(Clone, Debug, Parser, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Args {
    #[command(subcommand)]
    command: Option<ServerCommand>,
}
