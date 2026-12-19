use std::fs;
use std::sync::atomic::Ordering;

use lorebay_types::PERSONAL_CONTEXT_DISCLOSURE;

use crate::helpers::{
    SECOND_USERNAME, Server, admit_agent, assert_agent_followed_by_delivery,
    assert_agent_list_delivery, assert_agent_person_only_refusals, assert_agent_record_delivery,
    assert_approve_and_agreed_set, assert_json_error, assert_other_person_isolated,
    assert_set_exit_8_replay, assert_set_stdin_and_file, assert_success, assert_tz_display, body,
    clear_cached_spaces, context_revision, create, create_gated_space, list_items, propose_context,
    propose_knowledge_args, run_in_home, save_agent_credentials, seed_knowledge_entries,
    set_context, show_context, team,
};
use crate::network::{FAIL_CONTEXT_WRITE_KEYED, LOSE_CONTEXT_DELETE, LOSE_CONTEXT_WRITE, Proxy};

#[tokio::test]
async fn context_show_prints_empty_disclosure_and_caches_space_ids() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    clear_cached_spaces(&server);
    let plain = server.run(&["context", "show", "--space", &space]).await;
    assert_success(&plain);
    assert!(plain.stderr.is_empty());
    let stdout = String::from_utf8(plain.stdout).unwrap();
    assert!(stdout.contains("Personal context · Annual plans\nRevision "));
    assert!(stdout.contains("No Personal context in this space."));
    assert!(stdout.contains(PERSONAL_CONTEXT_DISCLOSURE));
    assert_eq!(server.credentials()["spaces"][0]["space_slug"], space);
    assert_eq!(
        server.credentials()["spaces"][0]["space_name"],
        "Annual plans"
    );
    clear_cached_spaces(&server);
    assert_success(&server.run(&["space", "show", &space]).await);
    assert_eq!(server.credentials()["spaces"][0]["space_slug"], space);
    clear_cached_spaces(&server);
    assert_success(&server.run(&["space", "list"]).await);
    assert_eq!(server.credentials()["spaces"][0]["space_slug"], space);
}

#[tokio::test]
async fn context_set_saves_from_text_stdin_and_file_with_disclosure_and_local_time() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Annual plans").await;
    let rev0 = context_revision(&proxy.server, &space).await;
    clear_cached_spaces(&proxy.server);
    proxy.record_space_gets.store(true, Ordering::SeqCst);
    proxy.requests.lock().await.clear();
    let args = [
        "context",
        "set",
        "--space",
        &space,
        "--revision",
        &rev0,
        "--text",
        "Line 1",
    ];
    let saved = proxy.server.run(&args).await;
    assert_success(&saved);
    assert!(String::from_utf8_lossy(&saved.stderr).contains(PERSONAL_CONTEXT_DISCLOSURE));
    let out = String::from_utf8_lossy(&saved.stdout);
    assert!(out.contains("Personal context saved in Annual plans.\nRevision "));
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs[0]["path"].as_str().unwrap().starts_with("GET "));
    assert!(reqs[1]["path"].as_str().unwrap().starts_with("POST "));
    let rev1 = context_revision(&proxy.server, &space).await;
    assert_set_stdin_and_file(&proxy.server, &space, &rev1).await;
    assert_tz_display(&proxy.server, &space).await;
}

#[tokio::test]
async fn context_set_prints_removal_warning_and_refuses_stale_revision() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    let rev0 = context_revision(&server, &space).await;
    let output = server
        .run(&[
            "context",
            "set",
            "--space",
            &space,
            "--revision",
            &rev0,
            "--text",
            "Key sk-proj-0123456789abcdef\u{200B}",
        ])
        .await;
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr
            .matches("1 secret removed from Personal context on line 1. Rotate it.")
            .count(),
        1
    );
    assert_eq!(
        stderr
            .matches("1 hidden character removed on line 1.")
            .count(),
        1
    );
    let stale = server
        .run(&[
            "context",
            "set",
            "--space",
            &space,
            "--revision",
            &rev0,
            "--text",
            "Stale write",
            "--json",
        ])
        .await;
    assert_json_error(&stale, 1, "knowledge.context_changed");
    assert_eq!(
        show_context(&server, &space).await["text"],
        "Key [secret removed by Lorebay]"
    );
}

#[tokio::test]
async fn context_delete_previews_cancels_without_tty_and_confirms() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    let rev0 = context_revision(&server, &space).await;
    let rev1 = set_context(&server, &space, &rev0, "Delete me").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let cancelled = server
        .run(&[
            "context",
            "delete",
            "--space",
            &space,
            "--revision",
            &rev1,
            "--json",
        ])
        .await;
    let error = assert_json_error(&cancelled, 2, "cli.cancelled");
    assert_eq!(error["preview"][0]["space"], "Annual plans");
    assert_eq!(show_context(&server, &space).await["text"], "Delete me");
    let deleted = server
        .run(&[
            "context",
            "delete",
            "--space",
            &space,
            "--revision",
            &rev1,
            "--yes",
        ])
        .await;
    assert_success(&deleted);
    assert!(String::from_utf8_lossy(&deleted.stderr).contains("Space: Annual plans"));
    assert_eq!(deleted.stdout, b"Personal context deleted.\n");
    assert!(show_context(&server, &space).await["text"].is_null());
}

#[tokio::test]
async fn context_propose_approve_and_decline_manage_private_proposals() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    let rev0 = context_revision(&server, &space).await;
    let base = ["--space", space.as_str(), "--revision", rev0.as_str()];
    let p_args = [&["context", "propose", "--text", "No", "--json"][..], &base].concat();
    assert_json_error(&server.run(&p_args).await, 1, "knowledge.agent_only");
    let agent_home = save_agent_credentials(&server, "agent-home", &server.agent("Planner").await);
    let prop_args = [&["context", "propose", "--body-file", "-"][..], &base].concat();
    let proposed = run_in_home(
        &server,
        &agent_home,
        &prop_args,
        Some(b"Note sk-proj-0123456789abcdef"),
    )
    .await;
    assert_success(&proposed);
    assert!(String::from_utf8_lossy(&proposed.stderr).contains("1 secret removed"));
    let prop_out = String::from_utf8_lossy(&proposed.stdout);
    let prop_id = prop_out
        .lines()
        .find_map(|l| l.strip_prefix("Proposal "))
        .unwrap();
    let show = server.run(&["context", "show", "--space", &space]).await;
    assert!(
        String::from_utf8_lossy(&show.stdout).contains(&format!("Proposed by Planner · {prop_id}"))
    );
    let dec_args = [&["context", "decline", prop_id][..], &base].concat();
    assert_eq!(
        server.run(&dec_args).await.stdout,
        b"Private proposal declined. Personal context unchanged.\n"
    );
    assert_approve_and_agreed_set(&server, &agent_home, &space, &rev0).await;
}

#[tokio::test]
async fn context_propose_knowledge_previews_cancels_and_shares_lines() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    let rev0 = context_revision(&server, &space).await;
    let rev1 = set_context(&server, &space, &rev0, "Alpha\nBeta\nGamma").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let cancel_args =
        propose_knowledge_args(&space, &rev1, ("2", "notes/beta.md", "Beta summary"), &[]);
    let cancelled = server.run(&cancel_args).await;
    assert_eq!(cancelled.status.code(), Some(2));
    let cancel_err = String::from_utf8_lossy(&cancelled.stderr);
    for expected in [
        "Path: notes/beta.md",
        "Name: Beta.md",
        "Audience:",
        "Body:\nBeta",
        "Run it again with --yes.",
    ] {
        assert!(cancel_err.contains(expected), "{cancel_err}");
    }
    let share_args = propose_knowledge_args(
        &space,
        &rev1,
        ("1-2", "notes/team.md", "Team sk-proj-0123456789abcdef"),
        &["--yes"],
    );
    let shared = server.run(&share_args).await;
    assert_success(&shared);
    let stderr = String::from_utf8_lossy(&shared.stderr);
    assert!(stderr.contains("Path: notes/team.md"));
    assert!(stderr.contains("Body:\nAlpha\nBeta"));
    assert!(stderr.contains("1 secret removed from the summary. Rotate it."));
    let stdout = String::from_utf8_lossy(&shared.stdout);
    assert!(stdout.contains("Key: R-1"));
    assert!(stdout.contains("Your Personal context is unchanged."));
    assert_eq!(
        show_context(&server, &space).await["text"],
        "Alpha\nBeta\nGamma"
    );
}

#[tokio::test]
async fn context_json_error_includes_removed_and_never_echoes_secret() {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Annual plans").await;
    let rev0 = context_revision(&server, &space).await;
    let rev1 = set_context(&server, &space, &rev0, "Line one").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let secret = "sk-proj-neversecretvalue0123456789";
    let too_long = format!("{} {secret}", "a".repeat(2005));
    let set_args = [
        "context",
        "set",
        "--space",
        &space,
        "--revision",
        &rev1,
        "--text",
        &too_long,
        "--json",
    ];
    let set_err = server.run(&set_args).await;
    assert!(!String::from_utf8_lossy(&set_err.stderr).contains(secret));
    let set_json = assert_json_error(&set_err, 2, "validation.failed");
    assert_eq!(set_json["removed"][0]["kind"], "secret");
    let sum_secret = "sk-proj-summarysecret0123456789";
    let long_sum = format!("{} {sum_secret}", "b".repeat(120));
    let share_args = [
        "context",
        "propose-knowledge",
        "--lines",
        "1",
        "--path",
        "notes/one.md",
        "--summary",
        &long_sum,
        "--space",
        &space,
        "--revision",
        &rev1,
        "--yes",
        "--json",
    ];
    let share_err = server.run(&share_args).await;
    assert!(!String::from_utf8_lossy(&share_err.stderr).contains(sum_secret));
    let share_json = assert_json_error(&share_err, 2, "validation.failed");
    assert_eq!(share_json["removed"][0]["field"], "summary");
}

#[tokio::test]
async fn context_set_exit_8_rerun_replays_with_zero_secrets_in_store() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Annual plans").await;
    let mut rev = context_revision(&proxy.server, &space).await;
    let secret_text = "Private secret-marker-xyz";
    let file_path = proxy.server.directory.path().join("secret-path.txt");
    fs::write(&file_path, secret_text).unwrap();
    let file_str = file_path.to_str().unwrap().to_owned();
    clear_cached_spaces(&proxy.server);
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    rev = assert_set_exit_8_replay(
        &proxy.server,
        &space,
        &rev,
        &["--text", secret_text],
        (None, secret_text),
    )
    .await;
    assert_eq!(proxy.server.credentials()["spaces"][0]["space_slug"], space);
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    rev = assert_set_exit_8_replay(
        &proxy.server,
        &space,
        &rev,
        &["--body-file", "-"],
        (Some(secret_text.as_bytes()), secret_text),
    )
    .await;
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    assert_set_exit_8_replay(
        &proxy.server,
        &space,
        &rev,
        &["--body-file", &file_str],
        (None, secret_text),
    )
    .await;
}

#[tokio::test]
async fn context_delete_exit_8_rerun_replays_and_clears_key() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Annual plans").await;
    let rev0 = context_revision(&proxy.server, &space).await;
    let rev1 = set_context(&proxy.server, &space, &rev0, "First delete").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let del1 = [
        "context",
        "delete",
        "--space",
        &space,
        "--revision",
        &rev1,
        "--yes",
        "--json",
    ];
    proxy
        .fault
        .store(FAIL_CONTEXT_WRITE_KEYED, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&del1).await.status.code(), Some(8));
    let preview_again = proxy.server.run(&del1).await;
    assert_success(&preview_again);
    assert!(String::from_utf8_lossy(&preview_again.stderr).contains("\"preview\""));
    let rev2 = context_revision(&proxy.server, &space).await;
    let rev3 = set_context(&proxy.server, &space, &rev2, "Committed delete").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let del2 = [
        "context",
        "delete",
        "--space",
        &space,
        "--revision",
        &rev3,
        "--yes",
    ];
    proxy.fault.store(LOSE_CONTEXT_DELETE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&del2).await.status.code(), Some(8));
    assert_eq!(
        proxy.server.credentials()["private_pending"][0]["subcommand"],
        "delete"
    );
    let replayed = proxy.server.run(&del2).await;
    assert_success(&replayed);
    assert!(replayed.stderr.is_empty());
    assert_eq!(
        replayed.stdout,
        b"Already recorded. Read Personal context again.\n"
    );
    assert!(
        proxy.server.credentials()["private_pending"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
}

#[tokio::test]
async fn context_refuses_other_person_proposal_and_agent_person_only_calls() {
    let server = team().await;
    let space = create(&server, "Annual plans").await;
    let add_args = [
        "member",
        "add",
        SECOND_USERNAME,
        "--space",
        &space,
        "--role",
        "contributor",
    ];
    assert_success(&server.run(&add_args).await);
    let rev0 = context_revision(&server, &space).await;
    let agent_home = save_agent_credentials(&server, "agent-home", &server.agent("Planner").await);
    let prop_id = propose_context(&server, &agent_home, &space, &rev0, "Owner").await;
    assert_other_person_isolated(&server, &space, &prop_id).await;
    assert_agent_person_only_refusals(&server, &agent_home, &space, &rev0, &prop_id).await;
}

#[tokio::test]
async fn context_propose_knowledge_exit_8_rerun_replays_after_edit() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Annual plans").await;
    let rev0 = context_revision(&proxy.server, &space).await;
    let rev1 = set_context(&proxy.server, &space, &rev0, "Alpha\nBeta").await["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let pk = |l, p, s| propose_knowledge_args(&space, &rev1, (l, p, s), &["--yes", "--json"]);
    assert_json_error(
        &proxy.server.run(&pk("9", "notes/bad.md", "Bad")).await,
        2,
        "validation.failed",
    );
    let args = pk("1", "notes/share.md", "Share");
    proxy
        .fault
        .store(FAIL_CONTEXT_WRITE_KEYED, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&args).await.status.code(), Some(8));
    let previewed = proxy.server.run(&args).await;
    assert_success(&previewed);
    assert!(String::from_utf8_lossy(&previewed.stderr).contains("\"preview\""));
    let lost = pk("2", "notes/lost.md", "Lost");
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&lost).await.status.code(), Some(8));
    let pending_key = proxy.server.credentials()["pending"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    set_context(&proxy.server, &space, &rev1, "Alpha\nBeta\nEdited").await;
    proxy.requests.lock().await.clear();
    let replayed = proxy.server.run(&lost).await;
    assert_success(&replayed);
    assert!(replayed.stderr.is_empty());
    assert_eq!(body(&replayed)["requests"][0]["key"], "R-2");
    let reqs = proxy.requests.lock().await;
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0]["status"], 409);
    assert_eq!(reqs[1]["key"], pending_key);
    assert!(
        proxy.server.credentials()["pending"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    let list = proxy
        .server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert_eq!(list_items(&list).len(), 2);
}

#[tokio::test]
async fn agent_cli_renders_session_start_and_space_context_on_record_and_list() {
    let server = Server::start().await;
    server.login().await;
    let open = create(&server, "Open").await;
    seed_knowledge_entries(&server, &open, 26).await;
    let (gated, gated_id) = create_gated_space(&server, "Gated", "Prefer terse replies").await;
    let a1 = admit_agent(&server, "a1", "Planner", &gated_id).await;
    let a2 = admit_agent(&server, "a2", "Scout", &gated_id).await;
    let a3 = admit_agent(&server, "a3", "Pager", &gated_id).await;
    let plain_rec = run_in_home(&server, &a1, &["context", "show", "--space", &gated], None).await;
    assert_success(&plain_rec);
    let rec_out = String::from_utf8_lossy(&plain_rec.stdout);
    let header_at = rec_out.find("Personal context · Gated").unwrap();
    let context_at = rec_out.find("Prefer terse replies").unwrap();
    let delivery_at = rec_out.find("You are working in Gated.").unwrap();
    assert!(header_at < context_at && context_at < delivery_at);
    assert_agent_record_delivery(&server, (&a1, &a3), (&open, &gated)).await;
    assert_agent_list_delivery(&server, (&a2, &a3), (&open, &gated)).await;
    assert_agent_followed_by_delivery(&server, &gated_id, (&open, &gated)).await;
}
