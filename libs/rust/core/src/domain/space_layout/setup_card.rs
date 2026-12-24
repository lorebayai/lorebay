use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones, guard_tombstones,
};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::read::person_ref;
use super::write::{hint_space, lead_space};
use super::{SpaceLayout, SpaceLayoutError, require_space_layouts, require_suggestions};
use crate::domain::comments::PersonRef;
use crate::domain::display_caller::lock_display_caller;
use crate::domain::id::primary_key;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_caller_namespace, check_space,
};
use crate::domain::space_state::space_hold_at;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space, space_setup_card_dismiss as dismissal, space_setup_card_hide as hide};
use crate::repository::MemberRepository;
use crate::{
    CallTarget, Caller, CallerError, Hint, OperationAccess, Scope, SpaceAccessError, SpaceEntry,
    SpaceRole, Write, WriteOperation, open_space,
};

/// A Hide for the reader, or with `for_everyone` a Dismiss for all of the space.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct SetupCardChange {
    #[builder(default = false)]
    pub for_everyone: bool,
    /// `false` takes it back.
    #[builder(default = true)]
    pub hidden: bool,
}

impl Default for SetupCardChange {
    fn default() -> Self {
        Self {
            for_everyone: false,
            hidden: true,
        }
    }
}

/// The reader's card as a change leaves it; null where they have none.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupCardAnswer {
    #[schema(required = true)]
    pub setup_card: Option<SetupCard>,
}

impl From<SpaceLayout> for SetupCardAnswer {
    fn from(layout: SpaceLayout) -> Self {
        Self {
            setup_card: layout.setup_card,
        }
    }
}

/// A space's Get started card as one reader has it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupCard {
    /// The reader hid it on this space.
    pub hidden: bool,
    /// Who removed it from everyone's Overview.
    #[schema(required = true)]
    pub dismissed: Option<SetupCardDismissal>,
    /// The reader's own agent, one here before one elsewhere; not read once the card is hidden or dismissed.
    #[schema(required = true)]
    pub agent: Option<SetupAgent>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupCardDismissal {
    pub by: PersonRef,
    #[schema(value_type = String, format = "date-time")]
    pub at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupAgent {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub name: String,
    /// It has joined this space.
    pub here: bool,
}

/// Hides Get started for the reader or dismisses it for everyone, or takes either back.
pub async fn hide_setup_card(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    change: SetupCardChange,
) -> Result<SetupCardAnswer, SpaceLayoutError> {
    let setup_card = if change.for_everyone {
        dismiss(write, caller, at, change.hidden).await?
    } else {
        hide_own(write, caller, at, change.hidden).await?
    };
    write.finish_without_record();
    Ok(SetupCardAnswer { setup_card })
}

async fn dismiss(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    dismissed: bool,
) -> Result<Option<SetupCard>, SpaceLayoutError> {
    require_space_layouts(write.state(), caller)?;
    require_suggestions(write.state())?;
    let space = lead_space(write, caller, at, WriteOperation::HideSetupCard).await?;
    let tx = write.transaction();
    let scopes = [
        scope(ScopeKind::Tenant, space.tenant_id),
        scope(ScopeKind::Space, space.id),
    ];
    guard(tx, &scopes).await?;
    let changed = if dismissed {
        let row = dismissal::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(space.tenant_id),
            space_id: Set(space.id),
            dismissed_by: Set(require_stored_id(caller.person_id())?),
            dismissed_at: Set(stored_time(write.now_millis()?)?),
        };
        let taken = OnConflict::columns([dismissal::Column::TenantId, dismissal::Column::SpaceId])
            .do_nothing()
            .to_owned();
        dismissal::Entity::insert(row)
            .on_conflict(taken)
            .exec_without_returning(tx)
            .await?
    } else {
        dismissal::Entity::delete_many()
            .filter(dismissal::Column::TenantId.eq(space.tenant_id))
            .filter(dismissal::Column::SpaceId.eq(space.id))
            .exec(tx)
            .await?
            .rows_affected
    };
    if changed > 0 {
        hint_space(write, &space).await?;
    }
    Ok(Some(read(write.transaction(), caller, &space).await?))
}

/// The reader's own row, which only the account's pages hear about.
async fn hide_own(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    hidden: bool,
) -> Result<Option<SetupCard>, SpaceLayoutError> {
    let (account, found) = reader(write, caller, at).await?;
    // A Viewer has no card, and a promotion must not find one hidden.
    if found.role == SpaceRole::Viewer {
        return Ok(None);
    }
    let space = found.space;
    let tx = write.transaction();
    let scopes = [
        scope(ScopeKind::Account, account),
        scope(ScopeKind::Tenant, space.tenant_id),
        scope(ScopeKind::Space, space.id),
    ];
    guard(tx, &scopes).await?;
    let person = require_stored_id(caller.person_id())?;
    let changed = if hidden {
        let row = hide::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(space.tenant_id),
            space_id: Set(space.id),
            person_id: Set(person),
            account_id: Set(account),
            hidden_at: Set(stored_time(write.now_millis()?)?),
        };
        let taken = OnConflict::columns([
            hide::Column::TenantId,
            hide::Column::PersonId,
            hide::Column::SpaceId,
        ])
        .do_nothing()
        .to_owned();
        hide::Entity::insert(row)
            .on_conflict(taken)
            .exec_without_returning(tx)
            .await?
    } else {
        hide::Entity::delete_many()
            .filter(hide::Column::TenantId.eq(space.tenant_id))
            .filter(hide::Column::PersonId.eq(person))
            .filter(hide::Column::SpaceId.eq(space.id))
            .exec(tx)
            .await?
            .rows_affected
    };
    if changed > 0 {
        hint_account(write, account).await?;
    }
    Ok(Some(read(write.transaction(), caller, &space).await?))
}

/// Takes a Display state write's locks in order, and returns the reader's account and space.
async fn reader(
    write: &mut Write<'_>,
    caller: &Caller,
    (namespace, space): (&str, &str),
) -> Result<(Uuid, AuthorizedSpace), SpaceLayoutError> {
    require_space_layouts(write.state(), caller)?;
    let operation = WriteOperation::HideSetupCard;
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    let account = require_stored_id(
        caller
            .account_id
            .as_deref()
            .ok_or(CallerError::AccountDeleted)?,
    )?;
    let (state, tx) = (write.state(), write.transaction());
    if !lock_display_caller::<SpaceAccessError>(state, tx, caller, account).await? {
        return Err(SpaceAccessError::NotFound.into());
    }
    check_caller_namespace(tx, caller, namespace)
        .await
        .map_err(SpaceAccessError::from)?;
    let access = OperationAccess::Read(write.handle());
    let found = check_space(access, caller, space, READ_ROLES).await?;
    let space_row = open_space(write, found.space.id, SpaceEntry::Target(found.role)).await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space_row.id.to_string())
        .await?;
    // A role that changed while this waited for the members' rows counts.
    let access = OperationAccess::Read(write.handle());
    let current = check_space(access, caller, space, READ_ROLES).await?;
    write.check_planned_space(current.space.id)?;
    Ok((account, current))
}

/// Raises the reader's display revision and hints their other devices.
async fn hint_account(write: &Write<'_>, account: Uuid) -> Result<(), SpaceLayoutError> {
    let (state, tx) = (write.state(), write.transaction());
    let revision = state
        .display_accounts()
        .raise_display_revision_in_transaction(tx, account)
        .await?;
    if let Some(bus) = &state.live_bus {
        let hint = Hint {
            scope: Scope::Account {
                account_id: account,
            },
            kinds: ["display".into()].into(),
        }
        .with_display_revision(revision);
        bus.publish(tx, &[hint]).await?;
    }
    Ok(())
}

/// Holds off erasures of what the row names until the write commits.
async fn guard(tx: &DatabaseTransaction, scopes: &[ErasureScope]) -> Result<(), SpaceLayoutError> {
    guard_tombstones(tx, scopes.iter().copied())
        .await
        .map_err(anyhow::Error::from)?;
    let erased: Vec<_> = covering_tombstones(tx, scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .collect();
    if erased
        .iter()
        .any(|row| row.scope.kind == ScopeKind::Account)
    {
        return Err(CallerError::AccountDeleted.into());
    }
    if !erased.is_empty() {
        return Err(SpaceAccessError::NotFound.into());
    }
    Ok(())
}

fn scope(kind: ScopeKind, id: Uuid) -> ErasureScope {
    ErasureScope { kind, id }
}

/// The space, unless the reader has no card there: a Viewer, or an archived or held space.
pub(super) async fn offered<'a>(
    tx: &DatabaseTransaction,
    found: &'a AuthorizedSpace,
) -> Result<Option<&'a space::Model>, SpaceLayoutError> {
    let none = found.role == SpaceRole::Viewer
        || found.space.state == "archived"
        || space_hold_at(tx, &found.space).await?.is_some();
    Ok((!none).then_some(&found.space))
}

/// The reader's card on a space that offers them one.
pub(super) async fn read(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
) -> Result<SetupCard, SpaceLayoutError> {
    let person = require_stored_id(caller.person_id())?;
    let hidden = hide::Entity::find()
        .filter(hide::Column::TenantId.eq(space.tenant_id))
        .filter(hide::Column::PersonId.eq(person))
        .filter(hide::Column::SpaceId.eq(space.id))
        .one(tx)
        .await?
        .is_some();
    let dismissed = dismissed(tx, caller, space).await?;
    let agent = if hidden || dismissed.is_some() {
        None
    } else {
        agent(tx, space, person).await?
    };
    Ok(SetupCard {
        hidden,
        dismissed,
        agent,
    })
}

async fn dismissed(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
) -> Result<Option<SetupCardDismissal>, SpaceLayoutError> {
    let Some(row) = dismissal::Entity::find()
        .filter(dismissal::Column::TenantId.eq(space.tenant_id))
        .filter(dismissal::Column::SpaceId.eq(space.id))
        .one(tx)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(SetupCardDismissal {
        by: person_ref(tx, caller, row.dismissed_by).await?,
        at: ApiTime(row.dismissed_at.with_timezone(&Utc)),
    }))
}

async fn agent(
    tx: &DatabaseTransaction,
    space: &space::Model,
    person: Uuid,
) -> Result<Option<SetupAgent>, SpaceLayoutError> {
    let found = MemberRepository::builder()
        .connection(tx)
        .build()
        .sponsored_agent((space.tenant_id, person), space.id)
        .await?;
    Ok(found.and_then(|member| {
        Some(SetupAgent {
            id: member.agent_id?,
            name: member.agent_name?,
            here: member.space_id == space.id,
        })
    }))
}
