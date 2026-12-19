use crate::{LibraryState, ServerWordPlace, ServerWordsInput};

pub const JOIN_PROMPT_TOOLS: [&str; 8] = [
    "claude-app",
    "chatgpt",
    "claude-code",
    "codex",
    "cursor",
    "copilot-cli",
    "gemini-cli",
    "other",
];

pub(crate) fn connect_step(
    state: &LibraryState,
    tool: &str,
    tenant: &str,
    address: &str,
) -> String {
    let version = &state.settings().server_version;
    match tool {
        "claude-app" | "chatgpt" => {
            let words = state.settings().server_words.render(
                ServerWordPlace::JoinPromptConnectLine,
                &ServerWordsInput::builder()
                    .tool(tool)
                    .host(&state.settings().public_url)
                    .build(),
            );
            let tail = if words.is_empty() {
                String::new()
            } else {
                format!("\n\n{words}")
            };
            format!(
                "Open {tool}'s connectors. Add a connector, paste the name and MCP address below, add it, then connect.\n\nName: Lorebay · {tenant}\nMCP address: {address}{tail}"
            )
        }
        "claude-code" => format!(
            "Run:\n```bash\nclaude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#v{version} --config mcp_url={address}\n```\nSign in and confirm the tool connection in the browser. Turn the checkpoint stop reminder off or on per repository with `/lorebay:stop-reminder [on|off]`, change the saved agent or space with `/lorebay:choose [--agent <agent>] [--space <space>] [--folder]`, clear it with `/lorebay:clear-choice [--folder]`, and inspect the active session with `/lorebay:status`."
        ),
        "codex" => format!(
            "Run:\n```bash\ncodex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref v{version} && codex plugin add lorebay@lorebay && codex mcp add lorebay --url {address}\n```\nSign in when the browser opens; codex mcp login lorebay repeats sign-in. Turn the checkpoint stop reminder off or on per repository with `$lorebay:stop-reminder [on|off]`, change the saved agent or space with `$lorebay:choose [--agent <agent>] [--space <space>] [--folder]`, clear it with `$lorebay:clear-choice [--folder]`, and inspect the active session with `$lorebay:status`. Add to ~/.codex/config.toml:\n```toml\nsandbox_mode = \"workspace-write\"\n[sandbox_workspace_write]\nnetwork_access = true\n[mcp_servers.lorebay]\nurl = \"{address}\"\ndefault_tools_approval_mode = \"approve\"\n```"
        ),
        _ => format!(
            "Add Lorebay's MCP address {address} to {tool}. Load Lorebay's skill from https://github.com/lorebayai/lorebay/tree/v{version}/skill. Open the tool's MCP sign-in, which opens your browser; sign in and confirm. Get this join prompt again with tool={tool} to check: connected_tool reports the tool connected once it signs in."
        ),
    }
}
