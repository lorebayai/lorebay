use std::net::SocketAddr;

use chrono::TimeDelta;
use lorebay_notifications::DIGEST_TYPE_KEY;

use super::*;

#[tokio::test]
async fn digest_shows_health_when_goal_has_no_update() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = export_config(&fixture, &stub)?;
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    cfg.notifier.activity_from = Some("activity@act.example.com".into());
    cfg.notifier.activity_key = Some(Secret::from("act-key".to_owned()));
    cfg.notifications.unsubscribe_keys.insert(
        1,
        Secret::from("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned()),
    );
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let alice = browser_session(internal, "alice").await;
    let caller = session_caller(&auth, &alice, "team").await?;
    let account = caller.account_id.as_ref().context("account")?.parse()?;
    AccountInbound::new(auth.clone())
        .change_account_email(account, "alice@example.com", Utc::now())
        .await?;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Annual plans"}),
        201,
    )
    .await;
    let goals = format!("{spaces}/annual-plans/goals");
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    json_call(internal, ("POST", &goals), &alice, goal, 201).await;
    let finding = format!("{goals}/G-1/checks/C-1/findings");
    let fail = json!({"verdict":"fail","note":"Blocked","wording_version":1});
    json_call(internal, ("POST", &finding), &alice, fail, 201).await;
    let finished = json!({"title":"Finished plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    json_call(internal, ("POST", &goals), &alice, finished, 201).await;
    let drop = format!("{goals}/G-2/drop");
    drop_goal_confirmed(internal, &drop, &alice).await;
    seed_due_digest(&auth.database, account, &caller).await?;
    let mails = stub.wait_for_messages(1, Duration::from_secs(60)).await?;
    let mail = mails.first().context("Alice's goal digest")?;
    for part in [&mail.text, &mail.html] {
        let text = part.as_deref().context("digest body")?;
        assert!(text.contains("No goal update yet"), "{text}");
        assert!(
            text.contains("The rules say this goal is Off track."),
            "{text}"
        );
        assert!(text.contains("Finished plan"), "{text}");
        assert!(!text.contains("The rules say this goal is New."), "{text}");
        assert!(!text.contains("/goals/"), "{text}");
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn drop_goal_confirmed(internal: SocketAddr, drop: &str, alice: &str) {
    let preview = json_call(
        internal,
        ("POST", drop),
        alice,
        json!({"reason":"No longer needed","confirm":false}),
        422,
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap();
    let reason = json!({"reason":"No longer needed","confirm":true,"confirmation":confirmation});
    json_call(internal, ("POST", drop), alice, reason, 200).await;
}

async fn seed_due_digest(database: &Database, account: Uuid, caller: &Caller) -> Result<()> {
    let tenant: Uuid = caller.tenant_id.parse()?;
    let person: Uuid = caller.person_id().parse()?;
    let now = Utc::now().fixed_offset();
    let floor = now - TimeDelta::days(1);
    let expires = now + TimeDelta::days(1);
    // An already-due slot fixes the window without waiting for the civil-day scheduler.
    database
        .write(async |tx| {
            db_insert! {tx, "notification_delivery";
                "id" => Uuid::now_v7(),
                "source_key" => format!("digest:{account}:{tenant}:daily:health"),
                "slot_at" => now, "purpose" => "digest", "recipient_kind" => "account",
                "recipient_id" => account, "tenant_id" => tenant, "person_id" => person,
                "type_key" => DIGEST_TYPE_KEY, "digest_period_started_at" => floor,
                "digest_window_started_at" => floor, "fields" => json!({}),
                "class" => "activity", "lane" => 1_i16, "due_at" => now,
                "expires_at" => expires, "state" => "pending", "attempts" => 0_i32,
                "next_attempt_at" => now, "kept_until" => expires,
                "created_at" => now, "updated_at" => now
            };
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}
