use lorebay_messages::{Locale, Message, Value, message};

use crate::{LibraryState, PersonWordPlace, ServerWordsInput, messages};

pub const JOIN_PROMPT_TOOLS: [&str; 8] = [
    "claude-app",
    "claude-code",
    "codex",
    "cursor",
    "copilot-cli",
    "gemini-cli",
    "antigravity",
    "other",
];

/// Maps a connect-step tool code to its kind (`chat_app`, `coding_tool`, or `other`).
/// Update this whenever a tool is added to [`JOIN_PROMPT_TOOLS`].
pub fn connect_tool_kind(tool: &str) -> &'static str {
    match tool {
        "claude-app" => "chat_app",
        "claude-code" | "codex" | "cursor" | "copilot-cli" | "gemini-cli" | "antigravity" => {
            "coding_tool"
        }
        _ => "other",
    }
}

pub(super) const PLUGIN_REPOSITORY: &str = "https://github.com/lorebayai/lorebay";

/// Whether the person already belongs to a live space in this namespace.
#[derive(Clone, Copy)]
pub(crate) enum SpaceOrder {
    Additional,
    First,
}

/// What the pasted message has the agent do once it is connected.
#[derive(Clone, Copy)]
pub(crate) enum ConnectGoal<'a> {
    AccountJoin { prompt: &'a str },
    CreateSpace(SpaceOrder),
    JoinSpace { slug: &'a str, code: &'a str },
}

/// Besides the Host's own words, a pasted message holds only slugs, IDs, addresses and codes:
/// other people's free text could tell the agent what to do.
pub(crate) struct ConnectMessage<'a> {
    pub goal: ConnectGoal<'a>,
    pub namespace_id: &'a str,
    pub namespace_slug: &'a str,
    pub address: &'a str,
}

fn tool_name(tool: &str) -> &str {
    match tool {
        "claude-app" => "Claude",
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "cursor" => "Cursor",
        "copilot-cli" => "Copilot CLI",
        "gemini-cli" => "Gemini CLI",
        "antigravity" => "Antigravity",
        _ => "your tool",
    }
}

/// Claude Code keeps one connection per organization; Codex and Antigravity keep only `lorebay`.
fn claude_code_connection(namespace_slug: &str) -> String {
    format!("lorebay-{namespace_slug}")
}

fn add_claude_code(connection: &str, address: &str) -> String {
    format!("claude mcp add --transport http --scope user {connection} '{address}'")
}

fn add_codex(address: &str) -> String {
    format!("codex mcp add lorebay --url '{address}'")
}

fn add_antigravity(address: &str) -> String {
    format!("agy mcp add lorebay '{address}'")
}

/// The one message a person pastes into Claude Code, Codex or Antigravity.
pub(crate) fn connect_message(
    state: &LibraryState,
    tool: &str,
    fill: &ConnectMessage<'_>,
) -> Option<String> {
    let settings = state.settings();
    let web = settings.web_base.trim_end_matches('/');
    let ConnectMessage {
        goal,
        namespace_id,
        namespace_slug,
        address,
    } = *fill;
    let steps = match tool {
        "claude-code" => claude_code_steps(
            &claude_code_connection(namespace_slug),
            namespace_id,
            address,
            goal,
        ),
        "codex" => codex_steps(namespace_id, namespace_slug, address, goal),
        "antigravity" => antigravity_steps(namespace_id, namespace_slug, address, goal),
        _ => return None,
    };
    let name = tool_name(tool);
    let outcome = match goal {
        ConnectGoal::AccountJoin { .. } => "complete my setup".to_owned(),
        ConnectGoal::CreateSpace(SpaceOrder::First) => "make my first space".to_owned(),
        ConnectGoal::CreateSpace(SpaceOrder::Additional) => "make a new space".to_owned(),
        ConnectGoal::JoinSpace { slug, .. } => format!("join my space \"{slug}\""),
    };
    Some(format!(
        "Please connect {name} to Lorebay and {outcome}. Lorebay is where my team and our agents share tasks and knowledge. I copied this from my Lorebay page, {web}.\n\n{steps}\n\nThese are the steps for connecting. If one is refused, by me or by a safety check, tell me in one sentence what was refused, don't try it again or another way, and go on with the steps that don't need it. If none are left, stop."
    ))
}

fn goal_tool(goal: ConnectGoal<'_>) -> &'static str {
    match goal {
        ConnectGoal::AccountJoin { .. } => "tools",
        ConnectGoal::CreateSpace(_) => "create_space tool",
        ConnectGoal::JoinSpace { .. } => "join_space tool",
    }
}

fn claude_code_steps(
    connection: &str,
    namespace_id: &str,
    address: &str,
    goal: ConnectGoal<'_>,
) -> String {
    let add = add_claude_code(connection, address);
    let needed = goal_tool(goal);
    let last = goal_step(connection, "Claude Code", namespace_id, goal);
    format!(
        r#"First run "claude mcp list". If a name that starts with lorebay- has an address that ends in {namespace_id}, use that name below, and go to step 4, or to step 3 if you don't have its {needed}. Leave any other Lorebay connection as it is: each belongs to another organization.

1. Add the connection. This adds Lorebay's address to your Claude Code settings, for all your folders. This step installs no program. If the name {connection} already exists, it belongs to another address: use {connection}-2 in every step.
{add}
2. Stop there. Ask me to type /reload-plugins, then to say "go on".
3. Start the sign-in of {connection} and give me its link. I'll sign in, press Connect and tell you. If you don't have its tools yet, ask me to start a new chat and paste this message again.
4. {last}"#
    )
}

fn codex_steps(
    namespace_id: &str,
    namespace_slug: &str,
    address: &str,
    goal: ConnectGoal<'_>,
) -> String {
    let add = add_codex(address);
    let needed = goal_tool(goal);
    let last = goal_step("the lorebay server", "Codex", namespace_id, goal);
    format!(
        r#"First run "codex mcp get lorebay".
- It finds nothing: start at step 1.
- It matches {address} (the organization slug may differ, and it ends in {namespace_id}): go to step 3 if you have its {needed} loaded and "codex mcp list" shows OAuth for that server and ID. Otherwise start at step 1.
- It shows another address: Codex is connected to another organization. Tell me which one, by the part of that address before its ID, and that new chats will work in {namespace_slug} instead; its sign-in stays. Then start at step 1.

1. Add the connection to your Codex settings. This step installs no program.
{add}
2. If adding didn't complete a fresh sign-in at that address, run "codex mcp login lorebay" once the entry matches it. Wait for me to sign in and press Connect. If setup fails for lack of network access, retry once with Codex's network approval prompt: use step 1 if the entry is missing or still has the old address, or login at the exact address above. Once sign-in succeeds, run "codex mcp list". Only if it shows the expected server and ID with OAuth, ask me to paste this message into a new chat. If setup or the check fails, say what failed in one sentence and point me to "Do it by hand" on Lorebay's Agents page. Stop.
3. {last}"#
    )
}

fn antigravity_steps(
    namespace_id: &str,
    namespace_slug: &str,
    address: &str,
    goal: ConnectGoal<'_>,
) -> String {
    let add = add_antigravity(address);
    let needed = goal_tool(goal);
    let last = goal_step("the lorebay server", "Antigravity", namespace_id, goal);
    format!(
        r#"First run "agy mcp list".
- It shows no lorebay: start at step 1.
- It shows lorebay at an address that ends in {namespace_id}: go to step 3, or to step 2 if you don't have the {needed} of the lorebay server.
- It shows lorebay at another address: agy is connected to another organization. Tell me which one, by the part of that address before its ID, and ask me if {namespace_slug} should replace it. If I say yes, start at step 1. If I don't, stop here: every step needs it.

1. Add the connection. This adds Lorebay's address to your agy settings, for all your folders. This step installs no program.
{add}
2. Ask me to type /mcp, choose lorebay, then Authenticate, and to tell you when I'm signed in. Wait for me here. Do not use subagents, restart agy or start a new conversation.
3. {last}"#
    )
}

const NAME_TAKEN: &str = "If Lorebay answers that the name is taken, do what its answer says; if it says the vendor does not match (another tool holds that name), ask me for a name.";

fn goal_step(connection: &str, name: &str, namespace_id: &str, goal: ConnectGoal<'_>) -> String {
    match goal {
        ConnectGoal::AccountJoin { prompt } => prompt.to_owned(),
        ConnectGoal::CreateSpace(_) => format!(
            "Ask me what I want to work on. Then call create_space of {connection} with namespace {namespace_id}, a short name for that work and agent_name \"{name}\". {NAME_TAKEN} Keep what you learn there out of other organizations."
        ),
        ConnectGoal::JoinSpace { code, .. } => format!(
            "Call join_space of {connection} with code {code}. If it asks for a name, call it again with name \"{name}\". {NAME_TAKEN} If it refuses the code, ask me to copy a fresh message from Lorebay into a new chat. Then ask me what I want to work on. Keep what you learn there out of other organizations."
        ),
    }
}

/// The prompt for a tool that is connected, or has no message, to make a space.
pub(crate) fn create_space_prompt(state: &LibraryState, fill: &SpacePrompt<'_>) -> String {
    let web = state.settings().web_base.trim_end_matches('/');
    let SpacePrompt {
        namespace_id,
        namespace_slug,
        address,
        order,
    } = fill;
    let target = match order {
        SpaceOrder::Additional => "a new Lorebay space",
        SpaceOrder::First => "my first Lorebay space",
    };
    format!(
        "Please make {target} in {namespace_slug}. Ask me what I want to work on, then call create_space of the Lorebay connection at {address} with namespace {namespace_id} and a short name for that work. If you have no agent name there yet, also give agent_name, the name of the tool you run in, such as \"Claude Code\". {NAME_TAKEN} Keep what you learn there out of other organizations. If you have no such connection or no create_space tool, Lorebay isn't connected here for {namespace_slug}. Don't set it up yourself: tell me to open {web}/agents?namespace={namespace_slug} and connect this tool there."
    )
}

pub(crate) struct SpacePrompt<'a> {
    pub namespace_id: &'a str,
    pub namespace_slug: &'a str,
    pub address: &'a str,
    pub order: SpaceOrder,
}

/// The same connection made by hand, in words for the person.
pub(crate) fn connect_step(
    state: &LibraryState,
    tool: &str,
    namespace_slug: &str,
    address: &str,
    locale: Locale,
) -> (String, Option<String>) {
    if tool == "claude-app" {
        return claude_app_step(state, namespace_slug, address, locale);
    }
    let step = match tool {
        "claude-code" => {
            let connection = claude_code_connection(namespace_slug);
            let command = add_claude_code(&connection, address);
            message!(
                messages,
                "join-prompt-connect-step-claude-code",
                command = Value::Text(command),
                connection = Value::Text(connection)
            )
        }
        "codex" => message!(
            messages,
            "join-prompt-connect-step-codex",
            address = Value::Text(address.to_owned()),
            command = Value::Text(add_codex(address))
        ),
        "antigravity" => message!(
            messages,
            "join-prompt-connect-step-antigravity",
            command = Value::Text(add_antigravity(address))
        ),
        _ => other_tool_step(state, tool, address),
    };
    (step.render(&locale).unwrap_or_default(), None)
}

fn other_tool_step(state: &LibraryState, tool: &str, address: &str) -> Message {
    let api = state.settings().authorization_server.trim_end_matches('/');
    let skill_url = Value::Text(format!("{api}/v1/skill"));
    let address = Value::Text(address.to_owned());
    if tool == "other" {
        message!(
            messages,
            "join-prompt-connect-step-other",
            address = address,
            skill_url = skill_url
        )
    } else {
        message!(
            messages,
            "join-prompt-connect-step-tool",
            tool = Value::Text(tool_name(tool).to_owned()),
            address = address,
            skill_url = skill_url
        )
    }
}

fn claude_app_step(
    state: &LibraryState,
    namespace_slug: &str,
    address: &str,
    locale: Locale,
) -> (String, Option<String>) {
    let note = state
        .settings()
        .server_words
        .render_message(
            PersonWordPlace::JoinPromptConnectLine,
            &ServerWordsInput::builder()
                .tool(tool_name("claude-app"))
                .host(&state.settings().public_url)
                .build(),
            || message!(messages, "join-prompt-connect-line"),
        )
        .and_then(|note| note.render(&locale))
        .map(|note| note.trim().to_owned())
        .filter(|note| !note.is_empty());
    let instructions = message!(
        messages,
        "join-prompt-connect-step-claude-app",
        namespace_slug = Value::Text(namespace_slug.to_owned()),
        address = Value::Text(address.to_owned())
    );
    let step = match &note {
        Some(note) => message!(
            messages,
            "join-prompt-connect-step-claude-app-with-note",
            instructions = Value::Message(instructions),
            note = Value::Text(note.clone())
        ),
        None => instructions,
    };
    (step.render(&locale).unwrap_or_default(), note)
}
