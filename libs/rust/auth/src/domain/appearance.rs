use std::time::Duration;

use chrono::{DateTime, FixedOffset};
use lorebay_core::{AccountCall, Hint, Scope, WriteOperation};
use lorebay_database::begin_read;
use lorebay_http::{Claim, KeyedWrite, RecordedOutcome, claim_write};
use lorebay_types::unix_millis;
use sea_orm::{ActiveEnum as _, DatabaseTransaction, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::account_deletion::refuse_inactive_account;
use super::profile::{ProfileError, validate_time_zone};
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::appearance::{ActiveModel, Model};
use crate::repository::account::AccountRepository;
use crate::repository::appearance::{AppearanceRepository, MotionRow, TextSizeRow, ThemeRow};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Theme {
    Dark,
    #[default]
    Device,
    Light,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Motion {
    #[default]
    Device,
    Less,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TextSize {
    Larger,
    #[default]
    Standard,
}

impl From<Theme> for ThemeRow {
    fn from(value: Theme) -> Self {
        match value {
            Theme::Dark => Self::Dark,
            Theme::Device => Self::Device,
            Theme::Light => Self::Light,
        }
    }
}

impl From<ThemeRow> for Theme {
    fn from(value: ThemeRow) -> Self {
        match value {
            ThemeRow::Dark => Self::Dark,
            ThemeRow::Device => Self::Device,
            ThemeRow::Light => Self::Light,
        }
    }
}

impl From<Motion> for MotionRow {
    fn from(value: Motion) -> Self {
        match value {
            Motion::Device => Self::Device,
            Motion::Less => Self::Less,
        }
    }
}

impl From<MotionRow> for Motion {
    fn from(value: MotionRow) -> Self {
        match value {
            MotionRow::Device => Self::Device,
            MotionRow::Less => Self::Less,
        }
    }
}

impl From<TextSize> for TextSizeRow {
    fn from(value: TextSize) -> Self {
        match value {
            TextSize::Larger => Self::Larger,
            TextSize::Standard => Self::Standard,
        }
    }
}

impl From<TextSizeRow> for TextSize {
    fn from(value: TextSizeRow) -> Self {
        match value {
            TextSizeRow::Larger => Self::Larger,
            TextSizeRow::Standard => Self::Standard,
        }
    }
}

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
        let theme = ThemeRow::try_from_value(&model.theme)
            .map(Theme::from)
            .map_err(|error| anyhow::anyhow!("invalid stored theme: {error}"))?;
        let motion = MotionRow::try_from_value(&model.motion)
            .map(Motion::from)
            .map_err(|error| anyhow::anyhow!("invalid stored motion: {error}"))?;
        let text = TextSizeRow::try_from_value(&model.text)
            .map(TextSize::from)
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

    fn apply(&self, change: &AppearanceChange) -> Result<Self, ProfileError> {
        let time_zone_offered = match &change.time_zone_offered {
            None => self.time_zone_offered.clone(),
            Some(None) => None,
            Some(Some(raw)) => Some(validate_time_zone(raw)?),
        };
        Ok(Self {
            theme: change.theme.unwrap_or(self.theme),
            motion: change.motion.unwrap_or(self.motion),
            text: change.text.unwrap_or(self.text),
            underline_links: change.underline_links.unwrap_or(self.underline_links),
            single_key_shortcuts: change
                .single_key_shortcuts
                .unwrap_or(self.single_key_shortcuts),
            time_zone_offered,
        })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceSnapshot {
    pub values: AppearanceValues,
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
    if changed
        && let Some(bus) = state.library.live_bus()
        && let Err(error) = bus.drain(&state.database, Duration::ZERO).await
    {
        tracing::warn!(%error, "appearance hint drain failed");
    }
    Ok(())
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
    let next = current.apply(change)?;
    if next == current {
        return Ok(PreparedWrite::empty(false));
    }
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    let created_at = existing.map_or(now, |row| row.created_at);
    save_appearance(state, transaction, account_id, &next, (created_at, now)).await?;
    let record = account_scoped_record(
        WriteOperation::ChangeAppearance,
        account_id,
        "account",
        account_id,
    );
    Ok(PreparedWrite::records(true, vec![record]))
}

async fn save_appearance(
    state: &AuthState,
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
            theme: Set(ThemeRow::from(next.theme).to_value()),
            motion: Set(MotionRow::from(next.motion).to_value()),
            text: Set(TextSizeRow::from(next.text).to_value()),
            underline_links: Set(next.underline_links),
            single_key_shortcuts: Set(next.single_key_shortcuts),
            time_zone_offered: Set(next.time_zone_offered.clone()),
            created_at: Set(created_at),
            updated_at: Set(now),
        })
        .await?;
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
