use std::collections::BTreeMap;

use chrono::Utc;
use lorebay_database::{Database, WriteError};
use sea_orm::{ConnectionTrait, DbErr, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Category;
use crate::entity::notification_preference::ActiveModel;
use crate::repository::notification_preference::NotificationPreferenceRows;

/// The account's email choices. A category without an override is on.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationPreferences {
    #[builder(default = Choice::On)]
    pub digest: Choice,
    #[builder(default = Choice::On)]
    pub waiting_on_you: Choice,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Choice {
    Off,
    #[default]
    On,
}

/// Reads the account's choices, using the default for an absent category.
pub async fn notification_preferences(
    connection: &impl ConnectionTrait,
    account_id: Uuid,
) -> Result<NotificationPreferences, DbErr> {
    let stored = NotificationPreferenceRows::new(connection)
        .find_for_account(account_id)
        .await?
        .into_iter()
        .filter_map(|row| Some((row.category, Choice::from_key(&row.choice)?)))
        .collect::<BTreeMap<_, _>>();
    Ok(NotificationPreferences {
        digest: stored
            .get(Category::Digest.key())
            .copied()
            .unwrap_or_default(),
        waiting_on_you: stored
            .get(Category::WaitingOnYou.key())
            .copied()
            .unwrap_or_default(),
    })
}

/// Sets one account-wide choice. A reset to the default removes the override.
pub async fn set_notification_preference(
    database: &Database,
    account_id: Uuid,
    category: Category,
    choice: Choice,
) -> Result<(), WriteError<DbErr>> {
    database
        .write(async |tx| {
            let rows = NotificationPreferenceRows::new(tx);
            match choice {
                Choice::Off => {
                    rows.upsert(ActiveModel {
                        account_id: Set(account_id),
                        category: Set(category.key().into()),
                        choice: Set(OFF.into()),
                        updated_at: Set(Utc::now().fixed_offset()),
                    })
                    .await
                }
                Choice::On => rows.delete(account_id, category.key()).await,
            }
        })
        .await
}

const OFF: &str = "off";

impl Choice {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            OFF => Some(Self::Off),
            "on" => Some(Self::On),
            _ => None,
        }
    }
}
