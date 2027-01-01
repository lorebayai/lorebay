pub(crate) const ACCESS_DENIED: &str = "access_denied";
pub(crate) const AGENTS_DIR: &str = "agents";
pub(crate) const AGENTS_FILE: &str = "agents.json";
pub(crate) const AGENTS_LOCK: &str = "agents.lock";
pub(crate) const AGENT_DISCONNECTED: &str = "agent.disconnected";
pub(crate) const AGENT_GROUP: &str = "agent";
pub(crate) const AGENT_HEADER: &str = "Lorebay-Agent";
pub(crate) const AGENT_NO_SPACE: &str = "agent.no_space";
pub(crate) const AGENT_SHELLS_DIR: &str = "agent-shells";
pub(crate) const AGENT_SHELL_ENV: &str = "LOREBAY_AGENT_SHELL";
pub(crate) const AMBIGUOUS_RECORD: &str = "More than one record matches. Use its key or ID.";
pub(crate) const ANTIGRAVITY_SESSION_ENV: &str = "ANTIGRAVITY_ROOT_CONVERSATION_ID";
pub(crate) const AUDIT_GROUP: &str = "audit";
pub(crate) const AUDIT_LOG_SURFACE: &str = "audit_log";
pub(crate) const AUTH_UNAUTHORIZED: &str = "auth.unauthorized";
pub(crate) const CALLER_BROWSER_ONLY: &str = "caller.browser_only";
pub(crate) const CALLER_PERSON_ONLY: &str = "caller.person_only";
pub(crate) const HOME_FOLDER: &str = ".lorebay";
pub(crate) const HIDDEN_EVENTS_HEADER: &str = "Lorebay-Hidden-Events";
pub(crate) const HIDDEN_PRIVATE_SPACES_HEADER: &str = "Lorebay-Hidden-Private-Spaces";
pub(crate) const CLAUDE_SESSION_ENV: &str = "CLAUDE_CODE_SESSION_ID";
pub(crate) const CLIENT_ID_FIELD: &str = "client_id";
pub(crate) const CLI_ALREADY_MEMBER: &str = "cli.already_member";
pub(crate) const CLI_BROWSER_STEP: &str = "cli.browser_step";
pub(crate) const CLI_CANCELLED: &str = "cli.cancelled";
pub(crate) const CLI_CONNECTION: &str = "cli.connection";
pub(crate) const CLI_CREDENTIALS: &str = "cli.credentials";
pub(crate) const CLI_DECISION_NOT_RECEIVED: &str = "cli.decision_not_received";
pub(crate) const CLI_DECISION_REFUSED: &str = "cli.decision_refused";
pub(crate) const CLI_LOGIN_REQUIRED: &str = "cli.login_required";
pub(crate) const CLI_NOTHING_TO_TAKE_BACK: &str = "cli.nothing_to_take_back";
pub(crate) const CLI_SIGN_IN_SURFACE: &str = "cli_sign_in";
pub(crate) const CLI_TIMEOUT: &str = "cli.timeout";
pub(crate) const CLI_USAGE: &str = "cli.usage";
pub(crate) const CODE: &str = "code";
pub(crate) const CODEX_SESSION_ENV: &str = "CODEX_SESSION_ID";
pub(crate) const CONNECTION_EXIT: u8 = 8;
pub(crate) const CONTEXT_CHANGED: &str = "knowledge.context_changed";
pub(crate) const CONTEXT_GROUP: &str = "context";
pub(crate) const CONTEXT_PATH: &str = "personal-context";
pub(crate) const CREDENTIALS_FILE: &str = "credentials.json";
pub(crate) const CREDENTIALS_LOCK: &str = "credentials.lock";
pub(crate) const SESSION_HEADER: &str = "Lorebay-Session";
pub(crate) const DEFAULT_DEVICE_NAME: &str = "Command line on an unnamed computer";
pub(crate) const DETAIL: &str = "detail";
pub(crate) const DEVICE_CODE: &str = "device_code";
pub(crate) const DEVICE_NAME_FIELD: &str = "device_name";
pub(crate) const DISCOVERY_PATH: &str = "/v1/discovery";
pub(crate) const ERROR: &str = "error";
pub(crate) const EXIT_CODE: &str = "exit_code";
pub(crate) const FAILURE_EXIT: u8 = 1;
pub(crate) const FEATURE_UNSUPPORTED: &str = "server.feature_unsupported";
pub(crate) const INBOX_GROUP: &str = "inbox";
pub(crate) const INBOX_SURFACE: &str = "inbox";
pub(crate) const FEED_GROUP: &str = "feed";
pub(crate) const FEED_SURFACE: &str = "feed";
pub(crate) const MUTES_SURFACE: &str = "mutes";
pub(crate) const FILE_GROUP: &str = "file";
pub(crate) const GOAL_GROUP: &str = "goal";
pub(crate) const GOAL_STATE_INVALID: &str = "goal.state_invalid";
pub(crate) const KNOWLEDGE_CONFIRM_MISMATCH: &str = "knowledge.confirm_mismatch";
pub(crate) const KNOWLEDGE_GROUP: &str = "knowledge";
pub(crate) const KNOWLEDGE_PATH_TAKEN: &str = "knowledge.path_taken";
pub(crate) const REQUEST_GROUP: &str = "request";
pub(crate) const GRANT_TYPE: &str = "grant_type";
pub(crate) const IDEMPOTENCY_IN_PROGRESS: &str = "idempotency.in_progress";
pub(crate) const IDEMPOTENCY_KEY: &str = "Idempotency-Key";
pub(crate) const INVALID_GRANT: &str = "invalid_grant";
pub(crate) const LOGIN_REQUIRED_EXIT: u8 = 3;
pub(crate) const NOT_FOUND_EXIT: u8 = 4;
pub(crate) const NOT_FOUND_GENERIC: &str = "not_found.generic";
pub(crate) const OAUTH_SURFACE: &str = "oauth";
pub(crate) const OPEN_COMMAND: &str = "open";
pub(crate) const REFRESH_TOKEN: &str = "refresh_token";
pub(crate) const RESOURCE: &str = "resource";
pub(crate) const RUN_CREDENTIAL_ENV: &str = "LOREBAY_RUN_CREDENTIAL";
pub(crate) const RUN_SERVER_ENV: &str = "LOREBAY_SERVER";
// A 256-bit secret in base64url; a run's code and a credential's secret are 44 characters.
pub(crate) const SHORTEST_SECRET: usize = 43;
pub(crate) const SIGN_IN_PATH: &str = "/v1/sign-in";
pub(crate) const UNSUPPORTED_EXIT: u8 = 7;
pub(crate) const USAGE_EXIT: u8 = 2;
pub(crate) const VALIDATION_FAILED: &str = "validation.failed";
pub(crate) const WAITING_EXIT: u8 = 5;
pub(crate) const WEB_API_SURFACE: &str = "web_api";
pub(crate) const WEB_SURFACE: &str = "web";
pub(crate) const MEMBER_GROUP: &str = "member";
pub(crate) const NAMESPACE_GROUP: &str = "namespace";
pub(crate) const NAMESPACES: &str = "namespaces";
pub(crate) const NOTICE: &str = "notice";
pub(crate) const SPACE_SPONSOR_REMOVED: &str = "space.sponsor_removed";
pub(crate) const SPACE_GROUP: &str = "space";
pub(crate) const SPACES: &str = "spaces";
pub(crate) const TASK_GROUP: &str = "task";
pub(crate) const PERSON_GROUP: &str = "person";
pub(crate) const COMMENT_GROUP: &str = "comment";
pub(crate) const COMMENTS_SURFACE: &str = "comments";
pub(crate) const PIN_GROUP: &str = "pin";
pub(crate) const PIN_TARGETS: &str =
    "Pins hold goals, Knowledge entries, live views, files and links.";
pub(crate) const PINS_SURFACE: &str = "pins";
pub(crate) const ACCOUNT_GROUP: &str = "account";
pub(crate) const ACCOUNT_DELETION_SURFACE: &str = "account_deletion";
pub(crate) const PROFILE_GROUP: &str = "profile";
pub(crate) const PROFILE_SURFACE: &str = "profile";
pub(crate) const EXPORT_COMMAND: &str = "export";
pub(crate) const SEARCH_GROUP: &str = "search";
pub(crate) const FILE_SEARCH_SURFACE: &str = "file_search";
pub(crate) const SEARCH_BY_KEY_SURFACE: &str = "search_by_key";
pub(crate) const SEARCH_BY_NAME_SURFACE: &str = "search_by_name";
pub(crate) const SERVER_GROUP: &str = "server";
pub(crate) const SETUP_LINK_VERB: &str = "setup-link";
pub(crate) const SERVER_SETTINGS_SURFACE: &str = "server_settings";
pub(crate) const SETUP_LINK_PERSON_ONLY: &str = "setup_link.person_only";
// Help hides a command path, such as `pin` or `pin list`, when none of its surfaces is listed.
pub(crate) const GATED_COMMANDS: [(&[&str], &[&str]); 14] = [
    (&[WEB_API_SURFACE], &WEB_API_GROUPS),
    (&[AUDIT_LOG_SURFACE], &[AUDIT_GROUP]),
    (&[FEED_SURFACE, MUTES_SURFACE], &[FEED_GROUP]),
    (&[FEED_SURFACE], &["feed list"]),
    (
        &[MUTES_SURFACE],
        &["feed mutes", "feed add-mute", "feed remove-mute"],
    ),
    (&[INBOX_SURFACE], &[INBOX_GROUP]),
    (&[PINS_SURFACE], &[PIN_GROUP]),
    (&[PROFILE_SURFACE], &[PROFILE_GROUP]),
    (&[ACCOUNT_DELETION_SURFACE], &[ACCOUNT_GROUP]),
    (&[SERVER_SETTINGS_SURFACE], &[SERVER_GROUP]),
    (
        &[SEARCH_BY_KEY_SURFACE, SEARCH_BY_NAME_SURFACE],
        &[SEARCH_GROUP],
    ),
    (&[COMMENTS_SURFACE], &[COMMENT_GROUP]),
    (&["tokens"], &["token"]),
    (&[FILE_SEARCH_SURFACE], &["file search"]),
];

pub(crate) const PARTLY_DONE_EXIT: u8 = 6;
pub(crate) const OUTCOME: &str = "outcome";
pub(crate) const OUTCOME_WAITING: &str = "waiting";
pub(crate) const OUTCOME_PARTLY_DONE: &str = "partly_done";
pub(crate) const ITEMS: &str = "items";
pub(crate) const WAITING_ON: &str = "waiting_on";
pub(crate) const AGENT_NOT_WAITING: &str = "agent.not_waiting";
pub(crate) const DESTINATION: &str = "destination";
pub(crate) const REQUEST_ALREADY_DECIDED: &str = "request.already_decided";
pub(crate) const REQUEST_ALREADY_STALE: &str = "request.already_stale";
pub(crate) const REQUEST_ALREADY_WITHDRAWN: &str = "request.already_withdrawn";
pub(crate) const REQUEST_ID: &str = "request_id";
pub(crate) const REQUEST_PREVIEW_CHANGED: &str = "request.preview_changed";

const WEB_API_GROUPS: [&str; 23] = [
    ACCOUNT_GROUP,
    AGENT_GROUP,
    AUDIT_GROUP,
    CONTEXT_GROUP,
    FEED_GROUP,
    INBOX_GROUP,
    GOAL_GROUP,
    KNOWLEDGE_GROUP,
    REQUEST_GROUP,
    FILE_GROUP,
    SPACE_GROUP,
    MEMBER_GROUP,
    TASK_GROUP,
    PERSON_GROUP,
    PIN_GROUP,
    OPEN_COMMAND,
    EXPORT_COMMAND,
    PROFILE_GROUP,
    NAMESPACE_GROUP,
    SEARCH_GROUP,
    COMMENT_GROUP,
    SERVER_GROUP,
    "token",
];
