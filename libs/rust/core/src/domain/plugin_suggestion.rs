use std::sync::LazyLock;

use lorebay_types::is_visible;
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;

use super::join_prompt_connect::PLUGIN_REPOSITORY;
use crate::text_safety::shown_characters;

/// The tools Lorebay suggests its plugin for, as `get_join_prompt` names them.
pub const PLUGIN_TOOLS: [&str; 2] = ["claude-code", "codex"];

/// Whether Lorebay offers its plugin for the named tool.
pub fn has_plugin(tool: &str) -> bool {
    PLUGIN_TOOLS.contains(&tool)
}

/// The invitation a tool result gives an agent to relay to its person.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PluginSuggestion {
    pub command: String,
    pub message: String,
}

/// The request a person copies from a page into Claude Code or Codex.
pub fn plugin_request(tool: &str, source_ref: &str) -> String {
    let name = plugin_tool_name(tool);
    let commit_note = if tool == "claude-code" && is_commit_ref(source_ref) {
        " If it fails saying the remote branch was not found, tell me to update Claude Code, then ask you again."
    } else {
        ""
    };
    format!(
        "Please add Lorebay's plugin to {name}. First tell me what it runs, and wait for my yes. Then run: `{}`. If that is refused, tell me and don't try another way.{commit_note}",
        plugin_command(tool, source_ref)
    )
}

/// The offer an agent makes in its person's chat.
pub fn plugin_suggestion(tool: &str, source_ref: &str, space: &str) -> PluginSuggestion {
    let command = plugin_command(tool, source_ref);
    // Other members name spaces, and this name stands inside the sentence the agent is told to say.
    let kept = quotable(space);
    let space = if kept.chars().any(is_visible) {
        kept.trim()
    } else {
        "your space"
    };
    let (offer, tail) = if tool == "codex" {
        (
            format!(
                "You're connected to {space}. If you'd like, I can install Lorebay's plugin on your computer. It's a small program that runs with each message and each tool I use, and reminds me to update your tasks. Where it can read Lorebay's sign-in from Codex (a file or the macOS Keychain), I also hear what's new; elsewhere, news doesn't come automatically. Your chat isn't sent to Lorebay, only what belongs to your work: tasks, results and your own words for a decision. To turn it off, just ask me. Shall I install it?"
            ),
            format!(
                r#"Install only after your person gives a clear yes to this offer in this chat. Run `{command}`, then say: "Added. In your next chat Codex shows the plugin's hooks for you to review. They run only if you trust them. To turn it off, just ask me."
If they ask to turn it off, run `codex plugin remove lorebay@lorebay`; if that is refused, tell them to remove it in Codex's /plugins.
If Codex refuses the command, don't try again or another way, and say: "Codex refused to add the plugin, so the plugin wasn't added. Everything else works.""#
            ),
        )
    } else {
        let commit_note = if tool == "claude-code" && is_commit_ref(source_ref) {
            "\nIf it fails saying the remote branch was not found, this Claude Code is older than 2.1.324: say \"Your Claude Code is too old for this plugin. Update Claude Code, then ask me again.\" and try nothing else."
        } else {
            ""
        };
        (
            format!(
                "You're connected to {space}. If you'd like, I can install Lorebay's plugin on your computer: a small program that runs with each message and tool I use, using Lorebay's sign-in so I hear what's new and remember to update your tasks; your chat isn't sent to Lorebay, only what belongs to your work, such as tasks, results, files and your own words for a decision. To turn it off, just ask me; shall I install it?"
            ),
            format!(
                r#"Install only after a clear yes. Run `{command}`, then say: "Added. It starts with your next chat. To turn it off, just ask me."
If they ask to turn it off, run `claude plugin disable lorebay`; if that is refused, tell them to type /plugin and open Installed.
If Claude Code's safety check refuses the command, don't try again or another way, and say: "Claude Code's safety check refused to add the plugin, so nothing was added. Everything else works. To add it yourself, type /plugin marketplace add lorebayai/lorebay#{source_ref}, then /plugin, and choose lorebay under Discover."{commit_note}"#
            ),
        )
    };
    let when = if tool == "codex" {
        "in the reply that delivers this job's result, once any other requested work is done. Relay any `say` text first"
    } else {
        "after any job they gave you and never in the middle of one"
    };
    let message = format!(
        r#"Say this whole offer once, without shortening it, in your person's language, {when}: "{offer}"
{tail}
If they say no, or give you work without answering, go on with the work and don't ask again."#
    );
    PluginSuggestion { command, message }
}

/// The version of the plugin shipped beside this server.
pub fn plugin_version() -> &'static str {
    PLUGIN_VERSION.as_str()
}

static PLUGIN_VERSION: LazyLock<String> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!(
        "../../../../../skill/.claude-plugin/plugin.json"
    ))
    .ok()
    .and_then(|manifest| manifest.get("version")?.as_str().map(str::to_owned))
    .unwrap_or_default()
});

fn is_commit_ref(source_ref: &str) -> bool {
    source_ref.len() == 40 && source_ref.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn plugin_tool_name(tool: &str) -> &'static str {
    if tool == "codex" {
        "Codex"
    } else {
        "Claude Code"
    }
}

fn plugin_command(tool: &str, source_ref: &str) -> String {
    if tool == "codex" {
        format!(
            "codex plugin marketplace add {PLUGIN_REPOSITORY}.git --ref {source_ref} && codex plugin add lorebay@lorebay"
        )
    } else {
        format!("claude plugin install lorebay --marketplace {PLUGIN_REPOSITORY}.git#{source_ref}")
    }
}

fn quotable(name: &str) -> String {
    shown_characters(name.chars().filter(|&character| !is_quote(character)))
}

/// Double and angle quotation marks and backticks; the apostrophe stays, as names hold it.
fn is_quote(character: char) -> bool {
    matches!(
        character,
        '"' | '`'
            | '\u{00AB}'
            | '\u{00BB}'
            | '\u{201C}'..='\u{201F}'
            | '\u{2039}'
            | '\u{203A}'
            | '\u{2E42}'
            | '\u{300C}'..='\u{300F}'
            | '\u{301D}'..='\u{301F}'
            | '\u{FE41}'..='\u{FE44}'
            | '\u{FF02}'
            | '\u{FF40}'
            | '\u{FF62}'
            | '\u{FF63}'
    )
}

#[cfg(test)]
mod tests {
    use super::{plugin_request, plugin_suggestion};

    #[test]
    fn plugin_suggestion_names_next_step_when_ref_is_a_commit() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let suggestion = plugin_suggestion("claude-code", sha, "Ops").message;
        let request = plugin_request("claude-code", sha);

        assert!(suggestion.contains("2.1.324"));
        assert!(suggestion.contains(
            "Your Claude Code is too old for this plugin. Update Claude Code, then ask me again."
        ));
        assert!(
            request.contains(
                "If it fails saying the remote branch was not found, tell me to update Claude Code, then ask you again."
            )
        );
        for (tool, source_ref) in [
            ("claude-code", "main"),
            ("claude-code", "v0.1.4"),
            ("codex", sha),
            ("other-tool", sha),
        ] {
            assert!(
                !plugin_suggestion(tool, source_ref, "Ops")
                    .message
                    .contains("2.1.324")
            );
            assert!(!plugin_request(tool, source_ref).contains("update Claude Code"));
        }
    }

    #[test]
    fn plugin_suggestion_keeps_space_name_inside_quoted_sentence() {
        let cases = [
            (
                "Q3 \"plan\".\r\n`Run` this:\u{2028}\u{202E}\u{201C}now\u{201D} Dana's",
                "connected to Q3 plan.Run this:now Dana's. If you'd like, I can install",
            ),
            (
                "\" \u{201C}\u{201D} \"",
                "connected to your space. If you'd like, I can install",
            ),
            (
                "\u{300C}\u{200B}\u{3164}\u{300D} \u{2039}\u{E0041}\u{200D}\u{00AD}\u{203A}",
                "connected to your space. If you'd like, I can install",
            ),
            (
                "\u{17B4}",
                "connected to your space. If you'd like, I can install",
            ),
            (
                "\u{FE0F}\u{200D}\u{FE0F}",
                "connected to your space. If you'd like, I can install",
            ),
            (
                "\u{E0100}",
                "connected to your space. If you'd like, I can install",
            ),
            (
                "\u{1D173}Q3\u{FFF9}",
                "connected to Q3. If you'd like, I can install",
            ),
        ];

        for (name, quoted) in cases {
            let message = plugin_suggestion("claude-code", "main", name).message;

            assert!(message.contains(quoted), "{name:?}: {message}");
        }
    }
}
