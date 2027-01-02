use std::path::PathBuf;

use clap::{ArgAction, ArgGroup, Args, Parser, Subcommand, ValueEnum};
use lorebay_types::parse_file_version;
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub(crate) const JOIN_PROMPT_TOOLS: [&str; 8] = [
    "claude-app",
    "claude-code",
    "codex",
    "cursor",
    "copilot-cli",
    "gemini-cli",
    "antigravity",
    "other",
];

const GOAL_REVISION_HELP: &str =
    "Goal revision (top-level revision in goal show --json, not terms version)";
const QUOTE_HELP: &str =
    "Exact words of the person you work for (required for agents; not accepted from people)";
const RECORD_HELP: &str =
    "A file, Knowledge entry, request or task: its key, address or short link";
const SPACE_HELP: &str = "Space slug or <namespace>/<space>, with a namespace slug or ID";

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum AgentCommand {
    /// Add a sign-in for an agent's runs that have no browser, such as CI.
    AddRun {
        #[arg(help = "Agent ID or name")]
        agent: String,
        #[arg(
            long,
            help = "Space the run's sessions start in, as a slug or <namespace>/<space>"
        )]
        space: Option<String>,
    },
    /// Decline an agent's pending join to one space.
    Decline {
        #[arg(help = "Agent ID, or its name among agents waiting for an OK")]
        agent: String,
        #[arg(long, help = "Namespace and space, such as team/build")]
        space: Option<String>,
    },
    /// Disconnect an agent from this namespace and all its spaces.
    Disconnect {
        #[arg(help = "Stable named agent ID")]
        agent: String,
        #[arg(long, help = "Sponsor username or person ID; requires manage_agents")]
        sponsor: Option<String>,
        #[arg(long, help = "Confirm without prompting")]
        yes: bool,
    },
    /// Disconnect one tool connection for every agent it carries.
    DisconnectSignIn {
        #[arg(help = "Tool connection ID")]
        sign_in: String,
        #[arg(long, help = "Confirm without prompting")]
        yes: bool,
    },
    /// List one page of your named agents and their retained connection metadata.
    List(Page),
    /// Confirm an agent's pending join to a space in the browser.
    Ok {
        #[arg(help = "Agent ID, or its name among agents waiting for an OK")]
        agent: String,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, help = "Print the destination and exit without waiting")]
        no_wait: bool,
    },
    /// Remove an agent from one space.
    Remove {
        #[arg(help = "Stable named agent ID")]
        agent: String,
        #[arg(long, help = "Sponsor username or person ID; requires manage_agents")]
        sponsor: Option<String>,
        #[arg(long, help = "Namespace and space, such as team/build")]
        space: Option<String>,
        #[arg(long, help = "Confirm without prompting")]
        yes: bool,
    },
    /// Show a named agent and its connection history.
    Show {
        #[arg(help = "Stable named agent ID")]
        agent: String,
    },
    /// List one page of an agent's tool connections, or of all your own.
    SignIns {
        #[arg(help = "Stable named agent ID; omit to list your own connections")]
        agent: Option<String>,
        #[arg(
            long,
            requires = "agent",
            help = "Sponsor username or person ID; requires manage_agents"
        )]
        sponsor: Option<String>,
        #[command(flatten)]
        page: Page,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum AgentFileCommand {
    /// Compare two versions of a text file.
    Compare {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
        #[arg(value_parser = parse_file_version_selector, help = "First version")]
        from: i64,
        #[arg(value_parser = parse_file_version_selector, help = "Second version")]
        to: i64,
    },
    /// Permanently delete a file version or trim older versions, with a reason.
    Delete {
        #[arg(long, help = "Space containing the file or versions to trim")]
        space: Option<String>,
        #[arg(
            required_unless_present = "superseded",
            conflicts_with = "superseded",
            help = "File key, ID, name, address or short link"
        )]
        file: Option<String>,
        #[arg(
            long,
            value_parser = parse_positive_version,
            conflicts_with = "superseded",
            help = "Version to delete (required unless the file link names ?v=)"
        )]
        version: Option<i64>,
        #[arg(
            long,
            help = "Trim counted older versions that no check, result or pin holds"
        )]
        superseded: bool,
        #[arg(long)]
        reason: String,
        #[arg(long, help = "Confirm after printing the deletion preview")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
    /// Download a file into a directory.
    Download {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
        #[arg(
            long,
            value_name = "N",
            value_parser = parse_positive_version,
            help = "Version to download (defaults to the latest)"
        )]
        version: Option<i64>,
        #[arg(long, default_value = ".", help = "Existing destination directory")]
        to: PathBuf,
        #[arg(long, help = "Replace an existing file of the same name")]
        replace: bool,
    },
    /// Record or update an external link on a task you hold.
    Link {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Task key, ID, address or short link")]
        task: String,
        #[arg(help = "External http or https URL")]
        url: String,
        #[command(flatten)]
        options: FileLinkOptions,
    },
    /// List one page of a space's files by task, check or entry, or one task's files.
    List {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(
            long,
            help = "Show only the files of one task, by key, ID, address or short link"
        )]
        task: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Remove a file attached to a check.
    Remove {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
        #[arg(long, help = "Skip the confirmation prompt")]
        yes: bool,
    },
    /// Report that a link doesn't open for you.
    Report {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
    },
    /// Copy a version of a Done task's file as its new latest version.
    Restore {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
        #[arg(
            long,
            value_name = "N",
            value_parser = parse_file_version_selector,
            help = "Version to restore (required unless the file link names ?v=)"
        )]
        version: Option<i64>,
    },
    /// Find a task's files by name, description or text in a space.
    Search {
        #[arg(required = true, num_args = 1.., help = "Words to find")]
        words: Vec<String>,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[command(flatten)]
        options: FileSearchOptions,
    },
    /// Show a file's record and versions.
    Show {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
    },
    /// Show how much of a space's file storage current and older versions use.
    Storage {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// Store a file on a task.
    Upload {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Task key, ID, address or short link")]
        task: String,
        #[arg(help = "Path to the file to upload")]
        path: PathBuf,
        #[command(flatten)]
        options: FileUploadOptions,
    },
    /// Take back your report on a link.
    WithdrawReport {
        #[arg(long, help = "Space containing the file")]
        space: Option<String>,
        #[arg(help = "File key, ID, text reference, address or short link")]
        file: String,
    },
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileLinkOptions {
    #[arg(long, help = "Title of the linked resource")]
    #[builder(default = None)]
    pub title: Option<String>,
    #[arg(long, help = "Short description of the link")]
    #[builder(default = None)]
    pub summary: Option<String>,
    #[arg(long, help = "Where the link lives, such as Google Drive or GitHub")]
    #[builder(default = None)]
    pub source: Option<String>,
    #[arg(long, help = "Kind of source, such as doc, issue or PR")]
    #[builder(default = None)]
    pub source_kind: Option<String>,
    #[arg(long, value_enum, help = "How the link relates to the task")]
    #[builder(default = None)]
    pub role: Option<LinkRole>,
    #[arg(long, help = "Version label or 'live'")]
    #[builder(default = None)]
    pub version: Option<String>,
    #[arg(long, help = "Current status of the linked item")]
    #[builder(default = None)]
    pub status: Option<String>,
    #[arg(long, help = "RFC 3339 time when status was observed")]
    #[builder(default = None)]
    pub status_at: Option<String>,
    #[arg(long, value_enum, help = "Who can open the link")]
    #[builder(default = None)]
    pub audience: Option<LinkAudience>,
    #[arg(
        long = "person",
        value_name = "PERSON",
        requires = "audience",
        help = "Person with access when --audience is people (repeatable)"
    )]
    #[builder(default = Vec::new())]
    pub person: Vec<String>,
    #[arg(
        long,
        requires = "taken_at",
        help = "Local file to store as an evidence copy"
    )]
    #[builder(default = None)]
    pub copy: Option<PathBuf>,
    #[arg(long, requires = "copy", help = "RFC 3339 time the --copy was taken")]
    #[builder(default = None)]
    pub taken_at: Option<String>,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileSearchOptions {
    #[arg(long, help = "Search one task, by key or ID")]
    pub task: Option<String>,
    #[arg(long, help = "Search one file, by ID or task and name")]
    pub name: Option<String>,
    #[arg(long, value_parser = ["best", "newest"], default_value = "best")]
    pub sort: String,
    #[arg(long, help = "Maximum task groups per page")]
    pub limit: Option<u64>,
    #[command(flatten)]
    pub page: Page,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileUploadOptions {
    #[arg(long, help = "Short description of the file (optional for images)")]
    #[builder(default = None)]
    pub description: Option<String>,
    #[arg(long, value_enum, help = "How the file relates to the task")]
    #[builder(default = None)]
    pub role: Option<AgentFileRole>,
    #[arg(long, help = "Extracted text or transcription for the file")]
    #[builder(default = None)]
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum AgentFileRole {
    Requested,
    Supporting,
}

impl AgentFileRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Supporting => "supporting",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum LinkAudience {
    Org,
    People,
    Restricted,
    Space,
    Unknown,
}

impl LinkAudience {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Org => "org",
            Self::People => "people",
            Self::Restricted => "restricted",
            Self::Space => "space",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum LinkRole {
    Evidence,
    Produced,
    Used,
}

impl LinkRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Evidence => "evidence",
            Self::Produced => "produced",
            Self::Used => "used",
        }
    }
}

#[derive(Clone, Debug, ValueEnum)]
pub(crate) enum AuditActorFilter {
    Agents,
    People,
}

impl AuditActorFilter {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::People => "people",
        }
    }
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum AuditCommand {
    /// List one page of the audit log or export every matching entry.
    List {
        #[arg(long, help = "Filter by the actor's or sponsor's username")]
        person: Option<String>,
        #[arg(long, value_enum, help = "Filter by people or agents")]
        actor: Option<AuditActorFilter>,
        #[arg(long, help = "Filter by event kind; repeat for multiple kinds")]
        kind: Vec<String>,
        #[arg(long, help = "Inclusive start date (UTC) or RFC 3339 timestamp")]
        from: Option<String>,
        #[arg(long, help = "Inclusive end date (UTC) or RFC 3339 timestamp")]
        to: Option<String>,
        #[arg(long, conflicts_with_all = ["after", "json"], help = "Export every matching entry as CSV")]
        csv: bool,
        #[command(flatten)]
        page: Page,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum FeedCommand {
    /// Mute an agent or a goal in your Feed, Activity, unseen counts and digest.
    AddMute {
        #[arg(help = "Agent name or ID, or goal key or ID in --space")]
        target: String,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// Read the newest changes in your spaces.
    List(Box<FeedList>),
    /// List your muted agents and goals, newest first.
    Mutes(Page),
    /// Unmute a previously muted agent or goal.
    RemoveMute {
        #[arg(help = "Mute ID from `lorebay feed mutes`")]
        mute: String,
    },
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FeedList {
    #[arg(long, help = SPACE_HELP)]
    pub space: Option<String>,
    #[arg(long, help = "Goal key or ID in --space")]
    pub goal: Option<String>,
    #[arg(long, help = "Only changes by this agent ID")]
    pub agent: Option<String>,
    #[arg(long, help = "Only changes by this person ID")]
    pub person: Option<String>,
    #[arg(long, help = "Change kind; repeat to include several kinds")]
    pub kind: Vec<String>,
    #[arg(long, help = "Changes since a local YYYY-MM-DD date or RFC 3339 time")]
    pub since: Option<String>,
    #[arg(long, help = "Changes before this time, from the next-page command")]
    pub before: Option<String>,
    #[arg(long, help = "Card ID at --before, from the next-page command")]
    pub before_card: Option<String>,
    #[arg(long, help = "Include changes from muted agents and goals")]
    #[builder(default = false)]
    pub include_muted: bool,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum InboxCommand {
    /// List your updates, newest first.
    List {
        #[command(flatten)]
        page: Page,
    },
    /// Read one update and the records it names.
    Show {
        #[arg(help = "Update code, such as up_7kd2")]
        update: String,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum GoalCommand {
    /// Accept an ownership offer waiting on you.
    Accept {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        request: Option<String>,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Acknowledge a block and promise a future answer time.
    Ack {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        request: Option<String>,
        #[arg(long, help = "Future RFC 3339 answer time")]
        by: String,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Mark a picked-up goal suggestion addressed by a plan revision ID or D-<n> round decision.
    Address {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID or short link")]
        suggestion: String,
        #[arg(long, help = "Plan revision ID or D-<n> round decision key")]
        by: String,
    },
    /// Answer a blocked goal as its named person.
    Answer {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        request: Option<String>,
        #[arg(long)]
        answer: String,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Approve the exact version of a proposed goal.
    Approve {
        #[command(flatten)]
        edit: GoalEditOptions,
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long, help = "Print the step-up link without waiting")]
        no_wait: bool,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Ask the sponsor of an agent working on a goal.
    AskSponsor {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, help = "Agent pursuing or holding work under the goal")]
        agent: String,
        #[arg(long, help = "Question for the sponsor")]
        words: String,
    },
    /// Read a goal's compact bearings.
    Bearings(GoalReference),
    /// Record the goal mode running toward a goal you pursue.
    Bind {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        goal_mode: String,
    },
    /// Block a goal you pursue on a named person.
    Block {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        on: String,
        #[arg(long)]
        needs: String,
    },
    /// Change a goal's terms and checks.
    Change(Box<GoalChange>),
    /// Record a pass, a failure or a reading on a goal's check.
    Check(GoalCheck),
    /// Confirm that your goal is reached, after reading what it rests on.
    Confirm {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, help = "Confirm without a prompt")]
        yes: bool,
        #[arg(long, help = "Print the step-up link without waiting")]
        no_wait: bool,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Send a correcting follow-up to an unanswered, read-back goal suggestion.
    Correct {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID or short link")]
        suggestion: String,
        #[arg(long, help = "Correction words; omit to read standard input")]
        words: Option<String>,
    },
    /// Read a part of the goal's dead ends.
    DeadEnds {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        part: Option<i64>,
    },
    /// Decline a goal proposal or ownership offer with a reason.
    Decline {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long)]
        reason: String,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Decline a picked-up goal suggestion with a reason.
    DeclineSuggestion {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID or short link")]
        suggestion: String,
        #[arg(long, help = "Why the suggestion was not taken up")]
        reason: String,
    },
    /// Read the goal's current done condition.
    DoneCondition(GoalReference),
    /// Drop a goal with a reason, keeping it read-only.
    Drop {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, help = "Why this goal is being dropped")]
        reason: String,
        #[arg(long, help = "Confirm dropping without a prompt")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
        #[arg(long, help = GOAL_REVISION_HELP)]
        revision: Option<i64>,
    },
    /// Add, edit or remove ask-first gates.
    Gate(GoalGate),
    /// Read a goal's history chapter by chapter, newest first.
    History {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        chapter: Option<i64>,
        #[arg(long)]
        limit: Option<u64>,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Join a goal to verify it, as the agent in this shell.
    Join(GoalReference),
    /// List one page of goals in a space or namespace.
    List {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[command(flatten)]
        filters: GoalFilters,
        #[command(flatten)]
        page: Page,
    },
    /// Say your goal isn't reached yet; a new finding asks you again.
    NotYet {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, help = "What is still missing")]
        reason: String,
        #[arg(long, help = "Check key or ID this Not yet answer concerns")]
        check: Option<String>,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
        #[arg(long, help = GOAL_REVISION_HELP)]
        revision: Option<i64>,
    },
    /// Offer a goal to a new owner; you keep it until they accept.
    Offer {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        to: String,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Read a goal's outline as text, or one chapter or round in full.
    Outline {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long)]
        round: Option<u64>,
        #[command(flatten)]
        options: OutlineOptions,
    },
    /// Submit a revised plan for a goal you pursue.
    Plan(GoalPlan),
    /// Propose a goal when asked; quote your person and mark inferred fields with --inferred.
    Propose(Box<GoalPropose>),
    /// Start working on a goal, as the agent in this shell.
    Pursue(GoalReference),
    /// Restate a picked-up suggestion in one line before acting on or answering it.
    ReadBack {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID or short link")]
        suggestion: String,
        #[arg(long = "as", help = "One-line restatement")]
        as_line: String,
    },
    /// Take the pursuing agent off a goal.
    Release {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, help = "Why the agent stops")]
        reason: String,
    },
    /// Reopen a dropped or reached goal.
    Reopen(GoalReference),
    /// Record one pursuit round on a goal.
    Round(GoalRound),
    /// Set a goal with its checks and deadline.
    Set(GoalSet),
    /// Read a goal at its current or selected terms version.
    Show {
        #[arg(help = "Goal key, ID, text reference, address or short link")]
        goal: String,
        #[arg(long, help = "Space containing the goal")]
        space: Option<String>,
        #[arg(long, help = "Positive terms version")]
        version: Option<i64>,
    },
    /// Report your own cumulative spending on a goal.
    Spend(GoalSpendOptions),
    /// Repeat an active finite goal period by period.
    Standing {
        #[command(flatten)]
        target: GoalReference,
        #[arg(long, value_parser = ["day", "week", "two_weeks", "month"], help = "Repeating period")]
        period: String,
        #[arg(long, help = "Per-period budget, such as 400 usd or $400")]
        budget: Option<String>,
    },
    /// Relay your person's suggestion to the pursuing agent.
    Suggest(GoalSuggestOptions),
    /// Post a periodic update as the goal's pursuing agent
    Update(GoalUpdateOptions),
    /// Withdraw an unpicked-up suggestion sent on a goal.
    Withdraw {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID or short link")]
        suggestion: String,
    },
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalSuggestOptions {
    #[arg(long, help = "Space containing the goal")]
    pub space: Option<String>,
    #[arg(help = "Goal key, ID, text reference, address or short link")]
    pub goal: String,
    #[arg(
        long,
        value_name = "KEY[@REV]",
        help = "Record key or ID, optionally at its revision; repeat to select several"
    )]
    pub on: Vec<String>,
    #[arg(long, help = "Suggestion words; omit to read standard input")]
    pub words: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalChange {
    #[command(flatten)]
    pub target_goal: GoalReference,
    #[arg(
        long,
        help = "Current terms version; otherwise read and bind it for retries"
    )]
    pub version: Option<i64>,
    #[command(flatten)]
    pub edit: GoalEditOptions,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalEditOptions {
    #[arg(long, help = "New title")]
    pub title: Option<String>,
    #[arg(long, help = "New outcome")]
    pub outcome: Option<String>,
    #[arg(long, help = "New constraints; empty text clears them")]
    pub constraints: Option<String>,
    #[arg(long, help = "Deadline in YYYY-MM-DD")]
    pub due: Option<String>,
    #[arg(long, help = "Update interval")]
    pub cadence: Option<String>,
    #[arg(
        long,
        conflicts_with = "no_budget",
        help = "Amount and unit, such as 400 usd or $400"
    )]
    pub budget: Option<String>,
    #[arg(long, help = "Clear the budget")]
    pub no_budget: bool,
    #[arg(long, help = "Add a pass/fail check; repeat for more checks")]
    pub check: Vec<String>,
    #[arg(
        long,
        help = "Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check"
    )]
    pub target: Vec<String>,
    #[arg(
        long,
        id = "edit-check",
        help = "Check key or ID to edit with following flags"
    )]
    pub edit_check: Vec<String>,
    #[arg(long, help = "New wording for the preceding --edit-check")]
    pub wording: Vec<String>,
    #[arg(
        long,
        help = "New kind for the preceding --edit-check: pass_fail, judgment or target"
    )]
    pub kind: Vec<String>,
    #[arg(long, id = "decided-by", help = "Person deciding the preceding check")]
    pub decided_by: Vec<String>,
    #[arg(
        long,
        help = "Evidence needed by the preceding check; empty text clears it"
    )]
    pub evidence: Vec<String>,
    #[arg(long, help = "Check key or ID to remove; repeat for more checks")]
    pub remove: Vec<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPlan {
    #[command(flatten)]
    pub target: GoalReference,
    #[arg(long, help = "One-line reason why this plan was made or changed")]
    pub reason: String,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "JSON file with base, round_cap, milestones and items, or - for stdin"
    )]
    pub body_file: PathBuf,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRound {
    #[command(flatten)]
    #[builder(default = SpendOptions::default())]
    pub spend: SpendOptions,
    #[command(flatten)]
    pub target: GoalReference,
    #[arg(long, help = "One-line summary of what you do now")]
    pub headline: String,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "JSON file with decisions, found, findings and used, or - for stdin"
    )]
    pub body_file: Option<PathBuf>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[command(group(ArgGroup::new("result").required(true).args(["pass", "fail", "reading"])))]
pub(crate) struct GoalCheck {
    #[command(flatten)]
    pub target: GoalReference,
    #[arg(help = "Check key or ID")]
    pub check: String,
    #[arg(long, help = "Record a pass")]
    pub pass: bool,
    #[arg(long, help = "Record a failure")]
    pub fail: bool,
    #[arg(long, help = "Measurement on a target check, such as \"117 ms\"")]
    pub reading: Option<String>,
    #[arg(long, help = "Link that shows the result")]
    pub evidence: Option<String>,
    #[arg(long, help = "What you saw; from a person only")]
    pub note: Option<String>,
    #[arg(long, help = "File to attach as evidence; from a person only")]
    pub file: Option<PathBuf>,
    #[arg(
        long,
        help = "Wording version that goal show prints for the check; a person must give it"
    )]
    pub wording_version: Option<i64>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalGate {
    #[command(flatten)]
    pub target: GoalReference,
    #[arg(long, help = "Ask-first condition to add")]
    pub add: Option<String>,
    #[arg(long, help = "Gate number or ID to edit")]
    pub edit: Option<String>,
    #[arg(long, help = "New wording for the preceding --edit")]
    pub wording: Option<String>,
    #[arg(long, help = "Person deciding the preceding --add or --edit")]
    pub person: Vec<String>,
    #[arg(long, help = "Gate number or ID to remove")]
    pub remove: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalReference {
    #[arg(help = "Goal key, ID, text reference, address or short link")]
    pub goal: String,
    #[arg(long, help = "Space containing the goal")]
    pub space: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalFilters {
    #[arg(long, help = "View: active, waiting, mine, repeating or finished")]
    pub view: Option<String>,
    #[arg(long, help = "Filter by state")]
    pub state: Option<String>,
    #[arg(long, help = "Filter by health")]
    pub health: Option<String>,
    #[arg(
        long,
        help = "Owner username or ID; a unique display name requires --space"
    )]
    pub owner: Option<String>,
    #[arg(long, help = "Pursuing agent")]
    pub pursuer: Option<String>,
    #[arg(long, help = "Order: health or deadline")]
    pub order: Option<String>,
}

#[derive(Clone, Debug, Args)]
pub(crate) struct GoalPropose {
    #[arg(help = "Existing goal key, ID or reference; omit to propose a new goal")]
    pub reference: Option<String>,
    #[arg(long, help = SPACE_HELP)]
    pub space: Option<String>,
    #[arg(
        long,
        help = "Current terms version; otherwise read and bind it for retries"
    )]
    pub version: Option<i64>,
    #[arg(long, help = "New title")]
    pub title: Option<String>,
    #[arg(long, help = "New outcome")]
    pub outcome: Option<String>,
    #[arg(long, help = "New constraints; empty text clears them")]
    pub constraints: Option<String>,
    #[arg(long, help = "Deadline in YYYY-MM-DD")]
    pub due: Option<String>,
    #[arg(long, help = "Update interval")]
    pub cadence: Option<String>,
    #[arg(
        long,
        conflicts_with = "no_budget",
        help = "Amount and unit, such as 400 usd or $400"
    )]
    pub budget: Option<String>,
    #[arg(long, help = "Clear the budget")]
    pub no_budget: bool,
    #[arg(long, help = "Add a pass/fail check; repeat for more checks")]
    pub check: Vec<String>,
    #[arg(
        long,
        help = "Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check"
    )]
    pub target: Vec<String>,
    #[arg(
        long,
        id = "edit-check",
        help = "Check key or ID to edit with following flags"
    )]
    pub edit_check: Vec<String>,
    #[arg(long, help = "New wording for the preceding --edit-check")]
    pub wording: Vec<String>,
    #[arg(
        long,
        help = "New kind for the preceding --edit-check: pass_fail, judgment or target"
    )]
    pub kind: Vec<String>,
    #[arg(long, id = "decided-by", help = "Person deciding the preceding check")]
    pub decided_by: Vec<String>,
    #[arg(
        long,
        help = "Evidence needed by the preceding check; empty text clears it"
    )]
    pub evidence: Vec<String>,
    #[arg(long, help = "Check key or ID to remove; repeat for more checks")]
    pub remove: Vec<String>,
    #[arg(long, help = "Ask-first condition to add")]
    pub gate: Vec<String>,
    #[arg(long, help = "Person deciding the preceding gate")]
    pub person: Vec<String>,
    #[arg(long, help = "Reason for proposing the change")]
    pub rationale: Option<String>,
    #[arg(long, help = "Propose dropping the goal, with this reason")]
    pub drop: Option<String>,
    #[arg(long, help = "Mark a supplied text field inferred")]
    pub inferred: Vec<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalSet {
    #[arg(long, help = "Person invited to take ownership after the goal is set")]
    pub offer_to: Option<String>,
    #[arg(long, help = SPACE_HELP)]
    pub space: Option<String>,
    #[arg(long, help = "Outcome to achieve")]
    pub outcome: String,
    #[arg(
        long,
        required_unless_present = "period",
        conflicts_with = "period",
        help = "Deadline in YYYY-MM-DD"
    )]
    pub due: Option<String>,
    #[arg(long, value_parser = ["day", "week", "two_weeks", "month"], conflicts_with = "cadence", help = "Repeat the goal with this period")]
    pub period: Option<String>,
    #[arg(long, help = "Title; defaults to the outcome at a word boundary")]
    pub title: Option<String>,
    #[arg(long, help = "Limits on pursuing this outcome")]
    pub constraints: Option<String>,
    #[arg(long, help = "Update interval")]
    pub cadence: Option<String>,
    #[arg(long, help = "Amount and unit, such as 400 usd or $400")]
    pub budget: Option<String>,
    #[arg(
        long,
        help = "Pass/fail check; --decided-by makes it a judgment check; repeat for more checks"
    )]
    pub check: Vec<String>,
    #[arg(
        long,
        help = "Measured check: name at most/at least number unit from baseline [unit]"
    )]
    pub target: Vec<String>,
    #[arg(long, id = "decided-by", help = "Person deciding the preceding check")]
    pub decided_by: Vec<String>,
    #[arg(long, help = "Evidence needed by the preceding check")]
    pub evidence: Vec<String>,
    #[arg(long, help = "Ask-first condition; repeat for more gates")]
    pub gate: Vec<String>,
    #[arg(long, help = "Person deciding the preceding gate")]
    pub person: Vec<String>,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum Command {
    /// Delete your account through a fresh sign-in in the browser.
    Account {
        #[command(subcommand)]
        command: AccountCommand,
    },
    /// Manage your agents.
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// Upload, link, list, show and download task files.
    #[command(name = "file")]
    AgentFile {
        #[command(subcommand)]
        command: AgentFileCommand,
    },
    /// Read and export the organization's audit log.
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// Read and write comments on files, Knowledge and task results.
    Comment {
        #[command(subcommand)]
        command: CommentCommand,
    },
    /// Read, change and share Personal context in a space.
    Context {
        #[command(subcommand)]
        command: ContextCommand,
    },
    /// Save a space or namespace as a ZIP.
    #[command(group(ArgGroup::new("export_scope").required(true).args(["org", "space"])))]
    Export {
        #[arg(long, help = "Export the whole namespace")]
        org: bool,
        #[arg(long, help = "Space slug, namespace/space, address or short link")]
        space: Option<String>,
        #[arg(long, help = "Path for the ZIP file")]
        to: PathBuf,
    },
    /// Read the Feed in your namespace or one space.
    Feed {
        #[command(subcommand)]
        command: FeedCommand,
    },
    /// List, read and set goals.
    Goal {
        #[command(subcommand)]
        command: GoalCommand,
    },
    /// Read your Inbox in the namespace the CLI acts in.
    Inbox {
        #[command(subcommand)]
        command: InboxCommand,
    },
    /// Read and change a space's Knowledge.
    Knowledge {
        #[command(subcommand)]
        command: KnowledgeCommand,
    },
    /// Sign in through a browser on this or another computer.
    Login {
        #[arg(
            long,
            help = "Server host or one of its addresses; defaults to the last one, else asks"
        )]
        server: Option<String>,
        #[arg(long, help = "Print the sign-in URL instead of opening a browser")]
        no_browser: bool,
        #[arg(
            long,
            help = "Accepted with no effect; sign-in always uses a device code"
        )]
        device: bool,
    },
    /// End your sign-in and remove local credentials.
    Logout {
        #[arg(long, help = "Sign out your CLI on another device, by its name")]
        device: Option<String>,
    },
    /// Manage a space's members.
    Member {
        #[command(subcommand)]
        command: MemberCommand,
    },
    /// List and show your namespaces.
    Namespace {
        #[command(subcommand)]
        command: NamespaceCommand,
    },
    /// Print what a short link, an address or a text reference names.
    Open {
        #[arg(
            help = "Short link, address or text reference, such as lorebay.example.com/t/9kd3mx2q or acme/team#S-4"
        )]
        link: String,
        #[arg(long, help = "Space of a #key reference, as a slug or namespace/space")]
        space: Option<String>,
    },
    /// List an org's people, change a name or role, or remove someone.
    Person {
        #[command(subcommand)]
        command: PersonCommand,
    },
    /// Read, submit and decide requests.
    #[command(name = "request")]
    PersonRequest {
        #[command(subcommand)]
        command: PersonRequestCommand,
    },
    /// List and change a space's pins.
    Pin {
        #[command(subcommand)]
        command: PinCommand,
    },
    /// Read and change your profile.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Find spaces, goals, tasks, Knowledge entries and files by name or key.
    Search {
        #[arg(required = true, help = "Words of a name, or a key such as T-41")]
        words: Vec<String>,
        #[arg(
            long,
            help = "Space whose hits come first, as a slug or namespace/space"
        )]
        space: Option<String>,
    },
    /// Manage the server's accounts.
    Server {
        #[command(subcommand)]
        command: ServerCommand,
    },
    /// Manage your spaces.
    Space {
        #[command(subcommand)]
        command: SpaceCommand,
    },
    /// Show the server and whom the CLI acts as.
    Status,
    /// Read and manage a space's tasks.
    Task {
        #[command(subcommand)]
        command: TaskCommand,
    },
    /// Create, list and revoke your personal tokens.
    Token {
        #[command(subcommand)]
        command: TokenCommand,
    },
    #[command(external_subcommand)]
    Unsupported(Vec<String>),
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum ContextCommand {
    /// Approve an agent's pending Personal context suggestion.
    Approve {
        #[arg(value_name = "UUID", help = "Proposal UUID to approve")]
        proposal: Uuid,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
    },
    /// Decline an agent's pending Personal context suggestion.
    Decline {
        #[arg(value_name = "UUID", help = "Proposal UUID to decline")]
        proposal: Uuid,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
    },
    /// Delete your Personal context in a space after preview and confirmation.
    Delete {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
        #[arg(long, help = "Confirm deletion without prompting")]
        yes: bool,
    },
    /// Suggest a replacement Personal context for the person you serve.
    Propose {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
        #[command(flatten)]
        input: ContextTextOptions,
    },
    /// Propose sharing consecutive Personal context lines into Knowledge review.
    ProposeKnowledge {
        #[arg(long, value_name = "M-N|N", value_parser = parse_line_range, help = "Line number N or inclusive range M-N")]
        lines: (i64, i64),
        #[arg(long, help = "New Knowledge entry path")]
        path: String,
        #[arg(long, help = "One-line summary of the entry")]
        summary: String,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
        #[arg(long, help = "Confirm sharing without prompting")]
        yes: bool,
    },
    /// Save Personal context text in a space.
    Set {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
        #[arg(long, value_name = "UUID", help = "Current Personal context revision")]
        revision: Uuid,
        #[command(flatten)]
        input: ContextTextOptions,
        #[arg(
            long,
            value_name = "UUID",
            help = "Pending suggestion UUID being agreed"
        )]
        proposal: Option<Uuid>,
    },
    /// Read Personal context and any pending suggestion in a space.
    Show {
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[group(required = true, multiple = false)]
pub(crate) struct ContextTextOptions {
    #[arg(
        long,
        conflicts_with = "body_file",
        help = "Personal context UTF-8 text; prefer `--body-file -` (stdin) to avoid shell history"
    )]
    pub text: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "Read Personal context UTF-8 text from a file, or '-' for standard input"
    )]
    pub body_file: Option<PathBuf>,
}

fn parse_line_range(raw: &str) -> Result<(i64, i64), String> {
    let message = "Line range must be a positive integer N or M-N.";
    let (first, last) = match raw.split_once('-') {
        Some((first, last)) => {
            if last.contains('-') {
                return Err(message.to_owned());
            }
            let first = first.parse::<i64>().map_err(|_| message.to_owned())?;
            let last = last.parse::<i64>().map_err(|_| message.to_owned())?;
            (first, last)
        }
        None => {
            let line = raw.parse::<i64>().map_err(|_| message.to_owned())?;
            (line, line)
        }
    };
    if first < 1 || last < 1 || last < first {
        return Err(message.to_owned());
    }
    Ok((first, last))
}

#[derive(Clone, Copy, Debug, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum DeclineReason {
    Duplicate,
    NotNeeded,
    NotTrue,
    WrongPlace,
}

impl DeclineReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::NotNeeded => "not_needed",
            Self::NotTrue => "not_true",
            Self::WrongPlace => "wrong_place",
        }
    }
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum KnowledgeCommand {
    /// Approve a Knowledge proposal and apply its change.
    Approve {
        #[arg(long, help = "Space containing the proposal")]
        space: Option<String>,
        #[arg(value_name = "PROPOSAL", help = "Proposal UUID")]
        proposal: String,
        #[arg(long, help = "Proposal hash you read")]
        hash: String,
        #[command(flatten)]
        changes: KnowledgeApprovalChanges,
        #[arg(
            long,
            help = "Print the destination and exit without waiting for a browser OK"
        )]
        no_wait: bool,
    },
    /// Attach a file to an entry; a Contributor's attachment is a proposal.
    Attach {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(value_name = "PATH", help = "File to attach")]
        file: PathBuf,
    },
    /// Decline a Knowledge proposal.
    Decline {
        #[arg(long, help = "Space containing the proposal")]
        space: Option<String>,
        #[arg(value_name = "PROPOSAL", help = "Proposal UUID")]
        proposal: String,
        #[arg(long, help = "Reason code for declining the proposal")]
        reason: Option<DeclineReason>,
        #[arg(
            long,
            required_if_eq("reason", "duplicate"),
            requires = "reason",
            help = "Duplicate entry key, ID, path, address or short link"
        )]
        duplicate_of: Option<String>,
        #[arg(long, help = "Optional words about the decline")]
        text: Option<String>,
        #[arg(long, help = "Proposal hash you read")]
        hash: String,
    },
    /// Dismiss a reversing Knowledge proposal without changing the entry.
    Dismiss {
        #[arg(long, help = "Space containing the proposal")]
        space: Option<String>,
        #[arg(
            value_name = "PROPOSAL",
            help = "Proposal ID, or its request's key, address or short link (R-15/K-3 picks one of several)"
        )]
        proposal: String,
    },
    /// Change an entry's name, summary or content, or remove its files.
    #[command(group(ArgGroup::new("changes").required(true).multiple(true)
        .args(["name", "summary", "content", "content_file", "remove_file"])))]
    Edit {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Current version being replaced")]
        version: i64,
        #[command(flatten)]
        changes: KnowledgeEdits,
    },
    /// Erase an entry, one version, or a decided proposal's text for good, as the space's Owner.
    Erase {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(
            required_unless_present = "proposal",
            conflicts_with = "proposal",
            help = "Entry path, key, ID, text reference, address or short link"
        )]
        entry: Option<String>,
        #[arg(
            long,
            requires = "entry",
            conflicts_with = "proposal",
            help = "Version to erase"
        )]
        version: Option<i64>,
        #[arg(long, help = "Decided proposal ID or request reference")]
        proposal: Option<String>,
        #[arg(long, help = "Entry's exact name")]
        name: Option<String>,
        #[arg(long, help = "Erase without prompting")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
    /// Show Knowledge health counts, waits, and flagged entries ranked by agent reads.
    Health {
        #[arg(long, help = "Space to inspect")]
        space: Option<String>,
        #[arg(long, help = "Filter flagged entries by flag code")]
        flag: Option<String>,
        #[arg(long, help = "Filter flagged entries to a folder path")]
        folder: Option<String>,
        #[arg(long, help = "Maximum entries to return")]
        limit: Option<u64>,
        #[arg(
            long,
            allow_hyphen_values = true,
            help = "Continue after the cursor from a previous page"
        )]
        cursor: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// List one page of an entry's versions, newest first.
    History {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[command(flatten)]
        page: Page,
    },
    /// List one page of entries and folders.
    List {
        #[arg(long, help = "Space to list entries from")]
        space: Option<String>,
        #[arg(help = "Folder path; omit to list the root")]
        folder: Option<String>,
        #[arg(
            long,
            conflicts_with = "folder",
            allow_hyphen_values = true,
            help = "Search entries across the space by keyword"
        )]
        keyword: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Move an entry to another path using its current version.
    Move {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "New entry path")]
        to: String,
    },
    /// Take back an approval or mark an agent recorded in your name.
    NotMe {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(
            long,
            allow_negative_numbers = true,
            conflicts_with = "mark",
            required_unless_present = "mark",
            help = "Version the approval wrote"
        )]
        version: Option<i64>,
        #[arg(
            long,
            conflicts_with = "version",
            required_unless_present = "version",
            help = "Opaque mark selector from the relayed mark"
        )]
        mark: Option<String>,
        #[arg(long, help = "Take back without a prompt")]
        yes: bool,
    },
    /// List open Knowledge proposals with full review details.
    Proposals(ProposalListOptions),
    /// Show agents' reads per day of each entry over the reads window.
    Reads {
        #[arg(long, help = "Space to inspect")]
        space: Option<String>,
    },
    /// Remove an entry directly or open a removal proposal as a Contributor.
    Remove {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Current version being removed")]
        version: i64,
        #[arg(long, help = "Confirm removal without prompting")]
        yes: bool,
    },
    /// Restore the content and summary of a prior version.
    Restore {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(
            long,
            allow_negative_numbers = true,
            help = "Historical version to restore"
        )]
        version: i64,
    },
    /// Set or clear an entry's time-sensitive review date.
    ReviewDate {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(
            long,
            conflicts_with = "clear",
            required_unless_present = "clear",
            help = "Calendar date as YYYY-MM-DD"
        )]
        on: Option<String>,
        #[arg(
            long,
            conflicts_with = "on",
            required_unless_present = "on",
            help = "Clear the review date"
        )]
        clear: bool,
    },
    /// Mark or unmark a Knowledge entry as a Rule directly, or open a proposal as a Contributor.
    Rule {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Current version being marked")]
        version: i64,
        #[arg(long, action = ArgAction::Set, required = true, help = "Whether the entry is a Rule")]
        rule: bool,
    },
    /// List the space's Rules and their shares of the Rules limit.
    Rules {
        #[arg(long, help = "Space to list Rules from")]
        space: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Show an entry's latest or chosen version.
    Show {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, allow_negative_numbers = true, help = "Version number to show")]
        version: Option<i64>,
    },
    /// Mark an entry up to date without changing its content.
    UpToDate {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Version to mark; defaults to the current version")]
        version: Option<i64>,
        #[arg(
            long,
            help = "Your person's exact words when relaying through an agent"
        )]
        quote: Option<String>,
    },
    /// Write a knowledge entry directly or open a creation proposal as a Contributor.
    #[command(group(ArgGroup::new("source").required(true)
        .args(["content", "content_file"])))]
    Write {
        #[arg(long, help = "Space to write the entry in")]
        space: Option<String>,
        #[arg(help = "Entry path, such as deploy/staging.md")]
        path: String,
        #[arg(long, help = "Display name override")]
        name: Option<String>,
        #[arg(long, help = "Short summary of the entry")]
        summary: String,
        #[command(flatten)]
        content: ContentOptions,
    },
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalListOptions {
    #[arg(long, help = "Space to list open proposals from")]
    pub space: Option<String>,
    #[arg(long, value_enum, help = "Group open proposals by batch or folder")]
    pub by: Option<ProposalGrouping>,
    #[arg(long, help = "Filter to one proposal request by key or ID")]
    pub batch: Option<String>,
    #[arg(long, help = "Filter to proposals targeting one folder")]
    pub folder: Option<String>,
    #[command(flatten)]
    pub page: Page,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum ProposalGrouping {
    Batch,
    Folder,
}

impl ProposalGrouping {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Batch => "batch",
            Self::Folder => "folder",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum OutputMode {
    Human,
    Json,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum MemberCommand {
    /// Add a person to a space.
    Add {
        #[arg(long, help = "Space to add the person to")]
        space: Option<String>,
        #[arg(help = "Username or ID of the person to add")]
        username: String,
        #[arg(
            long,
            value_enum,
            help = "Space role for the person. Defaults to the space's joining role"
        )]
        role: Option<Role>,
    },
    /// Change a person or sponsored agent's role.
    Change {
        #[arg(long, help = "Space containing the member")]
        space: Option<String>,
        #[arg(
            value_name = "MEMBER",
            help = "Username of the person or name or ID of the agent"
        )]
        member: String,
        #[arg(long, help = "Username or ID of the agent's sponsor")]
        sponsor: Option<String>,
        #[arg(long, value_enum, help = "New space role for the member")]
        role: Role,
        #[arg(long, help = "Confirm making a person a Viewer without prompting")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview when making a member a Viewer"
        )]
        confirmation: Option<String>,
    },
    /// List one page of people and their agents.
    List {
        #[arg(long, help = "Space to list members from")]
        space: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Remove a person and their agents after preview and confirmation.
    Remove {
        #[arg(long, help = "Space to remove the person from")]
        space: Option<String>,
        #[arg(help = "Username of the person to remove")]
        username: String,
        #[arg(long, help = "Confirm removal without prompting")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum AddedRole {
    Contributor,
    Viewer,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum PersonRequestCommand {
    /// Accept a goal ownership offer.
    Accept {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(value_name = "REQUEST")]
        person_request: String,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Acknowledge a Blocked goal request and promise an answer time.
    Ack {
        #[arg(long)]
        space: Option<String>,
        #[arg(value_name = "REQUEST")]
        person_request: String,
        #[arg(long, help = "Future RFC 3339 answer time")]
        by: String,
        #[arg(long, help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Answer a Question.
    #[command(group(ArgGroup::new("answer_input").required(true).args(["answer", "option"])))]
    Answer {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(help = "Written answer, including when the Question has options")]
        answer: Option<String>,
        #[arg(long, value_name = "ID", help = "ID of the chosen Question option")]
        option: Option<String>,
    },
    /// Approve a Knowledge proposal or an agent's join, by key, ID, address or short link. An Approval is approved only in the browser.
    Approve {
        #[command(flatten)]
        edit: GoalEditOptions,
        #[arg(long, help = "Approval version printed by request show for a proposal")]
        version: Option<String>,
        #[arg(long, conflicts_with = "version", help = "Proposal hash you read")]
        hash: Option<String>,
        #[command(flatten)]
        changes: KnowledgeApprovalChanges,
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(
            long,
            help = "Print the destination and exit without waiting for a browser OK"
        )]
        no_wait: bool,
    },
    /// Propose changes to an entry's name, summary or content.
    #[command(group(ArgGroup::new("changes").required(true).multiple(true)
        .args(["path", "name", "summary", "content", "content_file"])))]
    Change {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Entry version the proposal is based on")]
        version: i64,
        #[command(flatten)]
        changes: KnowledgeChanges,
        #[arg(
            long,
            value_name = "TEXT",
            help = "One-line reason for the change (required for agents; not accepted from people)"
        )]
        rationale: Option<String>,
    },
    /// Confirm the goal an Achievement request asks about, after reading what it rests on.
    Confirm {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(long, help = "Confirm without a prompt")]
        yes: bool,
        #[arg(long, help = "Print the step-up link without waiting")]
        no_wait: bool,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
    },
    /// Propose creating a knowledge entry.
    #[command(group(ArgGroup::new("source").required(true)
        .args(["content", "content_file"])))]
    Create {
        #[arg(long, help = "Space to propose the entry in")]
        space: Option<String>,
        #[arg(help = "Entry path, such as deploy/staging.md")]
        path: String,
        #[arg(long, help = "Display name override")]
        name: Option<String>,
        #[arg(long, help = "Short summary of the entry")]
        summary: String,
        #[command(flatten)]
        content: ContentOptions,
        #[arg(
            long,
            value_name = "TEXT",
            help = "One-line reason for the proposal (required for agents; not accepted from people)"
        )]
        rationale: Option<String>,
    },
    /// Decline an Approval, single Knowledge proposal, or Question on a finished task by its key, ID, address or short link.
    Decline {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(
            long,
            help = "Reason for declining the request (optional for Approvals)"
        )]
        reason: Option<String>,
        #[arg(
            long,
            help = "Duplicate entry for a Knowledge decline, by key, ID, path, address or short link"
        )]
        duplicate_of: Option<String>,
        #[arg(long, help = "Optional words for a Knowledge decline")]
        text: Option<String>,
    },
    /// Propose deletion without confirmation; approval deletes the entry.
    Delete {
        #[arg(long, help = "Space containing the entry")]
        space: Option<String>,
        #[arg(help = "Entry path, key, ID, text reference, address or short link")]
        entry: String,
        #[arg(long, help = "Entry version the proposal is based on")]
        version: i64,
        #[arg(
            long,
            value_name = "TEXT",
            help = "One-line reason for the deletion (required for agents; not accepted from people)"
        )]
        rationale: Option<String>,
    },
    /// List what waits on you, a space's requests, or decisions agents recorded in your name.
    List {
        #[arg(long, help = "List this space's requests instead")]
        space: Option<String>,
        #[arg(
            long,
            value_enum,
            requires = "space",
            help = "Filter a space's requests by status"
        )]
        status: Option<PersonRequestStatus>,
        #[arg(
            long,
            requires = "space",
            help = "Find a space's requests of any kind by their own words (question, approval, result, checks or proposal; not task/goal titles or join requests)"
        )]
        keyword: Option<String>,
        #[arg(long, conflicts_with_all = ["status", "keyword"], help = "List decisions agents recorded in your name")]
        relayed: bool,
        #[arg(
            long,
            requires = "relayed",
            help = "Filter by relaying agent name or ID"
        )]
        agent: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Take back a decision an agent recorded in your name on a request.
    NotMe {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(
            long,
            value_name = "ID",
            help = "ID of the decision to take back, in place of the one the request offers"
        )]
        decision: Option<Uuid>,
        #[arg(long, help = "Take back without a prompt")]
        yes: bool,
    },
    /// Say the goal an Achievement request asks about isn't reached yet.
    NotYet {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(long, help = "What is still missing")]
        reason: String,
        #[arg(long, help = "Check key or ID this Not yet answer concerns")]
        check: Option<String>,
        #[arg(long, value_name = "TEXT", help = QUOTE_HELP)]
        quote: Option<String>,
        #[arg(long, help = GOAL_REVISION_HELP)]
        revision: Option<i64>,
    },
    /// Revise your own pending request, keeping its key.
    Revise {
        #[command(flatten)]
        edit: GoalEditOptions,
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(long, help = "UUID of the proposal to revise")]
        proposal_id: Option<String>,
        #[command(flatten)]
        changes: KnowledgeChanges,
        #[arg(
            long,
            value_name = "TEXT",
            help = "One-line reason for the revised proposal (agents only; a new value without one drops the earlier reason)"
        )]
        rationale: Option<String>,
    },
    /// List one page of a proposal's revisions, newest first, each in full.
    Revisions {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
        #[arg(long, help = "UUID of the proposal")]
        proposal_id: String,
        #[command(flatten)]
        page: Page,
    },
    /// Show a request's fields, content and decision.
    Show {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
    },
    /// Withdraw your own request and its open proposals.
    Withdraw {
        #[arg(long, help = "Space containing the request")]
        space: Option<String>,
        #[arg(
            value_name = "REQUEST",
            help = "Request key, ID, text reference, address or short link"
        )]
        person_request: String,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum PersonRequestStatus {
    Pending,
    Resolved,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum OrgRole {
    Admin,
    Member,
}

impl OrgRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Role {
    Admin,
    Contributor,
    Owner,
    Viewer,
}

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum SpaceView {
    #[default]
    Active,
    Archived,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum SpaceVisibility {
    Open,
    Private,
}

impl SpaceVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Private => "private",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum JoiningRole {
    Admin,
    Contributor,
    Viewer,
}

impl JoiningRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Contributor => "contributor",
            Self::Viewer => "viewer",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum SpaceAdders {
    Contributors,
    Leads,
}

impl SpaceAdders {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Leads => "leads",
            Self::Contributors => "contributors",
        }
    }
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum ServerCommand {
    /// Make a setup link that resets a person's sign-in.
    #[command(name = "setup-link")]
    SetupLink {
        #[arg(
            required_unless_present = "id",
            help = "The person's name, username or ID"
        )]
        person: Option<String>,
        #[arg(long, help = "The person's ID")]
        id: Option<String>,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum SpaceCommand {
    /// Archive a space and end its agents' work and open requests.
    Archive {
        #[arg(help = "Space to archive")]
        space: String,
        #[arg(long, help = "Confirm the archive without a prompt")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
    /// Change a space's name, About line or settings.
    #[command(group(ArgGroup::new("space_changes").required(true).multiple(true).args(["name","about","agent_ok","agent_role","visibility","joining_role","adders"])))]
    Change {
        #[arg(help = "Space slug, such as team")]
        space: String,
        #[arg(long, help = "New space name")]
        name: Option<String>,
        #[arg(
            long,
            help = "New About line, at most 120 characters. An empty string clears the line"
        )]
        about: Option<String>,
        #[arg(long, help = "Require a space lead to approve new agents")]
        agent_ok: Option<bool>,
        #[arg(long, value_enum, help = "Default role for joining agents")]
        agent_role: Option<AddedRole>,
        #[arg(long, value_enum, help = "Who can find the space in an org")]
        visibility: Option<SpaceVisibility>,
        #[arg(long, value_enum, help = "Default role for joining people")]
        joining_role: Option<JoiningRole>,
        #[arg(long, value_enum, help = "Who can add people to the space")]
        adders: Option<SpaceAdders>,
    },
    /// Create a space you own.
    Create {
        #[arg(help = "Space name, such as \"Annual plans\"")]
        name: String,
        #[arg(
            long,
            help = "Slug for the space's address. Defaults to one made from the name"
        )]
        slug: Option<String>,
        #[arg(long, help = "Require a space lead to approve new agents")]
        agent_ok: Option<bool>,
        #[arg(long, value_enum, help = "Default role for joining agents")]
        agent_role: Option<AddedRole>,
        #[arg(long, value_enum, help = "Who can find the space in an org")]
        visibility: Option<SpaceVisibility>,
    },
    /// Permanently delete an archived space.
    Delete {
        #[arg(help = "Space to delete")]
        space: String,
        #[arg(long, help = "The space's exact name")]
        name: Option<String>,
        #[arg(long, help = "Confirm deletion when --name is supplied")]
        yes: bool,
    },
    /// Join an Open space at its joining role.
    Join {
        #[arg(help = "Space slug or ID to join, optionally qualified by namespace")]
        space: String,
    },
    /// Join a space as an Owner through reach.
    JoinAsOwner {
        space: String,
        #[arg(long, help = "Confirm after printing the preview")]
        yes: bool,
    },
    /// Read the current prompt for bringing an agent into a space.
    JoinPrompt {
        space: String,
        #[arg(long, value_parser = JOIN_PROMPT_TOOLS)]
        tool: Option<String>,
        #[arg(long, help = "Print only the text to paste to your agent")]
        prompt_only: bool,
    },
    /// Leave a space, passing your goals and open requests on.
    Leave {
        #[arg(help = "Space slug or ID to leave")]
        space: String,
        #[arg(
            long = "goal",
            value_name = "GOAL=PERSON",
            help = "Goal ID or key and the person ID or username to take it"
        )]
        goals: Vec<String>,
        #[arg(long, help = "Person ID or username to take your open requests")]
        requests: Option<String>,
        #[arg(long, help = "Confirm after printing the preview")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
    /// List one page of spaces you can find.
    List {
        #[command(flatten)]
        page: Page,
        #[arg(
            long,
            value_enum,
            default_value = "active",
            help = "Which spaces to list"
        )]
        view: SpaceView,
        #[arg(long, value_enum, help = "Filter by Open or Private visibility")]
        visibility: Option<SpaceVisibility>,
    },
    /// Restore writes and issue a new agent join code.
    Restore {
        #[arg(help = "Space to restore")]
        space: String,
    },
    /// Rotate the space join code; existing members stay in.
    RotateJoinCode { space: String },
    /// Show a space's fields.
    Show {
        #[arg(help = "Space slug, such as team")]
        space: String,
    },
    /// Set the space later commands on this device act in.
    Use {
        #[arg(help = "Space ID, slug or <namespace>/<space>")]
        space: String,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum CommentCommand {
    /// Comment on a record, or reply to a comment.
    Add {
        #[arg(help = RECORD_HELP)]
        record: String,
        #[arg(long, help = "The comment's text")]
        body: String,
        #[arg(
            long,
            value_name = "COMMENT",
            help = "Number of the comment to reply to"
        )]
        reply_to: Option<i64>,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// Delete your comment.
    Delete {
        #[arg(help = RECORD_HELP)]
        record: String,
        #[arg(help = "The comment's number on the record")]
        comment: i64,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// Change your comment's text.
    Edit {
        #[arg(help = RECORD_HELP)]
        record: String,
        #[arg(help = "The comment's number on the record")]
        comment: i64,
        #[arg(long, help = "The comment's new text")]
        body: String,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// List one page of a record's comments, replies indented.
    List {
        #[arg(help = RECORD_HELP)]
        record: String,
        #[command(flatten)]
        page: Page,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
    /// Remove a comment's text for good, as the space's Owner.
    Remove {
        #[arg(help = RECORD_HELP)]
        record: String,
        #[arg(help = "The comment's number on the record")]
        comment: i64,
        #[arg(long, help = "Remove without asking")]
        yes: bool,
        #[arg(long, help = SPACE_HELP)]
        space: Option<String>,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum NamespaceCommand {
    /// Copy the account join prompt and the tool's connect steps.
    JoinPrompt {
        #[arg(value_name = "NAMESPACE", help = "Namespace slug or ID")]
        name: String,
        #[arg(long, value_parser = JOIN_PROMPT_TOOLS)]
        tool: Option<String>,
        #[arg(long)]
        prompt_only: bool,
    },
    /// List one page of your namespaces, Personal first.
    List(Page),
    /// Show a namespace's address, your role and what it allows.
    Show {
        // Not `namespace`, which is the global flag's argument ID.
        #[arg(value_name = "NAMESPACE", help = "Namespace slug or ID")]
        name: String,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum PersonCommand {
    /// Add a person to the org.
    Add {
        #[arg(help = "The person's name")]
        name: String,
        #[arg(
            long,
            value_name = "ID",
            conflicts_with = "username",
            help = "The person's ID or username"
        )]
        id: Option<String>,
        #[arg(long, help = "Username for a new account")]
        username: Option<String>,
    },
    /// Change a person's name or org role.
    #[command(group(ArgGroup::new("person_changes").required(true).multiple(true).args(["name", "role"])))]
    Change {
        #[arg(help = "Person ID")]
        person: String,
        #[arg(long, help = "New name")]
        name: Option<String>,
        #[arg(long, value_enum, help = "New org role")]
        role: Option<OrgRole>,
    },
    /// List one page of names and usernames.
    List(Page),
    /// Remove a person from the org after showing what that changes.
    #[command(group(ArgGroup::new("removed").required(true).args(["person", "id"])))]
    Remove {
        #[arg(help = "The person's username, display name or ID")]
        person: Option<String>,
        #[arg(long, value_name = "UUID", help = "The person's ID")]
        id: Option<String>,
        #[arg(long, help = "Remove without asking")]
        yes: bool,
        #[arg(
            long,
            value_name = "VALUE",
            help = "Confirm with the value shown in the preview"
        )]
        confirmation: Option<String>,
    },
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum AccountCommand {
    /// Open the account deletion page in your browser.
    Delete,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum ProfileCommand {
    /// Change your name, username, time zone or email.
    #[command(group(ArgGroup::new("profile_changes").required(true).multiple(true).args(["name", "username", "time_zone", "email"])))]
    Change {
        #[arg(long, help = "New name")]
        name: Option<String>,
        #[arg(long, help = "New username")]
        username: Option<String>,
        #[arg(long, value_name = "ZONE", help = "New IANA time zone")]
        time_zone: Option<String>,
        #[arg(long, value_name = "ADDRESS", help = "New email address")]
        email: Option<String>,
    },
    /// Show your name, username, email and time zone.
    Show,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum PinCommand {
    /// Pin a record at the end of the list.
    Add {
        #[arg(long)]
        space: Option<String>,
        record: String,
        #[arg(long, value_parser = parse_positive_version)]
        version: Option<i64>,
    },
    /// List a space's pins in order.
    List {
        #[arg(long)]
        space: Option<String>,
        #[arg(long, value_enum)]
        kind: Option<PinKind>,
        #[command(flatten)]
        page: Page,
    },
    /// Move a pin to another place.
    Move {
        #[arg(long)]
        space: Option<String>,
        record: String,
        #[arg(long, allow_negative_numbers = true)]
        to: i64,
    },
    /// Unpin a record.
    Remove {
        #[arg(long)]
        space: Option<String>,
        record: String,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum PinKind {
    Entry,
    File,
    Goal,
    Link,
    LiveView,
}

fn parse_positive_version(text: &str) -> Result<i64, String> {
    parse_file_version(text)
        .ok_or_else(|| "Choose a positive file version up to 9223372036854775807.".to_owned())
}

fn parse_file_version_selector(text: &str) -> Result<i64, String> {
    parse_positive_version(text.strip_prefix('v').unwrap_or(text))
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum TaskCommand {
    /// Accept a finished task's result version.
    Accept {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(
            long,
            value_name = "VERSION",
            value_parser = parse_result_version,
            help = "Result version you read, such as v1 or 1"
        )]
        version: i64,
        #[arg(
            long,
            default_value_t = 0,
            allow_negative_numbers = true,
            help = "Latest review revision you read (defaults to 0)"
        )]
        after: i64,
    },
    /// Record that a picked-up suggestion was addressed by a checkpoint or result decision.
    Address {
        #[arg(long, help = "Space containing the suggestion")]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID, text reference, address or short link")]
        suggestion: String,
        #[arg(long, value_name = "ID", help = "Checkpoint or result decision ID")]
        by: String,
    },
    /// Ask the sponsor of a task's agent a question.
    AskSponsor {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(long, help = "Question for the sponsor")]
        words: String,
    },
    /// Cancel a task with a one-line reason.
    Cancel {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task_id: String,
        #[arg(long, help = "One-line reason for canceling the task")]
        reason: String,
        #[arg(long, help = "Confirm cancellation without prompting")]
        yes: bool,
    },
    /// Change a task's title, result or goal.
    Change(TaskChangeOptions),
    /// Save a checkpoint on a task you hold, as its agent.
    Checkpoint(CheckpointOptions),
    /// Claim a planned task or renew your claim, as an agent.
    Claim(TaskClaimOptions),
    /// Plan a child task under a parent task, as an agent.
    Create(TaskCreateOptions),
    /// Decline a finished task's result version.
    Decline {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(
            long,
            value_name = "VERSION",
            value_parser = parse_result_version,
            help = "Result version you read, such as v1 or 1"
        )]
        version: i64,
        #[arg(long, value_enum, help = "Reason for declining the task")]
        reason: TaskDeclineReason,
        #[arg(
            long,
            required_if_eq("reason", "duplicate"),
            help = "Duplicate task key, ID, address or short link in the same space"
        )]
        of: Option<String>,
        #[arg(
            long,
            default_value_t = 0,
            allow_negative_numbers = true,
            help = "Latest review revision you read (defaults to 0)"
        )]
        after: i64,
    },
    /// Decline a picked-up suggestion with a reason.
    #[command(name = "decline-suggestion")]
    DeclineSuggestion {
        #[arg(long, help = "Space containing the suggestion")]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID, text reference, address or short link")]
        suggestion: String,
        #[arg(long, help = "Why the suggestion wasn't taken up")]
        reason: String,
    },
    /// Finish a task you hold, with a result headline or failure reason.
    Finish(TaskFinishOptions),
    /// Read one page of a task's checkpoints, oldest first, with the total.
    History {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[command(flatten)]
        page: Page,
    },
    /// List a space's tasks in their groups, a page of each.
    List {
        #[arg(long, help = "Space to list tasks from")]
        space: Option<String>,
        #[command(flatten)]
        page: Page,
        #[command(flatten)]
        filters: TaskFilters,
    },
    /// Take back a verdict an agent recorded in your name on a task.
    NotMe {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(
            long,
            value_name = "ID",
            help = "ID of the verdict to take back, as task show prints it"
        )]
        decision: Uuid,
        #[arg(long, help = "Take back without a prompt")]
        yes: bool,
    },
    /// Read a task's outline as text: its records by chapter, and what waits on people.
    Outline {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[command(flatten)]
        options: OutlineOptions,
    },
    /// Take one canceled blocker out of what a task waits on.
    RemoveBlocker {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(help = "Canceled blocker task key, ID, text reference, address or short link")]
        blocker: String,
    },
    /// Return a finished task's result version for another attempt.
    Return {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(
            long,
            value_name = "VERSION",
            value_parser = parse_result_version,
            help = "Result version you read, such as v1 or 1"
        )]
        version: i64,
        #[arg(long, help = "What needs work before returning the task")]
        reason: String,
        #[arg(long, value_enum, help = "Optional return tag")]
        tag: Option<TaskReturnTag>,
        #[arg(
            long,
            default_value_t = 0,
            allow_negative_numbers = true,
            help = "Latest review revision you read (defaults to 0)"
        )]
        after: i64,
    },
    /// Ask for review on a finished task, rotating among outside space leads unless --reviewer is given.
    Review {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(
            long,
            help = "Reviewer username or ID (defaults to rotation among outside space leads)"
        )]
        reviewer: Option<String>,
    },
    /// Show task fields and the latest result, or list every result version with --results.
    Show(TaskShowOptions),
    /// Start a task and hold its claim, as an agent.
    Start(TaskStartOptions),
    /// Send a suggestion to the agent working on a task.
    Suggest(TaskSuggestOptions),
    /// Record a verification pass or failure on one Verified item of a finished task.
    #[command(group(ArgGroup::new("verdict").required(true).args(["pass", "fail"])))]
    Verify {
        #[arg(long, help = "Space containing the task")]
        space: Option<String>,
        #[arg(help = "Task key, ID, text reference, address or short link")]
        task: String,
        #[arg(help = "Verified item key, such as V-1")]
        item: String,
        #[arg(long, help = "Mark the item as passing")]
        pass: bool,
        #[arg(long, help = "Mark the item as failing")]
        fail: bool,
        #[arg(long, help = "Link to verification evidence")]
        evidence: Option<String>,
        #[arg(long, help = "Verification note")]
        note: Option<String>,
        #[arg(
            long,
            allow_negative_numbers = true,
            help = "Result version; defaults to the latest version"
        )]
        version: Option<i64>,
    },
    /// Withdraw an unpicked-up suggestion you or your agent sent.
    Withdraw {
        #[arg(long, help = "Space containing the suggestion")]
        space: Option<String>,
        #[arg(help = "Suggestion key, ID, text reference, address or short link")]
        suggestion: String,
    },
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[command(group(ArgGroup::new("changes").required(true).multiple(true)
    .args(["title", "goal", "body_file"])))]
pub(crate) struct TaskChangeOptions {
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(long, help = "New task title")]
    pub title: Option<String>,
    #[arg(long, help = "Goal key or ID in this space, or `unfiled`")]
    pub goal: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "Read a JSON object holding result from a file or stdin"
    )]
    pub body_file: Option<PathBuf>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskClaimOptions {
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(
        long,
        help = "Take over another agent's claim where the server allows it"
    )]
    pub take_over: bool,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskCreateOptions {
    #[arg(long, help = "Space containing the parent task")]
    pub space: Option<String>,
    #[arg(
        long,
        help = "Parent task key, ID, text reference, address or short link"
    )]
    pub parent: String,
    #[arg(long, help = "Planned task title")]
    pub title: String,
    #[arg(long, help = "One line saying what the planned task is for")]
    pub brief: Option<String>,
    #[arg(long, help = "Blocking task key or ID in this space; repeatable")]
    pub blocked_by: Vec<String>,
    #[arg(long, help = "Linked Knowledge path or ID in this space; repeatable")]
    pub knowledge: Vec<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskSuggestOptions {
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(
        long,
        value_name = "KEY[@REV]",
        help = "Record key or ID, optionally at its revision; repeat to select several"
    )]
    pub on: Vec<String>,
    #[arg(long, help = "Suggestion words; omit to read standard input")]
    pub words: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskStartOptions {
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(long, help = "Task title")]
    pub title: String,
    #[arg(long, help = "Goal key or ID in this space; omit for Unfiled")]
    pub goal: Option<String>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum TaskDeclineReason {
    Duplicate,
    NotNeeded,
    WrongApproach,
}

impl TaskDeclineReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::NotNeeded => "not_needed",
            Self::WrongApproach => "wrong_approach",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum TaskReturnTag {
    HasErrors,
    Incomplete,
    NeedsEvidence,
}

impl TaskReturnTag {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HasErrors => "has_errors",
            Self::Incomplete => "incomplete",
            Self::NeedsEvidence => "needs_evidence",
        }
    }
}

fn parse_steps(raw: &str) -> Result<(i64, i64), String> {
    raw.split_once('/')
        .and_then(|(done, of)| Some((done.parse().ok()?, of.parse().ok()?)))
        .ok_or_else(|| "Steps must be done/of, such as 3/7.".to_owned())
}

fn parse_result_version(raw: &str) -> Result<i64, String> {
    let digits = raw.strip_prefix(['v', 'V']).unwrap_or(raw);
    let version = digits
        .parse::<i64>()
        .map_err(|_| "Result version must be a positive integer like 1 or v1.".to_owned())?;
    if version < 1 {
        return Err("Result version must be a positive integer like 1 or v1.".to_owned());
    }
    Ok(version)
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum TaskState {
    Canceled,
    Done,
    Failed,
    Planned,
    Waiting,
    Working,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointOptions {
    #[command(flatten)]
    #[builder(default = SpendOptions::default())]
    pub spend: SpendOptions,
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(long, help = "One line on where the work stands")]
    pub headline: String,
    #[arg(long, conflicts_with = "body_file", help = "The checkpoint's text")]
    pub body: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "Read the text from a file or stdin"
    )]
    pub body_file: Option<PathBuf>,
    #[arg(long, value_name = "DONE/OF", value_parser = parse_steps, help = "Such as 3/7")]
    pub steps: Option<(i64, i64)>,
}

#[derive(Clone, Debug, Parser, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[command(name = "lorebay", version, about = "The Lorebay command-line client")]
pub(crate) struct Cli {
    #[arg(long, global = true, help = "Print JSON records and list items")]
    pub json: bool,
    #[arg(
        long,
        global = true,
        help = "Slug or ID of the saved sign-in to use once, or of the org to preselect on login"
    )]
    pub namespace: Option<String>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ContentOptions {
    #[arg(long, conflicts_with = "content_file", help = "UTF-8 content text")]
    pub content: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "Read UTF-8 content from a file, or '-' for standard input"
    )]
    pub content_file: Option<PathBuf>,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[group(multiple = true)]
pub(crate) struct KnowledgeChanges {
    #[arg(long, help = "New entry path")]
    pub path: Option<String>,
    #[arg(long, help = "New display name")]
    pub name: Option<String>,
    #[arg(long, help = "New summary of the entry")]
    pub summary: Option<String>,
    #[command(flatten)]
    pub content: ContentOptions,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeApprovalChanges {
    #[command(flatten)]
    pub fields: KnowledgeChanges,
    #[arg(long, value_name = "PATH|-", conflicts_with_all = ["content", "content_file"], help = "Read approval content from a file or standard input")]
    pub body_file: Option<PathBuf>,
}

impl KnowledgeApprovalChanges {
    pub fn has_edits(&self) -> bool {
        self.fields.path.is_some()
            || self.fields.name.is_some()
            || self.fields.summary.is_some()
            || self.fields.content.content.is_some()
            || self.fields.content.content_file.is_some()
            || self.body_file.is_some()
    }
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[group(multiple = true)]
pub(crate) struct KnowledgeEdits {
    #[arg(long, help = "New display name")]
    pub name: Option<String>,
    #[arg(long, help = "New summary of the entry")]
    pub summary: Option<String>,
    #[arg(
        long = "remove-file",
        value_name = "ID|NAME",
        help = "Attached file to remove, by ID, key or name; repeat for more"
    )]
    pub remove_file: Vec<String>,
    #[command(flatten)]
    pub content: ContentOptions,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Page {
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Continue after the cursor from a previous part"
    )]
    pub after: Option<String>,
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutlineOptions {
    #[arg(long, help = "Read one chapter, by its number")]
    pub chapter: Option<u64>,
    #[arg(long, help = "Which part of an outline that comes in parts")]
    pub part: Option<u64>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Revision the text gave; part 2 and later need it"
    )]
    pub revision: Option<String>,
    #[arg(
        long,
        value_enum,
        help = "Order of chapters and records (default oldest)"
    )]
    pub order: Option<OutlineOrder>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum OutlineOrder {
    Newest,
    Oldest,
}

impl OutlineOrder {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Newest => "newest",
            Self::Oldest => "oldest",
        }
    }
}

#[derive(Args, Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskFilters {
    #[arg(long, help = "Filter by assigned person ID or username")]
    pub person: Option<String>,
    #[arg(long, help = "Filter by stable named agent ID")]
    pub agent: Option<String>,
    #[arg(
        long,
        help = "Show only tasks under this goal (key or ID), or unfiled ones with `unfiled`"
    )]
    pub goal: Option<String>,
    #[arg(long, value_enum, help = "Filter by task state")]
    pub state: Option<TaskState>,
    #[arg(
        long,
        help = "Show only your working and waiting tasks; for a person, their agents' tasks"
    )]
    pub own: bool,
    #[arg(long, help = "Show only claimable planned tasks")]
    pub claimable: bool,
    #[arg(long, help = "Search tasks by key, or by keyword in title or result")]
    pub keyword: Option<String>,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Canceled => "canceled",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Planned => "planned",
            Self::Waiting => "waiting",
            Self::Working => "working",
        }
    }
}

impl AddedRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contributor => "contributor",
            Self::Viewer => "viewer",
        }
    }
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Contributor => "contributor",
            Self::Owner => "owner",
            Self::Viewer => "viewer",
        }
    }
}

impl PersonRequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Resolved => "resolved",
        }
    }
}

#[derive(Clone, Debug, Default, Args, TypedBuilder)]
#[builder(field_defaults(setter(into), default = None))]
pub(crate) struct SpendOptions {
    #[arg(
        long,
        help = "Standing period number, counted from the first repeating period"
    )]
    pub spend_period: Option<i64>,
    #[arg(
        long,
        conflicts_with = "spend_unsplit",
        help = "Spending attributed to this period"
    )]
    pub spend_period_amount: Option<f64>,
    #[arg(long, help = "Spending across periods that cannot be split")]
    pub spend_unsplit: Option<f64>,
    #[arg(long, help = "Your cumulative spend on the goal so far")]
    pub spend_amount: Option<f64>,
    #[arg(long, help = "The reported unit, without conversion")]
    pub spend_unit: Option<String>,
    #[arg(long, value_parser = ["metered", "estimated", "subscription_share"])]
    pub spend_basis: Option<String>,
    #[arg(long, help = "RFC 3339 report time; defaults to now")]
    pub spend_as_of: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalSpendOptions {
    #[arg(
        long,
        help = "Standing period number, counted from the first repeating period"
    )]
    pub spend_period: Option<i64>,
    #[arg(
        long,
        conflicts_with = "spend_unsplit",
        help = "Spending attributed to this period"
    )]
    pub spend_period_amount: Option<f64>,
    #[arg(long, help = "Spending across periods that cannot be split")]
    pub spend_unsplit: Option<f64>,
    #[command(flatten)]
    pub target: GoalReference,
    #[arg(long)]
    pub amount: f64,
    #[arg(long)]
    pub unit: String,
    #[arg(long, value_parser = ["metered", "estimated", "subscription_share"])]
    pub basis: String,
    #[arg(long, help = "RFC 3339 report time; defaults to now")]
    pub as_of: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskFinishOptions {
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long, value_parser = ["done", "failed"])]
    pub state: String,
    #[arg(long, required_if_eq("state", "failed"))]
    pub reason: Option<String>,
    #[arg(long, help = "One-line result headline")]
    pub headline: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "JSON file with the remaining finish fields, or - for stdin"
    )]
    pub body_file: Option<PathBuf>,
    #[command(flatten)]
    pub spend: SpendOptions,
}

#[derive(Clone, Debug, Subcommand)]
pub(crate) enum TokenCommand {
    /// Create a named personal token and show its secret once.
    Create {
        name: String,
        #[arg(long)]
        space: Option<String>,
        #[arg(long,default_value="read",value_parser=["read","read-write"])]
        can: String,
        #[arg(long,default_value="30d",value_parser=["7d","30d","90d","365d"])]
        expires: String,
    },
    /// List your tokens and CLI sign-ins in this namespace.
    List(Page),
    /// Revoke a personal token by ID or name.
    Revoke { token: String },
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskShowOptions {
    #[arg(long, help = "Space containing the task")]
    pub space: Option<String>,
    #[arg(help = "Task key, ID, text reference, address or short link")]
    pub task: String,
    #[arg(long, help = "List every result version, newest first, each in full")]
    pub results: bool,
    #[arg(
        long,
        requires = "results",
        allow_hyphen_values = true,
        help = "Continue after the cursor from a previous part"
    )]
    pub after: Option<String>,
}

#[derive(Clone, Debug, Args, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalUpdateOptions {
    #[command(flatten)]
    pub target: GoalReference,
    #[command(flatten)]
    pub spend: SpendOptions,
    #[arg(long, help = "One-line progress headline")]
    pub headline: String,
    #[arg(long,value_parser=["on_track","at_risk","off_track"],help="Your stated goal health")]
    pub health: String,
    #[arg(
        long,
        conflicts_with = "stopped",
        help = "Report done without achieving the goal"
    )]
    pub done: bool,
    #[arg(long, help = "Stop pursuing, with a one-line reason")]
    pub stopped: Option<String>,
    #[arg(
        long,
        value_name = "PATH|-",
        help = "JSON file with plan, verified, remaining, next and results"
    )]
    pub body_file: Option<PathBuf>,
}
