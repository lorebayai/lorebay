use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Commands shared by standalone servers and embedding hosts.
#[derive(Clone, Debug, Default, Subcommand)]
pub enum ServerCommand {
    /// Operator commands for one account.
    Account {
        #[command(subcommand)]
        action: AccountAction,
    },
    /// List, finish and cancel recorded operator acts.
    Act {
        #[command(subcommand)]
        action: ActAction,
    },
    /// Keep the Sign-up allowlist: add or remove an email address.
    Allowlist {
        #[command(subcommand)]
        action: AllowlistAction,
    },
    /// Check this server's outgoing email settings.
    Email {
        #[command(subcommand)]
        action: EmailAction,
    },
    /// Send a plain-text message to this server's verified accounts.
    Message {
        #[command(subcommand)]
        action: MessageAction,
    },
    /// Operator commands for an organization.
    Org {
        #[command(subcommand)]
        action: OrgAction,
    },
    /// Erase one free-text field and its stored copies.
    Record {
        #[command(subcommand)]
        action: RecordAction,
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

/// Operator actions on one account.
#[derive(Clone, Debug, Subcommand)]
pub enum AccountAction {
    /// Start a waiting close for one account and mail its verified address.
    Close {
        /// Account UUID or verified email address.
        account: String,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the account is being closed; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
        /// Give twice: one known before the request and learned without the mailbox or account; no address or content.
        #[arg(long = "proof", required = true, num_args = 1)]
        proofs: Vec<String>,
    },
    /// Write one account's allowlisted records to a new owner-only JSON file.
    Export {
        /// Account UUID or verified email address.
        account: String,
        /// New file path to create with owner-only permissions (0600 on Unix).
        #[arg(long)]
        to: PathBuf,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the export is being run; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
        /// Give twice: one known before the request and learned without the mailbox or account; the sign-in mailbox counts once at most and an export requires it; no address or content.
        #[arg(long = "proof", required = true, num_args = 1)]
        proofs: Vec<String>,
    },
}

/// Operator actions on one organization.
#[derive(Clone, Debug, Subcommand)]
pub enum OrgAction {
    /// Preview an org's deletion, record a waiting delete act, and mail everyone in the org.
    Delete {
        /// Org UUID or current or kept slug.
        org: String,
        /// Operator name; include no address or anyone's content.
        #[arg(long)]
        by: String,
        /// Reason; include no address or anyone's content.
        #[arg(long)]
        reason: String,
    },
    /// Start a waiting act that adds or promotes a verified account to org admin.
    Owner {
        /// Org UUID or current or kept slug.
        org: String,
        /// Account UUID or verified email address.
        account: String,
        /// Operator name; include no address or anyone's content.
        #[arg(long)]
        by: String,
        /// Reason; include no address or anyone's content.
        #[arg(long)]
        reason: String,
        /// Give twice: one known before the request and learned without the mailbox or account; no address or content.
        #[arg(long = "proof", required = true, num_args = 1)]
        proofs: Vec<String>,
    },
}

/// Actions on recorded operator acts.
#[derive(Clone, Debug, Subcommand)]
pub enum ActAction {
    /// Cancel a waiting operator act.
    Cancel {
        /// Operator act UUID.
        act: String,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the act is being cancelled; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
    },
    /// Finish a waiting operator act after its safety checks.
    Finish {
        /// Operator act UUID.
        act: String,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the act is being finished; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
    },
    /// Print every recorded operator act in ID order.
    List {
        /// Operator name; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the list is being read; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
    },
}

/// Changes supported by the sign-up allowlist command.
#[derive(Clone, Debug, Subcommand)]
pub enum AllowlistAction {
    /// Let the address sign up while the sign-up policy is `allowlist`.
    Add { address: String },
    /// Take the address off the list.
    Remove { address: String },
}

/// Checks for outgoing email.
#[derive(Clone, Debug, Subcommand)]
pub enum EmailAction {
    /// Send one test email through the configured SMTP account.
    Test {
        /// Address that receives the test message.
        #[arg(long)]
        to: String,
    },
}

/// Messages sent directly by the server's operator.
#[derive(Clone, Debug, Subcommand)]
pub enum MessageAction {
    /// Preview the recipient count, or confirm it to send or resume the same message.
    Send {
        /// One-line subject, with no control characters.
        #[arg(long)]
        subject: String,
        /// UTF-8 plain-text file, read once, limited by operator.body_limit.
        #[arg(long)]
        body: PathBuf,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the message is being sent; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
        /// Confirm the displayed recipient count; the same subject and text resume their fixed audience.
        #[arg(long)]
        confirm: Option<u64>,
    },
}

/// Operator actions on stored content.
#[derive(Clone, Debug, Subcommand)]
pub enum RecordAction {
    /// Preview or irreversibly erase a task, checkpoint or result field.
    Erase {
        /// Task public ID, record UUID, or task or suggestion short link.
        record: String,
        /// Free-text field, including a numbered child field such as decisions.1.choice.
        #[arg(long)]
        field: String,
        /// Operator name recorded on the act; never include an address or anyone's content.
        #[arg(long)]
        by: String,
        /// Why the text is being erased; never include an address or anyone's content.
        #[arg(long)]
        reason: String,
        /// Confirm the record ID printed by the preview.
        #[arg(long)]
        confirm: Option<String>,
    },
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
