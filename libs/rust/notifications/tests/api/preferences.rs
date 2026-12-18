use anyhow::Result;
use axum::http::StatusCode;
use lorebay_core::{WriteOperation, WriteScope};
use lorebay_notifications::{
    Category, Choice, NotificationPreferences, notification_preferences,
    set_notification_preference,
};
use serde_json::json;
use uuid::Uuid;

use super::helpers::{InboxHarness, with_database};

#[tokio::test]
async fn notification_preferences_keep_independent_account_choices() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let account = Uuid::now_v7();
        let other = Uuid::now_v7();
        let defaults = NotificationPreferences {
            digest: Choice::On,
            waiting_on_you: Choice::On,
        };
        assert_eq!(
            notification_preferences(connection, account).await?,
            defaults,
            "an account without overrides receives both categories"
        );

        for category in [
            Category::Digest,
            Category::WaitingOnYou,
            Category::WaitingOnYou,
        ] {
            set_notification_preference(database, account, category, Choice::Off).await?;
        }
        assert_eq!(
            notification_preferences(connection, account).await?,
            NotificationPreferences {
                digest: Choice::Off,
                waiting_on_you: Choice::Off,
            },
            "choices survive separate writes and an identical retry"
        );
        assert_eq!(
            notification_preferences(connection, other).await?,
            defaults,
            "another account keeps its default choices"
        );

        set_notification_preference(database, account, Category::WaitingOnYou, Choice::On).await?;
        assert_eq!(
            notification_preferences(connection, account).await?,
            NotificationPreferences {
                digest: Choice::Off,
                waiting_on_you: Choice::On,
            },
            "a reset applies only to its category"
        );
        set_notification_preference(database, account, Category::Digest, Choice::On).await?;
        assert_eq!(
            notification_preferences(connection, account).await?,
            defaults,
            "resetting both categories restores the defaults"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn settings_change_records_account_write_only_when_effective_values_change() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let (status, _) = harness
            .patch_settings("password:alice", json!({"waiting_on_you": "off"}))
            .await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            harness.writes().last(),
            Some(&vec![(
                WriteOperation::ChangeNotificationSettings,
                WriteScope::Account(harness.account.to_string()),
            )])
        );
        let (status, _) = harness
            .patch_settings(
                "password:alice",
                json!({
                    "waiting_on_you": "off",
                    "digest": {"frequency": "daily", "hour": "08:00", "skip_quiet_days": "on"}
                }),
            )
            .await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(harness.writes().last(), Some(&vec![]));
        Ok(())
    })
    .await
}
