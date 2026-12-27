use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter;

use chrono::{DateTime, Utc};
use lorebay_database::{Database, WriteError};
use lorebay_types::Surface;
use sea_orm::{ConnectionTrait, DbErr, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::entity::notification_preference::ActiveModel;
use crate::repository::notification_preference::NotificationPreferenceRows;
use crate::{
    Category, Channel, EmailClass, EmailRule, NotificationClass, NotificationType,
    NotifierCapabilities, TypeRegistry, core_types,
};

/// The account's email choices. A category without an override is on.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationPreferences {
    #[builder(default = Choice::On)]
    pub digest: Choice,
    #[builder(default = Choice::On)]
    pub waiting_on_you: Choice,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Off,
    #[default]
    On,
}

/// Names the server's always-sent account emails in declaration order, or returns an empty string.
pub fn always_sent(
    registry: &TypeRegistry,
    capabilities: &NotifierCapabilities,
    released: impl Fn(Surface) -> bool,
) -> String {
    if !capabilities.channels.contains(&Channel::Email) {
        return String::new();
    }

    let core_types = core_types();
    let (core, host): (Vec<_>, Vec<_>) = registry
        .types()
        .filter(|notice| notice.surface.is_none_or(&released))
        .partition(|notice| core_types.iter().any(|core| core.key == notice.key));
    let transactional = capabilities.offers_email(EmailClass::Transactional);
    let relay = transactional
        && core
            .iter()
            .chain(&host)
            .any(|notice| notice.relay_copy.enabled() && notice.address.is_none());

    let phrases_for = |notice: &NotificationType| {
        always_sent_phrases(notice, &capabilities.classes).collect::<Vec<_>>()
    };
    let has_moments =
        |notice: &&NotificationType| notice.moments.values().any(|versions| !versions.is_empty());
    let mut seen = BTreeSet::new();
    let phrases: Vec<_> = core
        .into_iter()
        .filter(has_moments)
        .flat_map(phrases_for)
        .chain(relay.then(|| RELAY_COPY_PHRASE.to_owned()))
        .chain(host.into_iter().filter(has_moments).flat_map(phrases_for))
        .filter(|phrase| {
            let key = match phrase.as_str() {
                "Security" => SECURITY_PHRASE,
                phrase => phrase,
            };
            seen.insert(key.to_owned())
        })
        .collect();
    settings_sentence(&phrases)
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
        .write(async |tx| write_preference(tx, account_id, category, choice, Utc::now()).await)
        .await
}

pub(crate) async fn preferences_for_accounts(
    connection: &impl ConnectionTrait,
    account_ids: &[Uuid],
) -> Result<HashMap<Uuid, NotificationPreferences>, DbErr> {
    let rows = NotificationPreferenceRows::new(connection)
        .find_for_accounts(account_ids)
        .await?;
    let mut preferences = HashMap::<_, NotificationPreferences>::new();
    for row in rows {
        let Some(choice) = Choice::from_key(&row.choice) else {
            continue;
        };
        let account = preferences.entry(row.account_id).or_default();
        match row.category.as_str() {
            key if key == Category::Digest.key() => account.digest = choice,
            key if key == Category::WaitingOnYou.key() => account.waiting_on_you = choice,
            _ => {}
        }
    }
    Ok(preferences)
}

impl NotificationPreferences {
    pub(crate) fn choice(&self, category: Category) -> Choice {
        match category {
            Category::Digest => self.digest,
            Category::WaitingOnYou => self.waiting_on_you,
        }
    }
}

pub(crate) async fn write_preference(
    connection: &impl ConnectionTrait,
    account_id: Uuid,
    category: Category,
    choice: Choice,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let rows = NotificationPreferenceRows::new(connection);
    match choice {
        Choice::Off => {
            rows.upsert(ActiveModel {
                account_id: Set(account_id),
                category: Set(category.key().into()),
                choice: Set(OFF.into()),
                updated_at: Set(now.fixed_offset()),
            })
            .await
        }
        Choice::On => rows.delete(account_id, category.key()).await,
    }
}

const OFF: &str = "off";
const RELAY_COPY_PHRASE: &str = "copies of decisions recorded in your name";
const SECURITY_PHRASE: &str = "security";

impl Choice {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            OFF => Some(Self::Off),
            "on" => Some(Self::On),
            _ => None,
        }
    }
}

fn always_sent_phrases<'a>(
    notice: &'a NotificationType,
    classes: &'a [EmailClass],
) -> impl Iterator<Item = String> + 'a {
    iter::once((notice.class, &notice.email))
        .chain(
            notice
                .extra_policies
                .iter()
                .map(|policy| (policy.class, &policy.email)),
        )
        .filter_map(move |(class, email)| always_sent_phrase(class, email, classes))
}

fn always_sent_phrase(
    class: NotificationClass,
    email: &EmailRule,
    classes: &[EmailClass],
) -> Option<String> {
    match (class, email) {
        (NotificationClass::Security, EmailRule::Always { .. })
            if classes.contains(&EmailClass::Security) =>
        {
            Some(SECURITY_PHRASE.into())
        }
        (NotificationClass::Transactional, EmailRule::Always { listed, .. })
            if classes.contains(&EmailClass::Transactional) =>
        {
            let words = listed.as_ref()?.english();
            (!words.trim().is_empty()).then(|| words.trim().to_owned())
        }
        _ => None,
    }
}

fn settings_sentence(phrases: &[String]) -> String {
    let words = match phrases {
        [] => return String::new(),
        [only] => only.clone(),
        [first, last] => format!("{first} and {last}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    };
    let mut letters = words.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    format!("{}{}.", first.to_uppercase(), letters.as_str())
}
