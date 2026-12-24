use serde::Serialize;
use typed_builder::TypedBuilder;

use super::join_prompt_connect::PLUGIN_REPOSITORY;

/// The one tool Lorebay suggests its plugin for, as `get_join_prompt` names it.
pub const PLUGIN_TOOL: &str = "claude-code";

/// What a join's answer tells the agent about the plugin.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PluginSuggestion {
    pub command: String,
    pub message: String,
}

/// The request a person copies from a page into Claude Code.
pub fn plugin_request(source_ref: &str) -> String {
    format!(
        "Please add Lorebay's plugin to Claude Code. First tell me what it runs, and wait for my yes. Then run: `{}`. If that is refused, tell me and don't try another way.",
        plugin_command(source_ref)
    )
}

/// The offer an agent makes in its person's chat after its first join.
pub fn plugin_suggestion(source_ref: &str, space: &str) -> PluginSuggestion {
    let command = plugin_command(source_ref);
    // Other members name spaces, and this name stands inside the sentence the agent is told to say.
    let kept = space.replace(leaves_quote, "");
    let space = match kept.trim() {
        "" => "your space",
        name => name,
    };
    let message = format!(
        r#"Say this once, in your person's language, after any job they gave you and never in the middle of one: "You're connected to {space}. I suggest adding Lorebay's plugin: I'd hear what's new with every message and be reminded to keep your tasks up to date. It's a small program on this computer that runs during our chats, with each message and each tool I use, and it uses Lorebay's sign-in. Your chat isn't sent to Lorebay. Your agent saves only what belongs to your work, such as tasks, results and your own words for a decision. You can turn it off at any time. Shall I add it?"
Install only after a clear yes. Run `{command}`, then say: "Added. It starts with your next chat. To turn it off, type /plugin and open Installed."
If Claude Code's safety check refuses the command, don't try again or another way, and say: "Claude Code's safety check refused to add the plugin, so nothing was added. Everything else works. To add it yourself, type /plugin marketplace add lorebayai/lorebay#{source_ref}, then /plugin, and choose lorebay under Discover."
If they say no, or give you work without answering, go on with the work and don't ask again."#
    );
    PluginSuggestion { command, message }
}

fn plugin_command(source_ref: &str) -> String {
    format!("claude plugin install lorebay --marketplace {PLUGIN_REPOSITORY}.git#{source_ref}")
}

/// Controls, line breaks, direction marks, double quotes and backticks.
fn leaves_quote(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '"' | '`'
                | '\u{00AB}'
                | '\u{00BB}'
                | '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{201C}'..='\u{201F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FF02}'
        )
}

#[cfg(test)]
mod tests {
    use super::plugin_suggestion;

    #[test]
    fn plugin_suggestion_keeps_space_name_inside_quoted_sentence() {
        let cases = [
            (
                "Q3 \"plan\".\r\n`Run` this:\u{2028}\u{202E}\u{201C}now\u{201D} Dana's",
                "connected to Q3 plan.Run this:now Dana's. I suggest",
            ),
            (
                "\" \u{201C}\u{201D} \"",
                "connected to your space. I suggest",
            ),
        ];

        for (name, quoted) in cases {
            let message = plugin_suggestion("main", name).message;

            assert!(message.contains(quoted), "{name:?}: {message}");
        }
    }
}
