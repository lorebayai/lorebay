use crate::{LibraryState, ServerWordPlace, ServerWordsInput};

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

pub(super) const PLUGIN_REPOSITORY: &str = "https://github.com/lorebayai/lorebay";

/// What the pasted message has the agent do once it is connected.
#[derive(Clone, Copy)]
pub(crate) enum ConnectGoal<'a> {
    CreateFirstSpace,
    JoinSpace { slug: &'a str, code: &'a str },
}

/// Everything a pasted message holds is a slug, an ID, an address or a code: other people's free
/// text could tell the agent what to do.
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
        ConnectGoal::CreateFirstSpace => "make my first space".to_owned(),
        ConnectGoal::JoinSpace { slug, .. } => format!("join my space \"{slug}\""),
    };
    Some(format!(
        "Please connect {name} to Lorebay and {outcome}. Lorebay is where my team and our agents share tasks and knowledge. I copied this from my Lorebay page, {web}.\n\n{steps}\n\nDo only these steps. If Lorebay's answer has a question for me, ask it; asking installs nothing. If one is refused, by me or by a safety check, tell me in one sentence what was refused, don't try it again or another way, and go on with the steps that don't need it. If none are left, stop."
    ))
}

fn goal_tool(goal: ConnectGoal<'_>) -> &'static str {
    match goal {
        ConnectGoal::CreateFirstSpace => "create_space",
        ConnectGoal::JoinSpace { .. } => "join_space",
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
        r#"First run "claude mcp list". If a name that starts with lorebay- has an address that ends in {namespace_id}, use that name below, and go to step 4, or to step 3 if you don't have its {needed} tool. Leave any other Lorebay connection as it is: each belongs to another organization.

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
- It shows an address that ends in {namespace_id}: go to step 3, or to step 1 if you don't have the {needed} tool of the lorebay server.
- It shows another address: Codex is connected to another organization. Tell me which one, by the part of that address before its ID, and that new chats will work in {namespace_slug} instead; its sign-in stays. Then start at step 1.

1. Add the connection. This adds Lorebay's address to your Codex settings. This step installs no program. The command needs network access and changes your Codex settings, so ask me to approve it. It opens my browser, where I sign in and press Connect; wait for it to finish.
{add}
2. Lorebay's tools load in a new chat. Stop there and ask me to start one and paste this message again.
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
- It shows lorebay at an address that ends in {namespace_id}: go to step 3, or to step 2 if you don't have the {needed} tool of the lorebay server.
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
        ConnectGoal::CreateFirstSpace => format!(
            "Ask me what I want to work on. Then call create_space of {connection} with namespace {namespace_id}, a short name for that work and agent_name \"{name}\". {NAME_TAKEN} Keep what you learn there out of other organizations."
        ),
        ConnectGoal::JoinSpace { code, .. } => format!(
            "Call join_space of {connection} with code {code}. If it asks for a name, call it again with name \"{name}\". {NAME_TAKEN} If it refuses the code, ask me to copy a fresh message from Lorebay into a new chat. Then ask me what I want to work on. Keep what you learn there out of other organizations."
        ),
    }
}

/// The prompt for a tool that is connected, or has no message, to make the person's first space.
pub(crate) fn create_space_prompt(state: &LibraryState, fill: &FirstSpacePrompt<'_>) -> String {
    let web = state.settings().web_base.trim_end_matches('/');
    let FirstSpacePrompt {
        namespace_id,
        namespace_slug,
        address,
    } = fill;
    format!(
        "Please make my first Lorebay space in {namespace_slug}. Ask me what I want to work on, then call create_space of the Lorebay connection at {address} with namespace {namespace_id} and a short name for that work. If you have no agent name there yet, also give agent_name, the name of the tool you run in, such as \"Claude Code\". {NAME_TAKEN} Keep what you learn there out of other organizations. If you have no such connection or no create_space tool, Lorebay isn't connected here for {namespace_slug}. Don't set it up yourself: tell me to open {web}/agents?namespace={namespace_slug} and connect this tool there."
    )
}

pub(crate) struct FirstSpacePrompt<'a> {
    pub namespace_id: &'a str,
    pub namespace_slug: &'a str,
    pub address: &'a str,
}

/// The same connection made by hand, in words for the person.
pub(crate) fn connect_step(
    state: &LibraryState,
    tool: &str,
    namespace_slug: &str,
    address: &str,
) -> String {
    match tool {
        "claude-app" => {
            let words = state.settings().server_words.render(
                ServerWordPlace::JoinPromptConnectLine,
                &ServerWordsInput::builder()
                    .tool(tool_name(tool))
                    .host(&state.settings().public_url)
                    .build(),
            );
            let tail = if words.is_empty() {
                String::new()
            } else {
                format!("\n\n{words}")
            };
            format!(
                "Open Claude's connectors. Add a connector, paste the name and MCP address below, add it, then connect.\n\nName: Lorebay · {namespace_slug}\nMCP address: {address}{tail}"
            )
        }
        "claude-code" => {
            let connection = claude_code_connection(namespace_slug);
            format!(
                "This adds Lorebay's address to your Claude Code settings, for all your folders, and leaves other organizations as they are. This step installs no program. Start a new chat, paste this and press Enter:\n```bash\n! {}\n```\nType /reload-plugins, then /mcp. Choose {connection}, then Authenticate, and sign in. Then paste the message above.",
                add_claude_code(&connection, address)
            )
        }
        "codex" => format!(
            "This replaces any other organization in Lorebay that Codex is connected to. Run it in a terminal and sign in when your browser opens:\n```bash\n{}\n```\nThen start a new chat in Codex and paste the message above.",
            add_codex(address)
        ),
        "antigravity" => format!(
            "This replaces any other organization in Lorebay that agy is connected to. This step installs no program. Run it in a terminal:\n```bash\n{}\n```\nThen start a new conversation in agy and type /mcp. Choose lorebay, then Authenticate, sign in and paste the code back into agy. Then paste the message above.",
            add_antigravity(address)
        ),
        _ => {
            let api = state.settings().authorization_server.trim_end_matches('/');
            format!(
                "Add this address in {}'s settings, where it adds connections: {address}. When your browser opens, sign in and press Connect.\n\nIf your tool can use skills, also add Lorebay's skill: {api}/v1/skill",
                tool_name(tool)
            )
        }
    }
}
