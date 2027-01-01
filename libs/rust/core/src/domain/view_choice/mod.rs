use lorebay_messages::{Message, message};
use lorebay_storage::{Scope as ErasureScope, ScopeKind};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::display_caller::{guard_display_scopes, hint_display_account, lock_display_caller};
use super::id::primary_key;
use super::previews::browser_only_refusal;
use super::space_access::{check_active_person, check_caller_namespace};
use super::stored::{require_stored_id, stored_time};
use crate::entity::space_view_choice as view_choice;
use crate::{
    ActorChannel, CallTarget, Caller, CallerError, LIVE_VIEW_SURFACE, LibraryState,
    SpaceAccessError, TenantError, Write, WriteOperation, messages,
};

pub use purge::view_choice_purge_functions;

mod purge;

pub const LIVE_VIEW_KEY: &str = "live_view";

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiveViewMode {
    Canvas,
    #[default]
    Outline,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TwinOrder {
    #[default]
    Newest,
    Oldest,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiveViewZoom {
    #[default]
    Chapters,
    Detail,
    Overview,
}

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema, TypedBuilder,
)]
#[builder(field_defaults(setter(into)))]
pub struct LiveViewChoice {
    #[serde(default)]
    pub view: LiveViewMode,
    #[serde(default)]
    pub twin_order: TwinOrder,
    #[serde(default)]
    pub zoom: LiveViewZoom,
}

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, ToSchema, TypedBuilder,
)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct LiveViewChange {
    pub view: Option<LiveViewMode>,
    pub twin_order: Option<TwinOrder>,
    pub zoom: Option<LiveViewZoom>,
}

impl LiveViewChange {
    fn merge(self, current: LiveViewChoice) -> LiveViewChoice {
        LiveViewChoice {
            view: self.view.unwrap_or(current.view),
            twin_order: self.twin_order.unwrap_or(current.twin_order),
            zoom: self.zoom.unwrap_or(current.zoom),
        }
    }
}

#[derive(Debug, Error)]
pub enum ViewChoiceError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("{}", .0.english())]
    BrowserOnly(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", self.message().english())]
    Unsupported,
}

impl ViewChoiceError {
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::BrowserOnly(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::NotFound => message!(messages, "core-not-found-generic"),
            Self::Tenant(error) => error.message(),
            Self::Unsupported => message!(messages, "core-server-feature-unsupported-live-view"),
        }
    }
}

/// View choices are Display state, so only a person's web session reads or writes them.
pub fn require_view(state: &LibraryState, caller: &Caller) -> Result<(), ViewChoiceError> {
    if !state.settings().released.contains(LIVE_VIEW_SURFACE) {
        return Err(ViewChoiceError::Unsupported);
    }
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(ViewChoiceError::BrowserOnly(browser_only_refusal(state)));
    }
    Ok(())
}

/// Reads the web session's live view choices in the namespace, defaulting missing keys.
pub async fn get_view_choice(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<LiveViewChoice, ViewChoiceError> {
    require_view(state, caller)?;
    state
        .run_read(
            caller,
            "get_view_choice",
            CallTarget::None,
            async |handle| {
                check_active_person(handle, caller)
                    .await
                    .map_err(ViewChoiceError::from)?;
                let tx = handle.transaction();
                check_caller_namespace(tx, caller, namespace).await?;
                read_choice(tx, caller).await
            },
        )
        .await
}

/// Merges and saves the web session's live view choices, raising its display revision on change.
pub async fn change_view_choice(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    change: LiveViewChange,
) -> Result<LiveViewChoice, ViewChoiceError> {
    require_view(write.state(), caller)?;
    write
        .begin_operation(caller, WriteOperation::ChangeViewChoice, CallTarget::None)
        .await??;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let account = require_stored_id(
        caller
            .account_id
            .as_deref()
            .ok_or(CallerError::AccountDeleted)?,
    )?;
    let now = stored_time(write.now_millis()?)?;
    let (state, tx) = (write.state(), write.transaction());
    if !lock_display_caller::<ViewChoiceError>(state, tx, caller, account).await? {
        return Err(ViewChoiceError::NotFound);
    }
    check_caller_namespace(tx, caller, namespace).await?;
    let current = read_choice(tx, caller).await?;
    let next = change.merge(current);
    if next == current {
        write.finish_without_record();
        return Ok(current);
    }
    let choice = serde_json::to_value(next).map_err(anyhow::Error::from)?;
    upsert_choice(tx, (tenant, person, account), choice, now).await?;
    let scopes = [
        ErasureScope {
            kind: ScopeKind::Account,
            id: account,
        },
        ErasureScope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
    ];
    if !guard_display_scopes::<ViewChoiceError>(tx, &scopes).await? {
        return Err(ViewChoiceError::NotFound);
    }
    hint_display_account(write, account, &["display"]).await?;
    write.finish_without_record();
    Ok(next)
}

async fn upsert_choice(
    tx: &DatabaseTransaction,
    (tenant, person, account): (Uuid, Uuid, Uuid),
    choice: serde_json::Value,
    now: DateTimeWithTimeZone,
) -> Result<(), DbErr> {
    view_choice::Entity::insert(view_choice::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(tenant),
        person_id: Set(person),
        account_id: Set(account),
        view: Set(LIVE_VIEW_KEY.to_owned()),
        choice: Set(choice),
        updated_at: Set(now),
    })
    .on_conflict(
        OnConflict::columns([
            view_choice::Column::TenantId,
            view_choice::Column::PersonId,
            view_choice::Column::View,
        ])
        .update_columns([view_choice::Column::Choice, view_choice::Column::UpdatedAt])
        .to_owned(),
    )
    .exec_without_returning(tx)
    .await?;
    Ok(())
}

async fn read_choice(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<LiveViewChoice, ViewChoiceError> {
    let row = view_choice::Entity::find()
        .filter(view_choice::Column::TenantId.eq(require_stored_id(&caller.tenant_id)?))
        .filter(view_choice::Column::PersonId.eq(require_stored_id(caller.person_id())?))
        .filter(view_choice::Column::View.eq(LIVE_VIEW_KEY))
        .one(tx)
        .await?;
    match row {
        Some(row) => Ok(serde_json::from_value(row.choice).unwrap_or_default()),
        None => Ok(LiveViewChoice::default()),
    }
}
