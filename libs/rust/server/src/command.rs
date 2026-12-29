use std::ffi::OsString;

use clap::{Parser, Subcommand};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Commands shared by standalone servers and embedding hosts.
#[derive(Clone, Debug, Default, Subcommand)]
pub enum ServerCommand {
    /// Keep the Sign-up allowlist: add or remove an email address.
    Allowlist {
        #[command(subcommand)]
        action: AllowlistAction,
    },
    /// Inspect or hold a restored database.
    Restore {
        #[command(subcommand)]
        action: RestoreAction,
    },
    /// Replace the token-signing key; running servers pick the new one up.
    RotateSigningKey,
    /// Bind the configured role listeners and run until shutdown.
    #[default]
    Serve,
}

/// Changes supported by the sign-up allowlist command.
#[derive(Clone, Debug, Subcommand)]
pub enum AllowlistAction {
    /// Let the address sign up while the sign-up policy is `allowlist`.
    Add { address: String },
    /// Take the address off the list.
    Remove { address: String },
}

/// Operations available while recovering a database.
#[derive(Clone, Debug, Subcommand)]
pub enum RestoreAction {
    /// Hold the server at its next start.
    Hold,
    /// Release the open hold with this ID after cleaning pre-release state.
    Release { hold_id: Uuid },
    /// Report the open hold and the records that need review.
    Status,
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
