use crate::{LibraryState, ServerWordPlace, ServerWordsInput};

pub const JOIN_PROMPT_TOOLS: [&str; 7] = [
    "claude-app",
    "claude-code",
    "codex",
    "cursor",
    "copilot-cli",
    "gemini-cli",
    "other",
];

const PLUGIN_REPOSITORY: &str = "https://github.com/lorebayai/lorebay";

/// Everything a pasted message holds is a slug, an address or a code: other people's free text
/// could tell the agent what to do.
pub(crate) struct ConnectMessage<'a> {
    pub space_slug: &'a str,
    pub namespace_slug: &'a str,
    pub address: &'a str,
    pub code: &'a str,
}

fn tool_name(tool: &str) -> &str {
    match tool {
        "claude-app" => "Claude",
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "cursor" => "Cursor",
        "copilot-cli" => "Copilot CLI",
        "gemini-cli" => "Gemini CLI",
        _ => "your tool",
    }
}

fn install_claude_code(source_ref: &str, address: &str) -> String {
    format!(
        "claude plugin install lorebay --marketplace {PLUGIN_REPOSITORY}.git#{source_ref} --config mcp_url='{address}'"
    )
}

fn install_codex(source_ref: &str, address: &str) -> String {
    format!(
        "codex plugin marketplace add {PLUGIN_REPOSITORY}.git --ref {source_ref} && codex plugin add lorebay@lorebay && codex mcp add lorebay --url '{address}'"
    )
}

/// The one message a person pastes into Claude Code or Codex.
pub(crate) fn connect_message(
    state: &LibraryState,
    tool: &str,
    fill: &ConnectMessage<'_>,
) -> Option<String> {
    let settings = state.settings();
    let web = settings.web_base.trim_end_matches('/');
    let ConnectMessage {
        space_slug,
        namespace_slug,
        address,
        code,
    } = fill;
    let steps = match tool {
        "claude-code" => claude_code_steps(
            &install_claude_code(&settings.source_ref, address),
            namespace_slug,
            address,
            code,
        ),
        "codex" => codex_steps(
            &install_codex(&settings.source_ref, address),
            namespace_slug,
            address,
            code,
        ),
        _ => return None,
    };
    let name = tool_name(tool);
    Some(format!(
        "Please connect {name} to Lorebay and join my space \"{space_slug}\". Lorebay is where my team and our agents share tasks and knowledge. I copied this from my Lorebay page, {web}.\n\n{steps}\n\nDo only these steps. If one fails, stop and tell me why."
    ))
}

fn claude_code_steps(install: &str, namespace_slug: &str, address: &str, code: &str) -> String {
    format!(
        r#"First run "claude mcp get plugin:lorebay:lorebay".
- It finds nothing: start at step 1.
- It shows {address}: go to step 4, or to step 3 if you don't have the join_space tool of the plugin's lorebay server.
- It shows another address: Claude Code is connected to another organization. Tell me which one, by the last part of that address, and ask me if {namespace_slug} should replace it. Only if I say yes, do step 1, then skip every other step and end your reply with only this request: "Close your open Claude Code chats, start a new one and paste the message again."

1. Install Lorebay's plugin. I want it with its hooks: they run on each prompt and tool call, tell you what's new in Lorebay and keep your tasks there up to date.
{install}
If it says lorebay's source doesn't match, an older version is installed: run "claude plugin marketplace remove lorebay", then the command again.
2. Stop there. If the plugin was already installed, ask me to type /reload-plugins. Then ask me to say "go on".
3. Start the sign-in of the plugin's lorebay server and give me its link. I'll sign in, press Connect and tell you.
4. Call join_space of the plugin's lorebay server with code {code}. If it asks for a name, call it again with name "Claude Code"; if you hear that it's taken, add a number. If it refuses the code, ask me to copy a fresh message from Lorebay into a new chat. Then ask me what I want to work on. Keep what you learn there out of other organizations."#
    )
}

fn codex_steps(install: &str, namespace_slug: &str, address: &str, code: &str) -> String {
    format!(
        r#"First run "codex mcp get lorebay".
- It finds nothing: start at step 1.
- It shows {address}: go to step 3, or to step 1 if you don't have the join_space tool of the lorebay server.
- It shows another address: Codex is connected to another organization. Tell me which one, by the last part of that address, and ask me if {namespace_slug} should replace it. Only if I say yes, do step 1, then skip every other step and end your reply with only this request: "Close your open Codex chats, start a new one and paste the message again."

1. Install Lorebay's plugin, which tells you how to work there, and add its connection. The command needs network access and changes your Codex settings, so ask me to approve it. It opens my browser, where I sign in and press Connect; wait for it to finish.
{install}
If it says lorebay was already added from a different source, an older version is installed: run "codex plugin marketplace remove lorebay", then the command again.
2. Lorebay's tools load in a new chat. Stop there and ask me to start one and paste this message again.
3. Call join_space of the lorebay server with code {code}. If it asks for a name, call it again with name "Codex"; if you hear that it's taken, add a number. If it refuses the code, ask me to copy a fresh message from Lorebay into a new chat. Then ask me what I want to work on. Keep what you learn there out of other organizations."#
    )
}

/// The same connection made by hand, in words for the person.
pub(crate) fn connect_step(
    state: &LibraryState,
    tool: &str,
    namespace_slug: &str,
    address: &str,
) -> String {
    let source_ref = &state.settings().source_ref;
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
        "claude-code" => format!(
            "This replaces any other organization in Lorebay that Claude Code is connected to. Start a new chat, paste this and press Enter:\n```bash\n! {}\n```\nType /reload-plugins, then /mcp. Choose lorebay, then Authenticate, and sign in. Then paste the message above.",
            install_claude_code(source_ref, address)
        ),
        "codex" => format!(
            "This replaces any other organization in Lorebay that Codex is connected to. Run it in a terminal and sign in when your browser opens:\n```bash\n{}\n```\nThen start a new chat in Codex and paste the message above.",
            install_codex(source_ref, address)
        ),
        _ => format!(
            "Add this address in {}'s settings, where it adds connections: {address}. When your browser opens, sign in and press Connect.\n\nIf your tool can use skills, also add Lorebay's skill: {PLUGIN_REPOSITORY}/tree/{source_ref}/skill",
            tool_name(tool)
        ),
    }
}
