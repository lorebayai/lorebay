use std::process::Output;

use serde_json::json;

use crate::helpers::{FakeServer, api, assert_success};

#[tokio::test]
async fn namespace_join_prompt_prints_connect_steps_and_prompt_only() {
    let fake = FakeServer::start().await;
    fake.mount_json(
        "GET",
        &format!("/api{}", api("/namespaces/team/join-prompt")),
        200,
        json!({
            "connect_message": "Paste this prompt into Codex.",
            "connect_step": "Run codex mcp add lorebay",
            "prompt": "Connect to team and call create_space.",
        }),
    )
    .await;
    let message = fake
        .run(&["namespace", "join-prompt", "team", "--tool", "codex"])
        .await;
    assert_success(&message);
    let text = stdout(&message);
    assert!(text.contains("Message:"), "{text}");
    assert!(text.contains("Connect:"), "{text}");
    assert!(!text.contains("Prompt:"), "{text}");
    let prompt = fake
        .run(&[
            "namespace",
            "join-prompt",
            "team",
            "--tool",
            "codex",
            "--prompt-only",
        ])
        .await;
    assert_success(&prompt);
    let text = stdout(&prompt);
    assert!(text.contains("create_space"), "{text}");
    assert!(!text.contains("Message:"), "{text}");
    assert!(!text.contains("join code"), "{text}");
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}
