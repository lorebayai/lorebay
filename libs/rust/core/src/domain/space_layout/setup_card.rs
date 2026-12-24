use chrono::Utc;
use lorebay_http::ApiTime;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::SpaceLayoutError;
use super::read::person_ref;
use crate::domain::comments::PersonRef;
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::space_state::space_hold_at;
use crate::domain::stored::require_stored_id;
use crate::entity::{space, space_setup_card_dismiss as dismissal, space_setup_card_hide as hide};
use crate::repository::MemberRepository;
use crate::{Caller, SpaceRole};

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
