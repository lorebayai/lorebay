use std::time::Duration;

use chrono::{DateTime, FixedOffset};
use lorebay_core::{AccountCall, Hint, Scope, WriteOperation};
use lorebay_database::begin_read;
use lorebay_http::{Claim, KeyedWrite, RecordedOutcome, claim_write};
use lorebay_types::unix_millis;
use sea_orm::{ActiveEnum as _, DatabaseTransaction, NotSet, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::account_deletion::refuse_inactive_account;
use super::profile::ProfileError;
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::account::ActiveModel as AccountUpdate;
use crate::entity::appearance::{ActiveModel, Model};
use crate::repository::account::AccountRepository;
use crate::repository::appearance::AppearanceRepository;
pub(crate) use crate::repository::appearance::{Motion, TextSize, Theme};

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceValues {
    pub theme: Theme,
    pub motion: Motion,
    pub text: TextSize,
    pub underline_links: bool,
    pub single_key_shortcuts: bool,
    pub time_zone_offered: Option<String>,
}

impl Default for AppearanceValues {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            motion: Motion::default(),
            text: TextSize::default(),
            underline_links: false,
            single_key_shortcuts: true,
            time_zone_offered: None,
        }
    }
}

impl AppearanceValues {
    fn from_model(model: &Model) -> Result<Self, ProfileError> {
        let theme = Theme::try_from_value(&model.theme)
            .map_err(|error| anyhow::anyhow!("invalid stored theme: {error}"))?;
        let motion = Motion::try_from_value(&model.motion)
            .map_err(|error| anyhow::anyhow!("invalid stored motion: {error}"))?;
        let text = TextSize::try_from_value(&model.text)
            .map_err(|error| anyhow::anyhow!("invalid stored text size: {error}"))?;
        Ok(Self {
            theme,
            motion,
            text,
            underline_links: model.underline_links,
            single_key_shortcuts: model.single_key_shortcuts,
            time_zone_offered: model.time_zone_offered.clone(),
        })
    }

    fn apply(&self, change: &AppearanceChange) -> Self {
        let time_zone_offered = match &change.time_zone_offered {
            None => self.time_zone_offered.clone(),
            Some(zone) => zone.clone(),
        };
        Self {
            theme: change.theme.unwrap_or(self.theme),
            motion: change.motion.unwrap_or(self.motion),
            text: change.text.unwrap_or(self.text),
            underline_links: change.underline_links.unwrap_or(self.underline_links),
            single_key_shortcuts: change
                .single_key_shortcuts
                .unwrap_or(self.single_key_shortcuts),
            time_zone_offered,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceSnapshot {
    pub values: AppearanceValues,
    pub language: Option<String>,
    pub revision: i64,
}

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub theme: Option<Theme>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub motion: Option<Motion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub text: Option<TextSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub underline_links: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub single_key_shortcuts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub time_zone_offered: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub language: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub language_detected: Option<String>,
}

/// Reads the account's appearance and display revision from one snapshot without writing defaults.
pub(crate) async fn read_appearance(
    state: &AuthState,
    account_id: Uuid,
) -> Result<AppearanceSnapshot, ProfileError> {
    let transaction = begin_read(state.database.connection()).await?;
    let account = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_inactive_account(&transaction, account.id).await?;
    let row = AppearanceRepository::builder()
        .connection(&transaction)
        .build()
        .by_account(account.id)
        .await?;
    transaction.commit().await?;
    let values = row
        .as_ref()
        .map(AppearanceValues::from_model)
        .transpose()?
        .unwrap_or_default();
    Ok(AppearanceSnapshot::builder()
        .values(values)
        .language(account.language)
        .revision(account.display_revision)
        .build())
}

pub(crate) async fn change_appearance_keyed(
    state: &AuthState,
    account_id: Uuid,
    change: AppearanceChange,
    keyed: Option<&KeyedWrite>,
    call: AccountCall,
) -> Result<(), ProfileError> {
    let transaction = state.database.begin_write().await?;
    let claim = match keyed {
        Some(keyed) => Some(claim_write(&transaction, keyed).await),
        None => None,
    };
    if matches!(claim, Some(Ok(Claim::Recorded(_)))) {
        transaction.rollback().await.map_err(anyhow::Error::from)?;
        read_appearance(state, account_id).await?;
        return Ok(());
    }
    let result = async {
        let run = match claim.transpose()? {
            Some(Claim::Fresh(run)) => Some(run),
            _ => None,
        };
        let prepared =
            write_appearance_change(state, &transaction, account_id, &change, &call).await?;
        if let Some(run) = run {
            run.record(
                &transaction,
                &RecordedOutcome {
                    status: 200_u16,
                    result_ids: vec![account_id],
                    erasure_entry_id: None,
                },
            )
            .await?;
        }
        Ok::<_, ProfileError>(prepared)
    }
    .await;
    let changed = finish_write(&state.library, transaction, result, "appearance change").await?;
    if changed {
        drain_display_hints(&state).await;
    }
    Ok(())
}

pub(crate) async fn drain_display_hints(state: &AuthState) {
    if let Some(bus) = state.library.live_bus()
        && let Err(error) = bus.drain(&state.database, Duration::ZERO).await
    {
        tracing::warn!(%error, "appearance hint drain failed");
    }
}

async fn write_appearance_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    change: &AppearanceChange,
    call: &AccountCall,
) -> Result<PreparedWrite<bool>, ProfileError> {
    state
        .library
        .allow_account_call(transaction, call)
        .await??;
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_inactive_account(transaction, account.id).await?;
    state
        .library
        .allow_account_write(transaction, account_id, WriteOperation::ChangeAppearance)
        .await??;
    let appearances = AppearanceRepository::builder()
        .connection(transaction)
        .build();
    let existing = appearances.by_account(account_id).await?;
    let current = existing
        .as_ref()
        .map(AppearanceValues::from_model)
        .transpose()?
        .unwrap_or_default();
    let next = current.apply(change);
    let appearance_changed = next != current;
    let language = change
        .language
        .as_ref()
        .filter(|value| **value != account.language);
    let detected = change
        .language_detected
        .as_ref()
        .filter(|value| Some(*value) != account.language_detected.as_ref());
    if !appearance_changed && language.is_none() && detected.is_none() {
        return Ok(PreparedWrite::empty(false));
    }
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    if appearance_changed {
        let created_at = existing.map_or(now, |row| row.created_at);
        save_appearance(transaction, account_id, &next, (created_at, now)).await?;
    }
    if language.is_some() || detected.is_some() {
        save_language(&accounts, account_id, language, detected, now).await?;
    }
    let display_changed = appearance_changed || language.is_some();
    if display_changed {
        publish_display_change(state, transaction, account_id).await?;
    }
    let record = account_scoped_record(
        WriteOperation::ChangeAppearance,
        account_id,
        "account",
        account_id,
    );
    Ok(PreparedWrite::records(display_changed, vec![record]))
}

pub(crate) async fn save_language(
    accounts: &AccountRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
    language: Option<&Option<String>>,
    detected: Option<&String>,
    now: DateTime<FixedOffset>,
) -> Result<(), ProfileError> {
    accounts
        .update(AccountUpdate {
            id: Set(account_id),
            language: language.cloned().map_or(NotSet, Set),
            language_detected: detected.cloned().map(Some).map_or(NotSet, Set),
            updated_at: Set(now),
            ..Default::default()
        })
        .await?;
    Ok(())
}

async fn save_appearance(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    next: &AppearanceValues,
    (created_at, now): (DateTime<FixedOffset>, DateTime<FixedOffset>),
) -> Result<(), ProfileError> {
    AppearanceRepository::builder()
        .connection(transaction)
        .build()
        .upsert(ActiveModel {
            account_id: Set(account_id),
            theme: Set(next.theme.to_value()),
            motion: Set(next.motion.to_value()),
            text: Set(next.text.to_value()),
            underline_links: Set(next.underline_links),
            single_key_shortcuts: Set(next.single_key_shortcuts),
            time_zone_offered: Set(next.time_zone_offered.clone()),
            created_at: Set(created_at),
            updated_at: Set(now),
        })
        .await?;
    Ok(())
}

pub(crate) async fn publish_display_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<(), ProfileError> {
    let revision = AccountRepository::builder()
        .connection(transaction)
        .build()
        .raise_display_revision(account_id)
        .await?;
    if let Some(bus) = state.library.live_bus() {
        let hint = Hint {
            scope: Scope::Account { account_id },
            kinds: ["display".into()].into(),
        }
        .with_display_revision(revision);
        bus.publish(transaction, &[hint]).await?;
    }
    Ok(())
}
