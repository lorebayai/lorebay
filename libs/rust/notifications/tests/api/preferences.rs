use anyhow::Result;
use lorebay_notifications::{
    Category, Choice, NotificationPreferences, notification_preferences,
    set_notification_preference,
};
use uuid::Uuid;

use super::helpers::with_database;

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
